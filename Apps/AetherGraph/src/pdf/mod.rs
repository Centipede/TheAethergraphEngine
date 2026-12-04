//! PDF ingestion: rasterise a PDF's pages into ordinary scan images.
//!
//! A PDF is an *import source* only. Once its pages are written into
//! `pages/scans/` the book is indistinguishable from one assembled out of
//! scanned JPEGs, so crop, hints, OCR, hOCR and the structure database need to
//! know nothing about PDFs.
//!
//! # Why the awkward shape
//!
//! Pdfium is not thread-safe. The upstream authors recommend separate
//! *processes* for parallelism, and `pdfium-render` guards calls with a global
//! mutex that it has historically got wrong (its issue #262 let safe Rust
//! corrupt the heap in 0.9.0–0.9.3). So:
//!
//! * exactly one [`pdfium_render::prelude::Pdfium`] per process, built once;
//! * every call to it goes through [`with_pdfium`], which holds our own mutex;
//! * callers must be on a blocking thread — rasterising a page at 320 DPI is
//!   hundreds of milliseconds of CPU-bound FFI and must not sit on a Tokio
//!   worker. [`crate::pdf::local`] is therefore only reachable via
//!   `spawn_blocking` from the handlers.

pub mod hocr;
pub mod local;
pub mod naming;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Rendered-image container format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PdfImageFormat {
    /// Lossless. The default: these images are generated once and then OCR'd,
    /// and JPEG ringing around glyphs costs recognition accuracy.
    #[default]
    Png,
    Jpeg,
}

impl PdfImageFormat {
    pub fn extension(self) -> &'static str {
        match self {
            PdfImageFormat::Png => "png",
            PdfImageFormat::Jpeg => "jpg",
        }
    }
}

/// Lowest and highest DPI we will accept from a client.
pub const MIN_DPI: u32 = 36;
pub const MAX_DPI: u32 = 1200;

/// Default render resolution.
///
/// The OCR microservice hardcodes `user_defined_dpi 320`
/// (`Apps/OcrMicroService/src/main.rs`), so Tesseract's font-size inference
/// assumes that figure whatever we render at. 300 trades a little of that
/// agreement for noticeably smaller pages; the user can set it per import.
pub const DEFAULT_DPI: u32 = 300;

/// Hard cap on either edge of a rendered page, as an out-of-memory guard
/// against absurd page boxes. 10000 px is ~31 inches at 320 DPI.
pub const MAX_EDGE_PX: u32 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderOpts {
    pub dpi: u32,
    pub format: PdfImageFormat,
    pub grayscale: bool,
}

impl Default for RenderOpts {
    fn default() -> Self {
        Self {
            dpi: DEFAULT_DPI,
            format: PdfImageFormat::default(),
            grayscale: false,
        }
    }
}

impl RenderOpts {
    /// Clamp a client-supplied DPI into the supported band.
    ///
    /// `0 -> 36`, `320 -> 320`, `99_999 -> 1200`.
    pub fn with_clamped_dpi(mut self) -> Self {
        self.dpi = self.dpi.clamp(MIN_DPI, MAX_DPI);
        self
    }
}

/// Pixel size a page of `points` would render to at `dpi`, with the
/// out-of-memory guard applied. Returns the scale factor actually used so the
/// renderer and the probe agree.
///
/// `(595.28 x 841.89 pt, 300 dpi) -> (2480 x 3508 px, scale 4.167)` — A4.
/// `(14400 x 14400 pt, 320 dpi) -> (10000 x 10000 px, scale 0.694)` — the long
/// edge hits [`MAX_EDGE_PX`], so the scale comes back below `dpi / 72`.
pub fn page_pixels(width_pts: f32, height_pts: f32, dpi: u32) -> (u32, u32, f32) {
    let mut scale = dpi as f32 / 72.0;
    let w = width_pts.max(1.0);
    let h = height_pts.max(1.0);

    let longest = (w * scale).max(h * scale);
    if longest > MAX_EDGE_PX as f32 {
        scale *= MAX_EDGE_PX as f32 / longest;
    }

    let px_w = ((w * scale).round() as u32).max(1);
    let px_h = ((h * scale).round() as u32).max(1);
    (px_w, px_h, scale)
}

/// What kind of text a page carries.
///
/// The distinction matters because the two are worth very different things.
/// Born-digital text *is* the book: exact characters, placed by the typesetter.
/// An invisible layer is somebody else's OCR, painted over a scan in
/// [`PdfPageTextRenderMode::Invisible`] so it can be selected but not seen —
/// its quality is unknown and usually worse than a fresh recognition pass. We
/// report which one is present and let the reader judge; we do not quietly
/// import the latter as though it were the former.
///
/// [`PdfPageTextRenderMode::Invisible`]: pdfium_render::prelude::PdfPageTextRenderMode::Invisible
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TextLayerKind {
    /// No extractable characters at all: a pure scan.
    #[default]
    None,
    /// Characters that are actually drawn on the page.
    Born,
    /// Characters drawn in an invisible render mode: an OCR layer over an image.
    OcrInvisible,
    /// Both, e.g. a scanned plate OCR'd into an otherwise born-digital book.
    Mixed,
}

impl TextLayerKind {
    /// Is there anything to import at all?
    pub fn has_text(self) -> bool {
        !matches!(self, TextLayerKind::None)
    }

    /// Combine per-page verdicts into one for the document.
    pub fn merge(self, other: TextLayerKind) -> TextLayerKind {
        use TextLayerKind::*;
        match (self, other) {
            (None, x) | (x, None) => x,
            (a, b) if a == b => a,
            _ => Mixed,
        }
    }
}

/// One character harvested from a PDF's text layer, already in scan-pixel
/// space.
///
/// Converting to pixels here, at the point of harvest, means the grouping in
/// [`crate::pdf::hocr`] never has to think about PDF's bottom-left origin or
/// about page rotation, and can be unit-tested on plain numbers without pdfium.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfChar {
    pub ch: char,
    /// Glyph box in scan pixels, `[left, top, right, bottom]`, top-left origin.
    pub bbox: [i32; 4],
    /// Baseline origin in scan pixels.
    pub origin_x: f32,
    pub origin_y: f32,
    /// Font size in scan pixels (not points), so it is directly comparable with
    /// the bboxes.
    pub font_px: f32,
    /// Pdfium synthesised this character; it is not in the content stream.
    /// Generated spaces mark word boundaries but must never be emitted.
    pub generated: bool,
    /// Drawn in an invisible render mode: an OCR layer rather than real text.
    pub invisible: bool,
}

impl PdfChar {
    pub fn centre(&self) -> (i32, i32) {
        (
            (self.bbox[0] + self.bbox[2]) / 2,
            (self.bbox[1] + self.bbox[3]) / 2,
        )
    }
}

/// What a probe of a source PDF reports.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfProbe {
    pub page_count: u16,
    /// Per-page geometry, in PDF points and in pixels at the probed DPI.
    pub pages: Vec<PdfProbePage>,
    /// True when at least one page carries extractable text, i.e. the PDF is
    /// (at least partly) born-digital rather than a pure scan.
    pub has_text_layer: bool,
    /// Which kind of text layer, across the whole document.
    #[serde(default)]
    pub text_layer: TextLayerKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfProbePage {
    pub index: u16,
    pub width_points: f32,
    pub height_points: f32,
    pub width_px: u32,
    pub height_px: u32,
    pub has_text: bool,
    #[serde(default)]
    pub text_layer: TextLayerKind,
}

#[derive(Debug, Clone)]
pub enum PdfError {
    /// `libpdfium` could not be loaded. Carries the hint shown to the user.
    LibraryUnavailable(String),
    /// The backend selected in settings is not implemented yet.
    BackendUnavailable(String),
    /// Pdfium rejected the document (corrupt, or password-protected).
    Document(String),
    /// A specific page failed to render.
    Page { index: u16, message: String },
    /// Encoding the rendered bitmap failed.
    Encode(String),
    Io(String),
}

impl std::fmt::Display for PdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PdfError::LibraryUnavailable(m) => write!(f, "{m}"),
            PdfError::BackendUnavailable(m) => write!(f, "{m}"),
            PdfError::Document(m) => write!(f, "could not open the PDF: {m}"),
            PdfError::Page { index, message } => {
                write!(f, "page {} failed to render: {message}", index + 1)
            }
            PdfError::Encode(m) => write!(f, "could not encode the rendered page: {m}"),
            PdfError::Io(m) => write!(f, "{m}"),
        }
    }
}

/// Where rasterising happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PdfRenderBackend {
    /// In this process, via a locally installed `libpdfium`.
    #[default]
    Local,
    /// Reserved: hand the work to a remote service, for people who would
    /// rather spend a server's CPU than a laptop's. Not implemented.
    Microservice,
}

/// The install hint shown wherever the library is missing. One file, no
/// package tree — worth saying so plainly.
pub fn install_hint() -> String {
    format!(
        "PDF import needs the PDFium shared library ({}). \
         Download pdfium-linux-x64.tgz from the pdfium-binaries release \
         '{}' and place lib/{} next to the aethergraph executable, \
         or set PDFIUM_LIB_PATH to its location.",
        library_filename(),
        PINNED_PDFIUM_RELEASE,
        library_filename(),
    )
}

/// The pdfium-binaries release this build's bindings are pinned to.
///
/// Must stay in step with the `pdfium_XXXX` feature in `Cargo.toml`: a library
/// older than the bindings means missing symbols at bind time.
pub const PINNED_PDFIUM_RELEASE: &str = "chromium/8125";

/// Platform filename of the shared library.
pub fn library_filename() -> String {
    pdfium_render::prelude::Pdfium::pdfium_platform_library_name()
        .to_string_lossy()
        .to_string()
}

/// Candidate locations for the shared library, in priority order.
pub fn library_search_paths(configured: Option<&str>) -> Vec<PathBuf> {
    let name = library_filename();
    let mut out: Vec<PathBuf> = Vec::new();

    let mut push = |p: PathBuf| {
        // A directory is taken to contain the library; a file is used as-is.
        let candidate = if p.extension().is_some() && p.is_file() {
            p
        } else {
            p.join(&name)
        };
        if !out.contains(&candidate) {
            out.push(candidate);
        }
    };

    if let Ok(env) = std::env::var("PDFIUM_LIB_PATH") {
        if !env.trim().is_empty() {
            push(PathBuf::from(env));
        }
    }
    if let Some(cfg) = configured {
        if !cfg.trim().is_empty() {
            push(PathBuf::from(cfg));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            push(dir.to_path_buf());
        }
    }
    // Running under `cargo run`, the crate root is the convenient place to
    // drop the library.
    push(PathBuf::from("."));

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpi_is_clamped_into_the_supported_band() {
        assert_eq!(RenderOpts { dpi: 0, ..Default::default() }.with_clamped_dpi().dpi, MIN_DPI);
        assert_eq!(RenderOpts { dpi: 99_999, ..Default::default() }.with_clamped_dpi().dpi, MAX_DPI);
        assert_eq!(RenderOpts { dpi: 320, ..Default::default() }.with_clamped_dpi().dpi, 320);
    }

    #[test]
    fn a4_at_320_dpi_is_the_expected_pixel_size() {
        // A4 is 595.28 x 841.89 pt.
        let (w, h, scale) = page_pixels(595.28, 841.89, 320);
        assert!((scale - 320.0 / 72.0).abs() < 1e-6);
        assert_eq!((w, h), (2646, 3742));
    }

    #[test]
    fn dpi_scales_linearly() {
        let (w1, h1, _) = page_pixels(612.0, 792.0, 150);
        let (w2, h2, _) = page_pixels(612.0, 792.0, 300);
        assert_eq!((w1, h1), (1275, 1650));
        assert_eq!((w2, h2), (2550, 3300));
    }

    #[test]
    fn absurd_pages_are_capped_on_the_long_edge() {
        // 200 inches tall at 320 DPI would be 64000 px.
        let (w, h, scale) = page_pixels(14400.0, 14400.0, 320);
        assert_eq!(h.max(w), MAX_EDGE_PX);
        assert!(scale < 320.0 / 72.0);
        assert!(w <= MAX_EDGE_PX && h <= MAX_EDGE_PX);
    }

    #[test]
    fn degenerate_pages_still_produce_a_pixel() {
        let (w, h, _) = page_pixels(0.0, 0.0, 320);
        assert!(w >= 1 && h >= 1);
    }

    #[test]
    fn extensions_match_the_formats() {
        assert_eq!(PdfImageFormat::Png.extension(), "png");
        assert_eq!(PdfImageFormat::Jpeg.extension(), "jpg");
        assert_eq!(PdfImageFormat::default(), PdfImageFormat::Png);
    }

    #[test]
    fn env_var_takes_priority_in_the_search_order() {
        // Not using the env var here (tests share a process); just assert the
        // configured path outranks the fallbacks.
        let paths = library_search_paths(Some("/opt/pdfium"));
        assert_eq!(paths[0], PathBuf::from("/opt/pdfium").join(library_filename()));
        assert!(paths.len() >= 2);
    }

    #[test]
    fn search_paths_are_deduplicated() {
        let paths = library_search_paths(Some("."));
        let mut sorted = paths.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), paths.len());
    }
}
