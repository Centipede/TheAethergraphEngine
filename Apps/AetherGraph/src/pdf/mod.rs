//! PDF ingestion: rasterise a PDF's pages into ordinary scan images.
//!
//! A PDF is an *import source* only. Once its pages are written into
//! `pages/scans/` the book is indistinguishable from one assembled out of
//! scanned JPEGs, so crop, hints, OCR, hOCR and the structure database need to
//! know nothing about PDFs.
//!
//! # Two renderers
//!
//! There are two, and they are peers rather than one superseding the other.
//! [`PdfRenderBackend`] picks between them and every entry point in this module
//! dispatches on it, so no handler names a backend module directly.
//!
//! * [`mod@pdfium`] drives **PDFium** through a dynamically loaded `libpdfium`.
//!   It is Chromium's renderer and it can hand back the PDF's own characters,
//!   which is what [`hocr`] turns into a text layer. The price is a shared
//!   library the user has to fetch, and macOS will not load it at all:
//!   Gatekeeper refuses an unsigned third-party `.dylib` and offers no obvious
//!   override. We are not going to ask anyone to weaken their machine to
//!   import a PDF.
//! * [`mod@hayro`] drives **Hayro**, a pure-Rust rasterizer compiled into this
//!   binary. Nothing to install, works everywhere, and it is the default. It can
//!   *detect* a text layer but not extract one, so [`page_chars`] and
//!   [`page_text`] answer [`PdfError::TextUnavailable`] on it.
//!
//! Having two also simply raises the odds that any given PDF imports at all.
//!
//! # Why the awkward shape
//!
//! That shape is PDFium's doing, not Hayro's. Pdfium is not thread-safe. The
//! upstream authors recommend separate *processes* for parallelism, and
//! `pdfium-render` guards calls with a global mutex that it has historically got
//! wrong (its issue #262 let safe Rust corrupt the heap in 0.9.0-0.9.3). So:
//!
//! * exactly one [`pdfium_render::prelude::Pdfium`] per process, built once;
//! * every call to it goes through `pdfium::lock`, which hands out a guard on
//!   our own mutex;
//! * callers must be on a blocking thread.
//!
//! Hayro needs none of that -- no library, no global lock. The only reason its
//! calls still go through `spawn_blocking` is that rasterising a page at 300 DPI
//! is hundreds of milliseconds of CPU-bound work and must not sit on a Tokio
//! worker. Both backends are therefore reachable only via `spawn_blocking` from
//! the handlers.

pub mod hayro;
pub mod hocr;
pub mod naming;
pub mod pdfium;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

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

    /// Build a verdict from "saw drawn text" / "saw invisible text".
    ///
    /// Both backends decide the same way from the same two observations, so the
    /// four-arm match lives here rather than twice: `pdfium` reads a character's
    /// render mode, `hayro` watches which [`hayro_interpret::DrawMode`] a glyph
    /// run arrives with, and they can never drift apart on what the pair means.
    pub fn from_flags(seen_visible: bool, seen_invisible: bool) -> TextLayerKind {
        match (seen_visible, seen_invisible) {
            (false, false) => TextLayerKind::None,
            (true, false) => TextLayerKind::Born,
            (false, true) => TextLayerKind::OcrInvisible,
            (true, true) => TextLayerKind::Mixed,
        }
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
    /// The backend can rasterise pages but cannot read the PDF's own text.
    /// Carries the message shown to the user, which names the way to get it.
    TextUnavailable(String),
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
            PdfError::TextUnavailable(m) => write!(f, "{m}"),
            PdfError::Document(m) => write!(f, "could not open the PDF: {m}"),
            PdfError::Page { index, message } => {
                write!(f, "page {} failed to render: {message}", index + 1)
            }
            PdfError::Encode(m) => write!(f, "could not encode the rendered page: {m}"),
            PdfError::Io(m) => write!(f, "{m}"),
        }
    }
}

/// Which renderer turns PDF pages into images.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PdfRenderBackend {
    /// Hayro: pure Rust, compiled into this binary, nothing to install. The
    /// default, because it is the one that always works -- including on macOS,
    /// where Gatekeeper will not load PDFium's `.dylib`. It cannot read a PDF's
    /// own text layer.
    #[default]
    Hayro,
    /// PDFium, via a locally installed shared library. Needs the one-file
    /// install, and is the only backend that can take a PDF's own characters.
    ///
    /// The `local` alias is what this variant used to be called, back when it
    /// was the only in-process option. Without it a `settings.toml` written
    /// before the second renderer landed would fail to deserialize and silently
    /// reset every PDF setting to its default.
    #[serde(alias = "local")]
    Pdfium,
    /// Reserved: hand the work to a remote service, for people who would
    /// rather spend a server's CPU than a laptop's. Not implemented.
    Microservice,
}

impl PdfRenderBackend {
    /// Can this backend hand back the PDF's own characters, or only pictures of
    /// them? The whole text-layer half of the Ingestor hangs off this answer.
    pub fn can_extract_text(self) -> bool {
        matches!(self, PdfRenderBackend::Pdfium)
    }

    /// How to name this renderer to a reader.
    pub fn label(self) -> &'static str {
        match self {
            PdfRenderBackend::Hayro => "Hayro",
            PdfRenderBackend::Pdfium => "PDFium",
            PdfRenderBackend::Microservice => "the microservice",
        }
    }
}

/// The install hint shown wherever the library is missing.
///
/// It leads with the simpler answer. Since Hayro landed, a missing `libpdfium`
/// does not stop anyone importing a PDF -- it only costs the text layer -- so
/// the first thing to say is "you do not have to do this".
pub fn install_hint() -> String {
    format!(
        "The PDFium renderer needs its shared library ({lib}), which is not \
         installed. PDF import still works: switch the PDF render backend to \
         Hayro in Settings, which needs no library at all. PDFium is only \
         needed to take a PDF's own text layer. To install it, download \
         {archive} from the pdfium-binaries release '{release}' and place \
         lib/{lib} next to the aethergraph executable, or set PDFIUM_LIB_PATH \
         to its location.",
        lib = library_filename(),
        archive = pdfium_archive_name(),
        release = PINNED_PDFIUM_RELEASE,
    )
}

/// The pdfium-binaries archive for the platform we were built for.
///
/// The hint used to name the Linux archive whatever machine was reading it,
/// which was unhelpful precisely where help was most needed.
pub fn pdfium_archive_name() -> &'static str {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    { "pdfium-linux-x64.tgz" }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    { "pdfium-linux-arm64.tgz" }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    { "pdfium-mac-arm64.tgz" }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    { "pdfium-mac-x64.tgz" }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    { "pdfium-win-x64.tgz" }
    #[cfg(not(any(
        all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")),
        all(target_os = "macos", any(target_arch = "aarch64", target_arch = "x86_64")),
        all(target_os = "windows", target_arch = "x86_64"),
    )))]
    { "the archive for your platform" }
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

/// Whether a backend can run, and what to say if it cannot.
///
/// This is a cross-backend answer, so it lives here rather than in either
/// renderer. Hayro always answers yes and has no library to name; PDFium
/// answers whether the bind succeeded.
pub struct Availability {
    pub available: bool,
    /// Which renderer answered. The UI shows it, so a user who wonders why the
    /// text-layer options are missing can see which one is active.
    pub backend: PdfRenderBackend,
    /// Whether the text-layer features are on offer at all. The frontend gates
    /// on this one flag and so never has to know which backends can do what.
    pub can_extract_text: bool,
    /// Platform filename of the shared library, for backends that have one.
    pub library: Option<String>,
    /// The pdfium-binaries release the bindings are pinned to, likewise.
    pub pinned_release: Option<&'static str>,
    pub error: Option<String>,
}

/// Flatten a rendered page and encode it.
///
/// Shared by both backends, which is why it is here: a page should not look
/// different depending on which renderer drew it.
///
/// Alpha is dropped deliberately: the page has already been composited onto
/// white, and `image_utils::apply_image_pipeline` strips alpha for JPEG anyway.
///
/// A grayscale render is written as single-channel luma rather than three
/// identical channels. Neither renderer hands back a one-channel bitmap --
/// PDFium's grayscale mode still returns RGBA and Hayro has no grayscale mode
/// at all -- so without this the option would cost three times the bytes for a
/// picture that only ever holds greys.
pub(crate) fn encode(
    image: image::DynamicImage,
    format: PdfImageFormat,
    grayscale: bool,
) -> Result<Vec<u8>, PdfError> {
    use std::io::Cursor;

    let mut out = Cursor::new(Vec::new());
    let target = match format {
        PdfImageFormat::Png => image::ImageFormat::Png,
        PdfImageFormat::Jpeg => image::ImageFormat::Jpeg,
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

// ---------------------------------------------------------------------------
// Dispatch
//
// Every handler goes through these, so a backend module is never named outside
// this file. Enum dispatch rather than a trait: the set of renderers is closed
// at three, two of the six operations are not implementable on one of them, and
// the rest of this crate is written as free functions over plain data. A trait
// would buy an object-safety problem and nothing else.
// ---------------------------------------------------------------------------

/// The message a backend gives when it is asked for text it cannot read.
fn text_unavailable(backend: PdfRenderBackend) -> PdfError {
    PdfError::TextUnavailable(format!(
        "{} can rasterise a PDF but cannot read its own text. Switch the PDF \
         render backend to PDFium in Settings -- and install its library, if \
         you have not -- to take the text layer instead of recognising it.",
        backend.label(),
    ))
}

/// The message for a backend that is reserved rather than written.
fn backend_unavailable(backend: PdfRenderBackend) -> PdfError {
    PdfError::BackendUnavailable(format!(
        "the {} PDF render backend is reserved and not implemented yet; \
         choose Hayro or PDFium in Settings.",
        backend.label(),
    ))
}

pub fn availability(backend: PdfRenderBackend, configured: Option<&str>) -> Availability {
    match backend {
        PdfRenderBackend::Hayro => hayro::availability(),
        PdfRenderBackend::Pdfium => pdfium::availability(configured),
        PdfRenderBackend::Microservice => Availability {
            available: false,
            backend,
            can_extract_text: false,
            library: None,
            pinned_release: None,
            error: Some(backend_unavailable(backend).to_string()),
        },
    }
}

pub fn probe(
    backend: PdfRenderBackend,
    configured: Option<&str>,
    path: &Path,
    dpi: u32,
) -> Result<PdfProbe, PdfError> {
    match backend {
        PdfRenderBackend::Hayro => hayro::probe(path, dpi),
        PdfRenderBackend::Pdfium => pdfium::probe(configured, path, dpi),
        PdfRenderBackend::Microservice => Err(backend_unavailable(backend)),
    }
}

pub fn page_count(
    backend: PdfRenderBackend,
    configured: Option<&str>,
    path: &Path,
) -> Result<u16, PdfError> {
    match backend {
        PdfRenderBackend::Hayro => hayro::page_count(path),
        PdfRenderBackend::Pdfium => pdfium::page_count(configured, path),
        PdfRenderBackend::Microservice => Err(backend_unavailable(backend)),
    }
}

pub fn render_page(
    backend: PdfRenderBackend,
    configured: Option<&str>,
    path: &Path,
    index: u16,
    opts: &RenderOpts,
) -> Result<Vec<u8>, PdfError> {
    match backend {
        PdfRenderBackend::Hayro => hayro::render_page(path, index, opts),
        PdfRenderBackend::Pdfium => pdfium::render_page(configured, path, index, opts),
        PdfRenderBackend::Microservice => Err(backend_unavailable(backend)),
    }
}

/// Harvest a page's characters, in scan-pixel space.
///
/// Only PDFium can do this. Hayro refuses rather than guessing: [`hocr`]'s
/// dropcap detection and column splitting are tuned against PDFium's
/// `loose_bounds` and `scaled_font_size`, and boxes derived some other way would
/// produce quietly wrong hOCR instead of an honest refusal.
pub fn page_chars(
    backend: PdfRenderBackend,
    configured: Option<&str>,
    path: &Path,
    index: u16,
    dpi: u32,
) -> Result<Vec<PdfChar>, PdfError> {
    match backend {
        PdfRenderBackend::Hayro => Err(text_unavailable(backend)),
        PdfRenderBackend::Pdfium => pdfium::page_chars(configured, path, index, dpi),
        PdfRenderBackend::Microservice => Err(backend_unavailable(backend)),
    }
}

/// Extract a page's embedded text. PDFium only; see [`page_chars`].
pub fn page_text(
    backend: PdfRenderBackend,
    configured: Option<&str>,
    path: &Path,
    index: u16,
) -> Result<String, PdfError> {
    match backend {
        PdfRenderBackend::Hayro => Err(text_unavailable(backend)),
        PdfRenderBackend::Pdfium => pdfium::page_text(configured, path, index),
        PdfRenderBackend::Microservice => Err(backend_unavailable(backend)),
    }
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
