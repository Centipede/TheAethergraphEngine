//! Local, in-process rasterizing via a dynamically loaded `libpdfium`.
//!
//! Every public function here is synchronous, CPU-bound FFI and takes the
//! process-wide Pdfium lock. Call them from `tokio::task::spawn_blocking`,
//! never directly from a request handler.

use std::io::Cursor;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};

use image::ImageFormat as ImageCrateFormat;
use pdfium_render::prelude::{
    PdfColor, PdfDocument, PdfPageIndex, PdfRenderConfig, Pdfium, PdfiumError,
};

use super::{
    PdfError, PdfImageFormat, PdfProbe, PdfProbePage, RenderOpts, install_hint, library_filename,
    library_search_paths, page_pixels,
};

/// The one Pdfium instance for this process.
///
/// `OnceLock` because `FPDF_InitLibrary` must happen exactly once and must not
/// race; the inner `Mutex` because Pdfium itself is not thread-safe and we do
/// not rely on the crate's own locking alone.
static PDFIUM: OnceLock<Result<Mutex<Pdfium>, String>> = OnceLock::new();

/// Bind to the library, trying each candidate path before falling back to the
/// system loader.
fn bind(configured: Option<&str>) -> Result<Pdfium, String> {
    let mut tried: Vec<String> = Vec::new();

    for path in library_search_paths(configured) {
        match Pdfium::bind_to_library(&path) {
            Ok(bindings) => return Ok(Pdfium::new(bindings)),
            Err(e) => tried.push(format!("{}: {e}", path.display())),
        }
    }

    match Pdfium::bind_to_system_library() {
        Ok(bindings) => Ok(Pdfium::new(bindings)),
        Err(e) => {
            tried.push(format!("system library: {e}"));
            Err(format!("{}\n\nTried:\n  {}", install_hint(), tried.join("\n  ")))
        }
    }
}

/// Acquire the process-wide Pdfium instance.
///
/// The first caller binds the library; the result — success or failure — is
/// cached, so a missing library costs one attempt rather than one per request.
///
/// A consequence worth knowing: `configured` is honored only on that first
/// call. Changing the library path in Settings therefore takes effect at the
/// next restart, not immediately. That is deliberate — `FPDF_InitLibrary` runs
/// once per process and the crate never tears it down, so rebinding a live
/// instance is not something we can do safely.
fn pdfium(configured: Option<&str>) -> Result<MutexGuard<'static, Pdfium>, PdfError> {
    let slot = PDFIUM.get_or_init(|| bind(configured).map(Mutex::new));

    match slot {
        Ok(lock) => Ok(lock.lock().unwrap_or_else(|poisoned| {
            // A panic inside Pdfium leaves native state we cannot reason
            // about, but refusing every later request is worse than carrying
            // on: the next call will fail on its own terms if it must.
            poisoned.into_inner()
        })),
        Err(message) => Err(PdfError::LibraryUnavailable(message.clone())),
    }
}

/// Whether the library could be loaded, and what to say if not.
pub struct Availability {
    pub available: bool,
    pub library: String,
    pub pinned_release: &'static str,
    pub error: Option<String>,
}

pub fn availability(configured: Option<&str>) -> Availability {
    let error = match pdfium(configured) {
        Ok(_) => None,
        Err(e) => Some(e.to_string()),
    };
    Availability {
        available: error.is_none(),
        library: library_filename(),
        pinned_release: super::PINNED_PDFIUM_RELEASE,
        error,
    }
}

fn document_error(e: PdfiumError) -> PdfError {
    PdfError::Document(e.to_string())
}

fn open<'a>(pdfium: &'a Pdfium, path: &Path) -> Result<PdfDocument<'a>, PdfError> {
    pdfium.load_pdf_from_file(path, None).map_err(document_error)
}

/// Read a source PDF's geometry and whether it carries extractable text.
pub fn probe(configured: Option<&str>, path: &Path, dpi: u32) -> Result<PdfProbe, PdfError> {
    let pdfium = pdfium(configured)?;
    let document = open(&pdfium, path)?;

    let count = document.pages().len();
    let mut pages = Vec::with_capacity(count.max(0) as usize);
    let mut has_text_layer = false;

    for index in 0..count {
        let page = document
            .pages()
            .get(index)
            .map_err(|e| PdfError::Page { index: index as u16, message: e.to_string() })?;

        let width_points = page.width().value;
        let height_points = page.height().value;
        let (width_px, height_px, _) = page_pixels(width_points, height_points, dpi);

        // Text extraction can fail on a damaged page without the page being
        // unusable for rendering, so treat a failure as "no text" rather than
        // failing the whole probe.
        let has_text = page
            .text()
            .map(|t| !t.all().trim().is_empty())
            .unwrap_or(false);
        has_text_layer |= has_text;

        pages.push(PdfProbePage {
            index: index as u16,
            width_points,
            height_points,
            width_px,
            height_px,
            has_text,
        });
    }

    Ok(PdfProbe {
        page_count: count.max(0) as u16,
        pages,
        has_text_layer,
    })
}

/// Number of pages, without the per-page work a full probe does.
pub fn page_count(configured: Option<&str>, path: &Path) -> Result<u16, PdfError> {
    let pdfium = pdfium(configured)?;
    let document = open(&pdfium, path)?;
    Ok(document.pages().len().max(0) as u16)
}

/// Rasterise one page and return encoded image bytes.
pub fn render_page(
    configured: Option<&str>,
    path: &Path,
    index: u16,
    opts: &RenderOpts,
) -> Result<Vec<u8>, PdfError> {
    let pdfium = pdfium(configured)?;
    let document = open(&pdfium, path)?;
    render_page_with(&document, index, opts)
}

/// Rasterize one page of an already-open document.
///
/// Used by the import job so a run of pages costs one document open rather
/// than one per page.
pub fn render_page_with(
    document: &PdfDocument<'_>,
    index: u16,
    opts: &RenderOpts,
) -> Result<Vec<u8>, PdfError> {
    let page = document
        .pages()
        .get(index as PdfPageIndex)
        .map_err(|e| PdfError::Page { index, message: e.to_string() })?;

    let (_, _, scale) = page_pixels(page.width().value, page.height().value, opts.dpi);

    let config = PdfRenderConfig::new()
        .scale_page_by_factor(scale)
        // Paper is white. Without this, a page with no background renders onto
        // transparency, which becomes black when alpha is dropped for JPEG.
        .clear_before_rendering(true)
        .set_clear_color(PdfColor::WHITE)
        .use_grayscale_rendering(opts.grayscale);

    let bitmap = page
        .render_with_config(&config)
        .map_err(|e| PdfError::Page { index, message: e.to_string() })?;

    let image = bitmap
        .as_image()
        .map_err(|e| PdfError::Page { index, message: e.to_string() })?;

    encode(image, opts.format, opts.grayscale)
}

/// Flatten and encode.
///
/// Alpha is dropped deliberately: the page has already been composited onto
/// white, and `image_utils::apply_image_pipeline` strips alpha for JPEG anyway.
///
/// A grayscale render is written as single-channel luma rather than three
/// identical channels. Pdfium's grayscale mode still hands back an RGBA
/// bitmap, so without this the option would cost three times the bytes for a
/// picture that only ever holds greys.
fn encode(
    image: image::DynamicImage,
    format: PdfImageFormat,
    grayscale: bool,
) -> Result<Vec<u8>, PdfError> {
    let mut out = Cursor::new(Vec::new());
    let target = match format {
        PdfImageFormat::Png => ImageCrateFormat::Png,
        PdfImageFormat::Jpeg => ImageCrateFormat::Jpeg,
    };

    if grayscale {
        image
            .into_luma8()
            .write_to(&mut out, target)
            .map_err(|e| PdfError::Encode(e.to_string()))?;
    } else {
        image
            .into_rgb8()
            .write_to(&mut out, target)
            .map_err(|e| PdfError::Encode(e.to_string()))?;
    }

    Ok(out.into_inner())
}

/// Extract a page's embedded text.
///
/// Read-only today: it feeds the import preview so the quality of a
/// born-digital PDF's own text can be judged before importing. It is also the
/// seam the later hOCR-from-text-layer work will build on, which is why it
/// lives here rather than inside the preview handler.
pub fn page_text(configured: Option<&str>, path: &Path, index: u16) -> Result<String, PdfError> {
    let pdfium = pdfium(configured)?;
    let document = open(&pdfium, path)?;
    let page = document
        .pages()
        .get(index as PdfPageIndex)
        .map_err(|e| PdfError::Page { index, message: e.to_string() })?;

    page.text()
        .map(|t| t.all())
        .map_err(|e| PdfError::Page { index, message: e.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::PdfImageFormat;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("test")
            .join("fixtures")
            .join(name)
    }

    /// These tests need the real `libpdfium`. When it is absent — a fresh
    /// clone, or CI without the download step — they report and pass rather
    /// than failing, so a missing optional dependency does not look like a
    /// broken build.
    fn library_or_skip() -> bool {
        if availability(None).available {
            return true;
        }
        eprintln!(
            "skipping: {} not loadable; see Apps/AetherGraph/README.md",
            library_filename()
        );
        false
    }

    #[test]
    fn probes_a_born_digital_pdf() {
        if !library_or_skip() {
            return;
        }
        let probe = probe(None, &fixture("two-page-text.pdf"), 320).unwrap();

        assert_eq!(probe.page_count, 2);
        assert_eq!(probe.pages.len(), 2);
        assert!(probe.has_text_layer, "fixture carries a text layer");

        // US Letter, 612 x 792 pt.
        let first = &probe.pages[0];
        assert!((first.width_points - 612.0).abs() < 1.0, "{first:?}");
        assert!((first.height_points - 792.0).abs() < 1.0, "{first:?}");
        // 612 pt at 320 DPI = 2720 px.
        assert_eq!((first.width_px, first.height_px), (2720, 3520));
        assert!(first.has_text);
    }

    #[test]
    fn probes_a_scanned_pdf_as_having_no_text() {
        if !library_or_skip() {
            return;
        }
        let probe = probe(None, &fixture("scanned-no-text.pdf"), 320).unwrap();
        assert_eq!(probe.page_count, 2);
        assert!(
            !probe.has_text_layer,
            "image-only PDF must not report a text layer"
        );
    }

    #[test]
    fn extracts_page_text() {
        if !library_or_skip() {
            return;
        }
        let text = page_text(None, &fixture("two-page-text.pdf"), 0).unwrap();
        assert!(text.contains("Hello AetherGraph"), "got {text:?}");

        let second = page_text(None, &fixture("two-page-text.pdf"), 1).unwrap();
        assert!(second.contains("Second page"), "got {second:?}");

        // The scanned fixture has nothing to extract.
        let none = page_text(None, &fixture("scanned-no-text.pdf"), 0).unwrap();
        assert!(none.trim().is_empty(), "got {none:?}");
    }

    #[test]
    fn renders_a_page_to_png_at_the_requested_dpi() {
        if !library_or_skip() {
            return;
        }
        let opts = RenderOpts { dpi: 150, format: PdfImageFormat::Png, grayscale: false };
        let bytes = render_page(None, &fixture("two-page-text.pdf"), 0, &opts).unwrap();

        assert_eq!(image::guess_format(&bytes).unwrap(), ImageCrateFormat::Png);
        let img = image::load_from_memory(&bytes).unwrap();
        // 612 pt at 150 DPI = 1275 px.
        assert_eq!((img.width(), img.height()), (1275, 1650));
    }

    #[test]
    fn renders_to_jpeg_when_asked() {
        if !library_or_skip() {
            return;
        }
        let opts = RenderOpts { dpi: 72, format: PdfImageFormat::Jpeg, grayscale: false };
        let bytes = render_page(None, &fixture("two-page-text.pdf"), 0, &opts).unwrap();
        assert_eq!(image::guess_format(&bytes).unwrap(), ImageCrateFormat::Jpeg);
        let img = image::load_from_memory(&bytes).unwrap();
        assert_eq!((img.width(), img.height()), (612, 792));
    }

    #[test]
    fn pages_render_onto_white_not_transparency() {
        if !library_or_skip() {
            return;
        }
        let opts = RenderOpts { dpi: 72, format: PdfImageFormat::Png, grayscale: false };
        let bytes = render_page(None, &fixture("two-page-text.pdf"), 0, &opts).unwrap();
        let img = image::load_from_memory(&bytes).unwrap().into_rgb8();

        // A corner well away from the text must be paper-white, not black.
        let corner = img.get_pixel(5, img.height() - 5);
        assert_eq!(corner.0, [255, 255, 255], "page background should be white");
    }

    #[test]
    fn grayscale_rendering_is_encoded_as_single_channel() {
        if !library_or_skip() {
            return;
        }
        let opts = RenderOpts { dpi: 72, format: PdfImageFormat::Png, grayscale: true };
        let bytes = render_page(None, &fixture("two-page-text.pdf"), 0, &opts).unwrap();

        // Not merely neutral RGB: actually one channel, or the option would
        // cost three bytes per pixel to store greys.
        let img = image::load_from_memory(&bytes).unwrap();
        assert_eq!(img.color(), image::ColorType::L8, "expected luma8, got {:?}", img.color());

        let grey = img.into_luma8();
        let corner = grey.get_pixel(5, grey.height() - 5);
        assert_eq!(corner.0, [255], "page background should still be white");
    }

    #[test]
    fn colour_rendering_stays_three_channel() {
        if !library_or_skip() {
            return;
        }
        let opts = RenderOpts { dpi: 72, format: PdfImageFormat::Png, grayscale: false };
        let bytes = render_page(None, &fixture("two-page-text.pdf"), 0, &opts).unwrap();
        let img = image::load_from_memory(&bytes).unwrap();
        assert_eq!(img.color(), image::ColorType::Rgb8, "got {:?}", img.color());
    }

    #[test]
    fn a_grayscale_jpeg_is_smaller_than_its_colour_equivalent() {
        if !library_or_skip() {
            return;
        }
        let colour = render_page(
            None,
            &fixture("two-page-text.pdf"),
            0,
            &RenderOpts { dpi: 150, format: PdfImageFormat::Jpeg, grayscale: false },
        )
        .unwrap();
        let grey = render_page(
            None,
            &fixture("two-page-text.pdf"),
            0,
            &RenderOpts { dpi: 150, format: PdfImageFormat::Jpeg, grayscale: true },
        )
        .unwrap();
        assert!(
            grey.len() < colour.len(),
            "grayscale {} bytes should beat colour {} bytes",
            grey.len(),
            colour.len()
        );
    }

    #[test]
    fn a_page_past_the_end_is_an_error_not_a_panic() {
        if !library_or_skip() {
            return;
        }
        let opts = RenderOpts::default();
        let err = render_page(None, &fixture("two-page-text.pdf"), 99, &opts).unwrap_err();
        assert!(matches!(err, PdfError::Page { index: 99, .. }), "got {err:?}");
    }

    #[test]
    fn a_non_pdf_is_rejected_as_a_document_error() {
        if !library_or_skip() {
            return;
        }
        // The fixtures directory's own README-less sibling: use a known text file.
        let not_a_pdf = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let err = page_count(None, &not_a_pdf).unwrap_err();
        assert!(matches!(err, PdfError::Document(_)), "got {err:?}");
    }

    #[test]
    fn a_missing_file_is_an_error() {
        if !library_or_skip() {
            return;
        }
        let err = page_count(None, &fixture("does-not-exist.pdf")).unwrap_err();
        assert!(matches!(err, PdfError::Document(_)), "got {err:?}");
    }
}
