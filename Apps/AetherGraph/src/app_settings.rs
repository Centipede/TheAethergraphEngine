use crate::pdf::{DEFAULT_DPI, PdfImageFormat, PdfRenderBackend};
use serde::{Deserialize, Serialize};
use std::{io, path::PathBuf};

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct AppSettings {
    #[serde(default)]
    pub ocr_server_1: Option<OcrServerConfig>,
    #[serde(default)]
    pub ocr_server_2: Option<OcrServerConfig>,
    #[serde(default)]
    pub ocr_command_format: OcrCommandFormat,
    #[serde(default)]
    pub pdf: PdfSettings,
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

#[derive(Debug, Clone, Deserialize, Serialize, Default, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum OcrCommandFormat {
    #[default]
    Native,
    Docker,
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
