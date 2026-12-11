//! Rasterising via Hayro, a PDF renderer written in pure Rust.
//!
//! The module shares its name with the crate it wraps, which is safe here but
//! not everywhere: a module's own name is not in its own scope, so `use
//! ::hayro::…` below reaches the crate with nothing to trip over. One level up
//! is the hazard. `crate::pdf` declares `pub mod hayro`, so a `use hayro::…`
//! added to `pdf/mod.rs` would be ambiguous between that module and the crate
//! (E0659). Nothing there imports from the crate today; if something ever
//! needs to, spell it `::hayro`.
//!
//! Compared with [`crate::pdf::pdfium`] there is almost nothing to arrange here:
//! no shared library to find, no process-wide mutex, no initialiser that can
//! only run once. The one rule that carries over is that callers must be on a
//! blocking thread, because rasterising a page is CPU-bound and must not sit on
//! a Tokio worker.
//!
//! What this backend does not do is read a PDF's own characters. Hayro exposes
//! no text-extraction API. It can, however, *see* text go past — including text
//! drawn in an invisible render mode — so it can still tell the reader whether a
//! text layer is there to be had, and which kind. See [`probe`].
//!
//! That is a deferral rather than a limit of the renderer: the interpreter hands
//! a `Device` enough per-glyph geometry to rebuild [`crate::pdf::pdfium`]'s
//! harvest, and [`crate::pdf::hocr`] would be reused untouched. What stands in
//! the way is composed characters and recovering a reliable font size.
//! `Documentation/Planning/PDF-Text-Extraction.md` has the API survey and a
//! staged way in.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use ::hayro::{PixmapSettings, RenderCache, RenderSettings};
use hayro_interpret::font::GlyphRun;
use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::hayro_cmap::BfString;
use hayro_interpret::kurbo::{BezPath, Rect};
// `to_kurbo`, for turning hayro-syntax's own transform into kurbo's.
use hayro_interpret::util::TransformExt;
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, RenderContent, SoftMask, interpret_page,
};
use memmap2::Mmap;

use super::{
    Availability, PdfError, PdfProbe, PdfProbePage, PdfRenderBackend, RenderOpts, TextLayerKind,
    encode, page_pixels,
};

/// Hayro is compiled into the binary, so it is always there.
pub fn availability() -> Availability {
    Availability {
        available: true,
        backend: PdfRenderBackend::Hayro,
        // The one thing it cannot do.
        can_extract_text: false,
        library: None,
        pinned_release: None,
        error: None,
    }
}

/// Open a source PDF.
///
/// The file is memory-mapped rather than read. The import job renders one page
/// per blocking task and reopens the document each time, so a `fs::read` would
/// pull the whole file into memory once per page — fatal on a book anywhere near
/// the 2 GiB source limit. `PdfData` can be backed by any `Arc<T: AsRef<[u8]>>`,
/// so the map is handed straight to it and the pages are read through it.
///
/// This assumes nobody rewrites a file under `pages/sources/` while a job is
/// reading it. Today sources are only ever created and deleted, never modified
/// in place.
fn open(path: &Path) -> Result<Pdf, PdfError> {
    let file = File::open(path)
        .map_err(|e| PdfError::Document(format!("{}: {e}", path.display())))?;

    // SAFETY: see the note above — the mapped file is treated as immutable for
    // the life of the map, which the sources directory's write discipline gives
    // us. A torn read would surface as a parse error, not as unsoundness in our
    // own code.
    let map = unsafe { Mmap::map(&file) }
        .map_err(|e| PdfError::Io(format!("could not map {}: {e}", path.display())))?;

    Pdf::new(Arc::new(map)).map_err(|e| PdfError::Document(e.to_string()))
}

/// Fetch one page, or say which one was out of range.
fn page_at<'a>(pdf: &'a Pdf, index: u16) -> Result<&'a Page<'a>, PdfError> {
    // `Pages` derefs to a slice. Note that `Pdf::len()` is the number of PDF
    // *objects*, not pages, and must not be used here.
    pdf.pages()
        .get(index as usize)
        .ok_or_else(|| PdfError::Page {
            index,
            message: "the document has no such page".to_string(),
        })
}

/// Number of pages.
pub fn page_count(path: &Path) -> Result<u16, PdfError> {
    let pdf = open(path)?;
    Ok(pdf.pages().len().min(u16::MAX as usize) as u16)
}

/// The scale to ask Hayro for, so that a page lands on exactly `target_px`.
///
/// `hayro::render` sizes its pixmap with `(dimension * scale) as u16`, which
/// truncates. Handing it the arithmetically correct `dpi / 72` therefore loses a
/// pixel in two separate ways, and both are commonplace:
///
/// * whenever the true size has a fractional part of a half or more, where
///   [`page_pixels`] rounds up and the renderer rounds down. A4 at 320 DPI is
///   2645.69 x 3741.73 pt, so it comes back a pixel short on *both* axes;
/// * whenever `f32` lands a hair below a whole number. US Letter at 150 DPI is
///   exactly 1650 px tall in real arithmetic but 1649.9999 in `f32`, so the
///   truncation eats a row.
///
/// Aiming half a pixel past the target puts the product safely inside the right
/// integer in either case. The resolution is then off by under half a pixel
/// across the whole page, which is nothing; the two renderers agreeing on the
/// size of the same page is worth a great deal more.
fn pixmap_scale(dimension_pts: f32, target_px: u32) -> f32 {
    (target_px as f32 + 0.5) / dimension_pts.max(1.0)
}

/// Rasterise one page and return encoded image bytes.
pub fn render_page(path: &Path, index: u16, opts: &RenderOpts) -> Result<Vec<u8>, PdfError> {
    let pdf = open(path)?;
    let page = page_at(&pdf, index)?;
    let cache = RenderCache::new();
    render_page_with(page, index, opts, &cache)
}

/// Rasterise a page of an already-open document.
///
/// Split out so a caller holding a document open across several pages can reuse
/// one [`RenderCache`], which Hayro intends to be shared between pages of the
/// same PDF.
pub fn render_page_with<'a>(
    page: &'a Page<'a>,
    index: u16,
    opts: &RenderOpts,
    cache: &RenderCache<'a>,
) -> Result<Vec<u8>, PdfError> {
    let (w_pts, h_pts) = page.render_dimensions();
    let (px_w, px_h, _) = page_pixels(w_pts, h_pts, opts.dpi);

    let pixmap = hayro::render(
        page,
        cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: pixmap_scale(w_pts, px_w),
            y_scale: pixmap_scale(h_pts, px_h),
            // Paper is white. Without this the page composites onto
            // transparency, which turns black the moment alpha is dropped for
            // JPEG. PDFium is told the same thing via `clear_before_rendering`.
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        },
    );

    let image = to_image(&pixmap, index)?;

    // Hayro has no grayscale rendering mode, so grey pages are a colour render
    // converted afterwards. `encode` already does that conversion for both
    // backends; the result will not be pixel-identical to PDFium's own
    // grayscale mode, which is fine — it is a render of the same page, not a
    // reproduction of another renderer's output.
    encode(image, opts.format, opts.grayscale)
}

/// Hayro's pixmap into something the `image` crate will encode.
///
/// `Pixmap` holds **premultiplied** RGBA8. With an opaque white background every
/// pixel comes back fully opaque, which makes premultiplied and straight alpha
/// the same bytes — but a page that somehow carries transparency through would
/// be silently darkened, so undo it properly rather than relying on that.
fn to_image(pixmap: &hayro::vello_cpu::Pixmap, index: u16) -> Result<image::DynamicImage, PdfError> {
    let (w, h) = (pixmap.width() as u32, pixmap.height() as u32);
    let mut buf = pixmap.data_as_u8_slice().to_vec();

    if pixmap.may_have_transparency() {
        for px in buf.chunks_exact_mut(4) {
            let a = px[3];
            if a == 0 {
                // Nothing was drawn: leave it transparent and let `encode`
                // flatten it.
                continue;
            }
            if a != 255 {
                for c in &mut px[..3] {
                    *c = ((*c as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8;
                }
            }
        }
    }

    let rgba = image::RgbaImage::from_raw(w, h, buf).ok_or_else(|| PdfError::Page {
        index,
        message: format!("the renderer produced an unusable {w}x{h} bitmap"),
    })?;

    Ok(image::DynamicImage::ImageRgba8(rgba))
}

/// How many pages to interpret when looking for a text layer. See [`probe`].
const TEXT_PROBE_SAMPLE: usize = 16;

/// Read a source PDF's geometry, and whether it carries extractable text.
///
/// Geometry is cheap: it comes straight off each page's box.
///
/// The text layer is not. PDFium can walk a page's characters and stop after a
/// handful; Hayro has no such list, so the only way to find out is to interpret
/// the page and watch what goes past — and `interpret_page` cannot be stopped
/// part-way. Doing that for all 600 pages of a book, inside the request that
/// opens the import dialog, would be an unpleasant wait for an answer nobody
/// needs per page.
///
/// So this samples: the first page, the last, and an even spread between them,
/// [`TEXT_PROBE_SAMPLE`] in all. Their verdicts merge into the document-level
/// one, which is the only thing the Ingestor actually decides on. Pages that
/// were not sampled report [`TextLayerKind::None`] — honest about what this
/// renderer looked at, rather than claiming a verdict it did not reach.
///
/// It costs nothing in capability: Hayro cannot take the text layer anyway, so
/// the point of looking is to be able to tell the reader it is there and that
/// PDFium would get it.
pub fn probe(path: &Path, dpi: u32) -> Result<PdfProbe, PdfError> {
    let pdf = open(path)?;
    let pages = pdf.pages();
    let count = pages.len().min(u16::MAX as usize);

    let sampled = sample_indices(count, TEXT_PROBE_SAMPLE);
    let mut out = Vec::with_capacity(count);
    let mut has_text_layer = false;
    let mut document_layer = TextLayerKind::None;

    for (index, page) in pages.iter().take(count).enumerate() {
        let (width_points, height_points) = page.render_dimensions();
        let (width_px, height_px, _) = page_pixels(width_points, height_points, dpi);

        let text_layer = if sampled.contains(&index) {
            classify_page(page)
        } else {
            TextLayerKind::None
        };
        let has_text = text_layer.has_text();
        has_text_layer |= has_text;
        document_layer = document_layer.merge(text_layer);

        out.push(PdfProbePage {
            index: index as u16,
            width_points,
            height_points,
            width_px,
            height_px,
            has_text,
            text_layer,
        });
    }

    Ok(PdfProbe {
        page_count: count as u16,
        pages: out,
        has_text_layer,
        text_layer: document_layer,
    })
}

/// Which page indices to interpret: first, last, and an even spread between.
///
/// A book's front matter is often a scanned plate over an otherwise born-digital
/// body, so looking only at page one would misread the document. Spreading the
/// sample catches that, and including the last page catches an index or colophon
/// that was produced differently from the rest.
fn sample_indices(count: usize, want: usize) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }
    if count <= want {
        return (0..count).collect();
    }

    let mut out: Vec<usize> = (0..want)
        .map(|i| i * (count - 1) / (want - 1))
        .collect();
    out.dedup();
    out
}

/// Decide what sort of text a page carries, by interpreting it into a device
/// that draws nothing and only remembers what it was asked to draw.
fn classify_page(page: &Page<'_>) -> TextLayerKind {
    let (w, h) = page.render_dimensions();
    let cache = InterpreterCache::new();
    let mut context = Context::new(
        page.initial_transform(true).to_kurbo(),
        Rect::new(0.0, 0.0, w as f64, h as f64),
        &cache,
        page.xref(),
        InterpreterSettings {
            // Annotations are somebody's note on the book, not the book. They
            // also cost time we are trying not to spend.
            render_content: RenderContent::PAGE,
            // A probe has nothing useful to say about a malformed page.
            warning_sink: Arc::new(|_| {}),
            ..Default::default()
        },
    );

    let mut probe = TextProbe::default();
    interpret_page(page, &mut context, &mut probe);
    TextLayerKind::from_flags(probe.seen_visible, probe.seen_invisible)
}

/// A [`Device`] that throws every drawing operation away and notes only whether
/// text went past, and whether it was drawn or hidden.
///
/// Invisible text is somebody else's OCR painted over a scan so it can be
/// selected but not seen. Hayro's interpreter hands it to the device all the
/// same, tagged [`DrawMode::Invisible`], which is exactly the distinction
/// PDFium reads off a character's render mode.
#[derive(Default)]
struct TextProbe {
    seen_visible: bool,
    seen_invisible: bool,
}

impl TextProbe {
    /// Nothing more to learn once both kinds have been seen.
    fn settled(&self) -> bool {
        self.seen_visible && self.seen_invisible
    }
}

impl<'a> Device<'a> for TextProbe {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, _: DrawProps<'a>, mode: &DrawMode) {
        if self.settled() {
            return;
        }

        // Whitespace says nothing about how a page was made, and a run of it
        // alone is not evidence of a text layer. This mirrors the same filter in
        // `pdfium::classify_page`.
        let has_mark = run.glyphs().iter().any(|g| {
            g.as_unicode().is_some_and(|s| match s {
                BfString::Char(c) => !c.is_whitespace(),
                BfString::String(s) => s.chars().any(|c| !c.is_whitespace()),
            })
        });
        if !has_mark {
            return;
        }

        match mode {
            DrawMode::Invisible => self.seen_invisible = true,
            _ => self.seen_visible = true,
        }
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::{PdfImageFormat, PdfRenderBackend};
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("test")
            .join("fixtures")
            .join(name)
    }

    fn opts(dpi: u32, format: PdfImageFormat, grayscale: bool) -> RenderOpts {
        RenderOpts { dpi, format, grayscale }
    }

    // ── The two assumptions everything else rests on ──────────────────────

    /// Hayro takes a scale factor and documents no unit for it. Everything here
    /// assumes 1.0 means one PDF point per pixel, i.e. 72 DPI. US Letter is
    /// 612x792 pt, so at 150 DPI it must come out 1275x1650 — and it must come
    /// out of the *renderer* at that size, not merely out of our arithmetic.
    #[test]
    fn scale_one_means_seventy_two_dpi() {
        let probe = probe(&fixture("two-page-text.pdf"), 150).unwrap();
        let first = &probe.pages[0];
        assert!((first.width_points - 612.0).abs() < 1.0, "{first:?}");
        assert!((first.height_points - 792.0).abs() < 1.0, "{first:?}");
        assert_eq!((first.width_px, first.height_px), (1275, 1650));

        let bytes =
            render_page(&fixture("two-page-text.pdf"), 0, &opts(150, PdfImageFormat::Png, false))
                .unwrap();
        let img = image::load_from_memory(&bytes).unwrap();
        assert_eq!(
            (img.width(), img.height()),
            (1275, 1650),
            "the renderer must agree with the probe, or scans will not match \
             the geometry the rest of the app was told about"
        );
    }

    /// `hayro::render` floors `dimension * scale` into a `u16`. Both ways that
    /// costs a pixel are recorded here, so if `pixmap_scale` ever stops
    /// compensating it is this test that notices rather than a reader comparing
    /// two scans.
    #[test]
    fn the_floor_in_the_renderer_does_not_cost_a_pixel() {
        // Rounding: A4 at 320 DPI is 2645.69 pt wide, which page_pixels rounds
        // up and the renderer would round down.
        let naive = 320.0f32 / 72.0;
        assert_eq!((595.28f32 * naive) as u16, 2645);
        assert_eq!((595.28f32 * pixmap_scale(595.28, 2646)) as u16, 2646);

        // Float: US Letter at 150 DPI is exactly 1650 px tall, but not in f32.
        let naive = 150.0f32 / 72.0;
        assert_eq!((792.0f32 * naive) as u16, 1649);
        assert_eq!((792.0f32 * pixmap_scale(792.0, 1650)) as u16, 1650);
    }

    /// Hayro hands back premultiplied RGBA. On an opaque white background every
    /// pixel should be fully opaque, which makes premultiplied and straight
    /// alpha identical — but `to_image` undoes the premultiplication anyway,
    /// and this records which of the two situations we are actually in.
    #[test]
    fn pages_come_back_fully_opaque() {
        let pdf = open(&fixture("dropcap-twocol.pdf")).unwrap();
        let page = page_at(&pdf, 0).unwrap();
        let cache = RenderCache::new();
        let (w_pts, h_pts) = page.render_dimensions();
        let (px_w, px_h, _) = page_pixels(w_pts, h_pts, 72);

        let pixmap = hayro::render(
            page,
            &cache,
            &InterpreterSettings::default(),
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: pixmap_scale(w_pts, px_w),
                y_scale: pixmap_scale(h_pts, px_h),
                bg_color: hayro::vello_cpu::color::palette::css::WHITE,
            },
        );

        let data = pixmap.data_as_u8_slice();
        assert!(
            data.chunks_exact(4).all(|px| px[3] == 255),
            "an opaque background should leave no transparency behind"
        );
    }

    // ── Geometry and page access ──────────────────────────────────────────

    #[test]
    fn counts_pages() {
        assert_eq!(page_count(&fixture("two-page-text.pdf")).unwrap(), 2);
        assert_eq!(page_count(&fixture("scanned-no-text.pdf")).unwrap(), 2);
    }

    #[test]
    fn dpi_scales_the_page_linearly() {
        let low = probe(&fixture("two-page-text.pdf"), 150).unwrap();
        let high = probe(&fixture("two-page-text.pdf"), 300).unwrap();
        assert_eq!((low.pages[0].width_px, low.pages[0].height_px), (1275, 1650));
        assert_eq!((high.pages[0].width_px, high.pages[0].height_px), (2550, 3300));
    }

    #[test]
    fn a_page_past_the_end_is_an_error_not_a_panic() {
        let err =
            render_page(&fixture("two-page-text.pdf"), 99, &RenderOpts::default()).unwrap_err();
        assert!(matches!(err, PdfError::Page { index: 99, .. }), "got {err:?}");
    }

    #[test]
    fn a_non_pdf_is_rejected_as_a_document_error() {
        let not_a_pdf = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let err = page_count(&not_a_pdf).unwrap_err();
        assert!(matches!(err, PdfError::Document(_)), "got {err:?}");
    }

    #[test]
    fn a_missing_file_is_an_error() {
        let err = page_count(&fixture("does-not-exist.pdf")).unwrap_err();
        assert!(matches!(err, PdfError::Document(_)), "got {err:?}");
    }

    // ── Encoding ──────────────────────────────────────────────────────────

    #[test]
    fn pages_render_onto_white_not_transparency() {
        let bytes =
            render_page(&fixture("two-page-text.pdf"), 0, &opts(72, PdfImageFormat::Png, false))
                .unwrap();
        let img = image::load_from_memory(&bytes).unwrap().into_rgb8();
        let corner = img.get_pixel(5, img.height() - 5);
        assert_eq!(corner.0, [255, 255, 255], "page background should be white");
    }

    #[test]
    fn grayscale_rendering_is_encoded_as_single_channel() {
        let bytes =
            render_page(&fixture("two-page-text.pdf"), 0, &opts(72, PdfImageFormat::Png, true))
                .unwrap();
        let img = image::load_from_memory(&bytes).unwrap();
        assert_eq!(img.color(), image::ColorType::L8, "got {:?}", img.color());
        let grey = img.into_luma8();
        assert_eq!(grey.get_pixel(5, grey.height() - 5).0, [255]);
    }

    #[test]
    fn colour_rendering_stays_three_channel() {
        let bytes =
            render_page(&fixture("two-page-text.pdf"), 0, &opts(72, PdfImageFormat::Png, false))
                .unwrap();
        let img = image::load_from_memory(&bytes).unwrap();
        assert_eq!(img.color(), image::ColorType::Rgb8, "got {:?}", img.color());
    }

    #[test]
    fn renders_to_jpeg_when_asked() {
        let bytes =
            render_page(&fixture("two-page-text.pdf"), 0, &opts(72, PdfImageFormat::Jpeg, false))
                .unwrap();
        assert_eq!(image::guess_format(&bytes).unwrap(), image::ImageFormat::Jpeg);
        let img = image::load_from_memory(&bytes).unwrap();
        assert_eq!((img.width(), img.height()), (612, 792));
    }

    // ── Text-layer detection ──────────────────────────────────────────────

    #[test]
    fn classifies_text_layers() {
        let born = probe(&fixture("two-page-text.pdf"), 150).unwrap();
        assert_eq!(born.text_layer, TextLayerKind::Born);
        assert!(born.has_text_layer);

        let typeset = probe(&fixture("dropcap-twocol.pdf"), 150).unwrap();
        assert_eq!(typeset.text_layer, TextLayerKind::Born);

        let scan = probe(&fixture("scanned-no-text.pdf"), 150).unwrap();
        assert_eq!(scan.text_layer, TextLayerKind::None);
        assert!(!scan.has_text_layer);
        assert!(scan.pages.iter().all(|p| p.text_layer == TextLayerKind::None));

        // A scan put through Tesseract's PDF output carries its text in an
        // invisible render mode. We cannot take it, but we can still tell it
        // apart from the typesetter's own.
        let ocrd = probe(&fixture("ocr-invisible.pdf"), 150).unwrap();
        assert_eq!(ocrd.text_layer, TextLayerKind::OcrInvisible);
        assert!(ocrd.has_text_layer, "there is text, it is just not ours");
    }

    #[test]
    fn the_sample_covers_both_ends_and_never_exceeds_the_document() {
        assert_eq!(sample_indices(0, 16), Vec::<usize>::new());
        assert_eq!(sample_indices(1, 16), vec![0]);
        assert_eq!(sample_indices(5, 16), vec![0, 1, 2, 3, 4]);

        let spread = sample_indices(600, 16);
        assert_eq!(spread.len(), 16);
        assert_eq!(spread[0], 0, "the first page is always looked at");
        assert_eq!(*spread.last().unwrap(), 599, "and so is the last");
        assert!(spread.windows(2).all(|w| w[0] < w[1]), "{spread:?}");
    }

    // ── What this backend refuses ─────────────────────────────────────────

    #[test]
    fn the_text_layer_is_refused_rather_than_guessed_at() {
        let path = fixture("two-page-text.pdf");
        let b = PdfRenderBackend::Hayro;

        let err = crate::pdf::page_chars(b, None, &path, 0, 300).unwrap_err();
        assert!(matches!(err, PdfError::TextUnavailable(_)), "got {err:?}");
        assert!(
            err.to_string().contains("PDFium"),
            "the refusal must name the way to get it: {err}"
        );

        let err = crate::pdf::page_text(b, None, &path, 0).unwrap_err();
        assert!(matches!(err, PdfError::TextUnavailable(_)), "got {err:?}");
    }

    #[test]
    fn hayro_is_always_available() {
        let a = availability();
        assert!(a.available);
        assert!(!a.can_extract_text);
        assert_eq!(a.backend, PdfRenderBackend::Hayro);
        assert!(a.library.is_none(), "there is no library to name");
        assert!(a.error.is_none());
    }

    /// The two renderers must see the same document the same way. Guarded on
    /// PDFium's library the same way `pdfium`'s own tests are, so a clone
    /// without it reports and passes.
    #[test]
    fn both_backends_agree_on_a_document() {
        if !crate::pdf::pdfium::availability(None).available {
            eprintln!("skipping: libpdfium not loadable; see Apps/AetherGraph/README.md");
            return;
        }

        for name in ["two-page-text.pdf", "scanned-no-text.pdf", "dropcap-twocol.pdf"] {
            let path = fixture(name);
            assert_eq!(
                page_count(&path).unwrap(),
                crate::pdf::pdfium::page_count(None, &path).unwrap(),
                "{name}: page counts differ"
            );

            let mine = probe(&path, 300).unwrap();
            let theirs = crate::pdf::pdfium::probe(None, &path, 300).unwrap();
            for (a, b) in mine.pages.iter().zip(theirs.pages.iter()) {
                assert_eq!(
                    (a.width_px, a.height_px),
                    (b.width_px, b.height_px),
                    "{name} page {}: the backends disagree on the pixel size",
                    a.index + 1
                );
            }
        }
    }
}
