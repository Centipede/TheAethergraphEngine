use crate::pdf::{DEFAULT_DPI, PdfImageFormat, PdfRenderBackend};
use serde::{Deserialize, Serialize};
use std::{io, path::PathBuf};

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct AppSettings {
    /// Listed before the table-valued fields to match the order the `toml`
    /// crate emits them in, so the struct reads like the file it produces.
    #[serde(default)]
    pub ocr_backend: OcrBackend,
    #[serde(default)]
    pub ocr_server_1: Option<OcrServerConfig>,
    #[serde(default)]
    pub ocr_server_2: Option<OcrServerConfig>,
    #[serde(default)]
    pub ocr_local: LocalTesseractSettings,
    #[serde(default)]
    pub pdf: PdfSettings,
}

/// Where recognition actually runs.
///
/// Deliberately exclusive: a local run never silently becomes a remote one, and
/// a configured server is never quietly bypassed. When AetherGraph drives
/// Tesseract itself it is a straight command and nothing else — every other
/// arrangement (docker, podman, a box with more CPU than this one) is what the
/// OCR microservice is for, and is configured over there rather than here.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OcrBackend {
    /// Run a locally installed `tesseract` binary.
    Local,
    /// Hand pages to the OCR microservice over HTTP.
    ///
    /// The default, because every install that predates this setting has a
    /// server configured and no `ocr_backend` key to read.
    #[default]
    Microservice,
}

/// How to invoke a locally installed Tesseract.
///
/// The argument shape is fixed — `<command> <image> stdout -l <language>
/// <config>`, mirroring the microservice's `tesseract_native.toml` — so the
/// only parts that are the user's business are which binary to run and,
/// optionally, which parameter file to hand it. The image is a temporary file
/// and the language comes from the scan request.
#[derive(Debug, Clone, Deserialize, Serialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct LocalTesseractSettings {
    /// Blank means `tesseract`, resolved on `PATH`.
    pub command: Option<String>,
    /// A Tesseract parameter file to use instead of the one AetherGraph writes.
    /// Blank means write the built-in hOCR config.
    pub config_path: Option<String>,
}

impl LocalTesseractSettings {
    /// The binary to run: the configured one if it is set and non-blank, else
    /// plain `tesseract` for `PATH` to resolve.
    pub fn command(&self) -> &str {
        self.command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("tesseract")
    }

    /// The user's parameter file, if one is set and non-blank.
    pub fn config_path(&self) -> Option<&str> {
        self.config_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

/// How PDF pages are turned into scan images.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct PdfSettings {
    /// Local rendering, or (reserved) a remote service. The microservice
    /// option exists so people with a capable server can spend its CPU
    /// instead of a laptop's; only `Local` is implemented.
    pub backend: PdfRenderBackend,
    /// Explicit location of `libpdfium`, when it is not next to the
    /// executable. A directory or the library file itself.
    pub library_path: Option<String>,
    pub default_dpi: u32,
    pub default_format: PdfImageFormat,
    pub grayscale: bool,
}

impl Default for PdfSettings {
    fn default() -> Self {
        Self {
            backend: PdfRenderBackend::default(),
            library_path: None,
            default_dpi: DEFAULT_DPI,
            default_format: PdfImageFormat::default(),
            grayscale: false,
        }
    }
}

impl PdfSettings {
    /// The configured library path, if one is set and non-blank.
    pub fn library_path(&self) -> Option<&str> {
        self.library_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct OcrServerConfig {
    pub host: String,
    pub port: u16,
}


pub fn settings_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("aethergraph")
        .join("settings.toml")
}

pub fn load() -> AppSettings {
    let Ok(contents) = std::fs::read_to_string(settings_path()) else {
        return AppSettings::default();
    };
    toml::from_str(&contents).unwrap_or_default()
}

pub fn save(settings: &AppSettings) -> io::Result<()> {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let contents = toml::to_string(settings)
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    std::fs::write(path, contents)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A configured server alongside the scalar `ocr_backend` is the shape most
    /// likely to trip TOML's "no bare value after a table" rule, so pin that it
    /// survives a save and a reload.
    #[test]
    fn settings_with_a_server_and_a_backend_round_trip() {
        let settings = AppSettings {
            ocr_backend: OcrBackend::Local,
            ocr_server_1: Some(OcrServerConfig {
                host: "ocr.lan".to_string(),
                port: 3000,
            }),
            ocr_local: LocalTesseractSettings {
                command: Some("/usr/bin/tesseract".to_string()),
                config_path: None,
            },
            ..Default::default()
        };

        let text = toml::to_string(&settings).expect("settings must serialise to TOML");
        let back: AppSettings = toml::from_str(&text).expect("settings must parse back");

        assert_eq!(back.ocr_backend, OcrBackend::Local);
        assert_eq!(back.ocr_local.command(), "/usr/bin/tesseract");
        assert_eq!(back.ocr_server_1.unwrap().host, "ocr.lan");
    }

    /// An install that predates this change still has `ocr_command_format` in
    /// its file and no `ocr_backend`. It must load, keep its servers, and stay
    /// on the microservice rather than silently switching to a local binary
    /// that may not be installed.
    #[test]
    fn settings_predating_the_backend_choice_still_load() {
        let old = r#"
ocr_command_format = "docker"

[ocr_server_1]
host = "ocr.lan"
port = 3000
"#;

        let settings: AppSettings = toml::from_str(old).expect("an older file must still parse");

        assert_eq!(settings.ocr_backend, OcrBackend::Microservice);
        assert_eq!(settings.ocr_server_1.expect("server kept").port, 3000);
        assert_eq!(settings.ocr_local.command(), "tesseract");
    }

    /// A `settings.toml` written before the second renderer landed says
    /// `backend = "local"`, which no longer names a variant. The serde alias is
    /// what keeps that file loading; without it the whole `[pdf]` table would
    /// fail to parse and quietly revert to defaults, moving the user's library
    /// path and DPI along with the renderer.
    #[test]
    fn a_settings_file_naming_the_old_local_backend_still_loads() {
        let old = r#"
[pdf]
backend = "local"
library_path = "/opt/pdfium/libpdfium.so"
default_dpi = 400
default_format = "jpeg"
grayscale = true
"#;

        let settings: AppSettings = toml::from_str(old).expect("an older file must still parse");

        assert_eq!(settings.pdf.backend, PdfRenderBackend::Pdfium);
        assert_eq!(settings.pdf.library_path(), Some("/opt/pdfium/libpdfium.so"));
        assert_eq!(settings.pdf.default_dpi, 400);
        assert!(settings.pdf.grayscale);
    }

    /// Hayro is the default because it is the one that always works: nothing to
    /// install, and macOS will not load PDFium's library at all.
    #[test]
    fn a_fresh_install_renders_with_hayro() {
        let settings: AppSettings = toml::from_str("").expect("empty is valid");
        assert_eq!(settings.pdf.backend, PdfRenderBackend::Hayro);
        assert!(!settings.pdf.backend.can_extract_text());
    }

    #[test]
    fn the_pdf_backend_round_trips_through_toml() {
        for backend in [
            PdfRenderBackend::Hayro,
            PdfRenderBackend::Pdfium,
            PdfRenderBackend::Microservice,
        ] {
            let settings = AppSettings {
                pdf: PdfSettings { backend, ..Default::default() },
                ..Default::default()
            };
            let text = toml::to_string(&settings).expect("settings must serialise");
            let back: AppSettings = toml::from_str(&text).expect("settings must parse back");
            assert_eq!(back.pdf.backend, backend);
        }
    }

    #[test]
    fn an_empty_file_is_the_default_settings() {
        let settings: AppSettings = toml::from_str("").expect("empty is valid");
        assert_eq!(settings.ocr_backend, OcrBackend::Microservice);
        assert_eq!(settings.pdf.default_dpi, DEFAULT_DPI);
    }
}
