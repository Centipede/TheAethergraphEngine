//! Running a locally installed Tesseract.
//!
//! The alternative to the OCR microservice, for people who would rather spend
//! this machine's CPU than keep a server. The command is deliberately a
//! straight invocation:
//!
//! ```text
//! <command> <image> stdout -l <language> <config>
//! ```
//!
//! which is exactly what the microservice's `tesseract_native.toml` template
//! produces. Anything that is *not* a straight command — docker, podman, a
//! remote host — belongs to the microservice, which already owns that
//! generality; reproducing it here would mean two places to configure the same
//! thing and no clear answer about which one ran.
//!
//! Tesseract writes hOCR to stdout, so nothing is read back from disk except
//! the temporaries this module creates and removes itself.

use crate::app_settings::LocalTesseractSettings;
use crate::ocr_client::OcrPageResult;
use std::path::{Path, PathBuf};
use tokio::process::Command;

/// The Tesseract parameters AetherGraph writes when no config file is
/// configured.
///
/// Byte-identical to what the microservice generates for `config=hocr`
/// (`Apps/OcrMicroService/src/main.rs`), so a page recognised locally and the
/// same page recognised remotely come back shaped the same way. `user_defined_dpi`
/// is what Tesseract infers font sizes from; it is asserted rather than measured,
/// which is why overriding this file is worth offering at all.
const HOCR_CONFIG: &str = "\
tessedit_create_hocr 1
hocr_font_info 0
user_defined_dpi 320
";

/// What a probe of the configured binary found.
pub struct LocalAvailability {
    pub available: bool,
    /// The binary that was probed, after defaulting.
    pub command: String,
    /// First line of `--version`, e.g. `tesseract 5.3.4`.
    pub version: Option<String>,
    /// Directory `--list-langs` reports its language data lives in. Answers
    /// "where do I put a language pack?" without needing a setting for it.
    pub tessdata_dir: Option<String>,
    pub languages: Vec<String>,
    pub error: Option<String>,
}

/// A unique path in the system temp directory.
///
/// Process id plus nanoseconds, matching how the microservice names its own
/// temporaries: two AetherGraph instances sharing a `/tmp` cannot collide.
fn temp_path(kind: &str, extension: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "aethergraph_{kind}_{}_{nanos}.{extension}",
        std::process::id()
    ))
}

/// Run `tesseract --version` and `--list-langs` to prove the binary works.
///
/// Both streams are read because Tesseract moved `--list-langs` from stderr to
/// stdout between major versions; taking whichever carries the header keeps
/// older installs working.
pub async fn availability(settings: &LocalTesseractSettings) -> LocalAvailability {
    let command = settings.command().to_string();

    let version_output = match Command::new(&command).arg("--version").output().await {
        Ok(out) => out,
        Err(e) => {
            return LocalAvailability {
                available: false,
                command: command.clone(),
                version: None,
                tessdata_dir: None,
                languages: Vec::new(),
                error: Some(format!("could not run {command}: {e}")),
            };
        }
    };

    // Tesseract prints its banner to stdout, but be forgiving about it.
    let version_text = merge_streams(&version_output.stdout, &version_output.stderr);
    let version = version_text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string);

    if !version_output.status.success() {
        return LocalAvailability {
            available: false,
            command: command.clone(),
            version,
            tessdata_dir: None,
            languages: Vec::new(),
            error: Some(format!(
                "{command} --version exited with {}",
                exit_label(&version_output.status)
            )),
        };
    }

    // A failure here is not fatal: the binary runs, it just could not list
    // languages, and a scan may still succeed.
    let (tessdata_dir, languages) = match Command::new(&command).arg("--list-langs").output().await
    {
        Ok(out) => parse_languages(&merge_streams(&out.stdout, &out.stderr)),
        Err(_) => (None, Vec::new()),
    };

    // A configured config file that is not there would fail every page, so
    // report it now rather than at the first scan.
    if let Some(path) = settings.config_path() {
        if !Path::new(path).is_file() {
            return LocalAvailability {
                available: false,
                command,
                version,
                tessdata_dir,
                languages,
                error: Some(format!("the configured Tesseract config file is not there: {path}")),
            };
        }
    }

    LocalAvailability {
        available: true,
        command,
        version,
        tessdata_dir,
        languages,
        error: None,
    }
}

/// Pull the tessdata directory and the language list out of `--list-langs`.
///
/// The output is a header naming the directory, then one language per line:
///
/// ```text
/// List of available languages in "/usr/share/tesseract-ocr/5/tessdata/" (3):
/// dan
/// eng
/// osd
/// ```
fn parse_languages(text: &str) -> (Option<String>, Vec<String>) {
    let mut dir = None;
    let mut languages = Vec::new();

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("List of available languages") {
            // The directory is the quoted span, when there is one.
            if let Some(start) = line.find('"') {
                if let Some(len) = line[start + 1..].find('"') {
                    dir = Some(line[start + 1..start + 1 + len].to_string());
                }
            }
            continue;
        }
        // Anything else that looks like a bare code is a language. Lines with
        // whitespace are warnings, not languages.
        if !line.contains(char::is_whitespace) {
            languages.push(line.to_string());
        }
    }

    (dir, languages)
}

fn merge_streams(stdout: &[u8], stderr: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(stdout).to_string();
    if !stderr.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&String::from_utf8_lossy(stderr));
    }
    text
}

fn exit_label(status: &std::process::ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("status {code}"),
        None => "no exit status (killed by a signal)".to_string(),
    }
}

/// Recognise pages with the local binary.
///
/// Pages run one at a time: this is the user's own machine and Tesseract is
/// already internally threaded, so there is nothing to win by starting several
/// and plenty of memory to lose. A page that fails becomes an error on its own
/// result rather than failing the batch, which is how the microservice behaves
/// and what the per-page result rows in Recognise mode expect.
pub async fn run(
    settings: &LocalTesseractSettings,
    pages: Vec<(String, Vec<u8>)>,
    language: &str,
) -> Result<Vec<OcrPageResult>, String> {
    // Written once for the whole batch when AetherGraph owns the config.
    let own_config = match settings.config_path() {
        Some(_) => None,
        None => {
            let path = temp_path("tesseract_hocr", "conf");
            tokio::fs::write(&path, HOCR_CONFIG)
                .await
                .map_err(|e| format!("could not write the Tesseract config: {e}"))?;
            Some(path)
        }
    };

    let config_path = match (&own_config, settings.config_path()) {
        (Some(path), _) => path.to_string_lossy().to_string(),
        (None, Some(configured)) => configured.to_string(),
        // Unreachable: one of the two arms above always holds.
        (None, None) => String::new(),
    };

    let mut results = Vec::with_capacity(pages.len());

    for (upload_name, bytes) in pages {
        let result = run_one(settings.command(), &config_path, &upload_name, bytes, language).await;
        results.push(match result {
            Ok(hocr) => OcrPageResult {
                upload_name,
                hocr: Some(hocr),
                error: None,
            },
            Err(e) => OcrPageResult {
                upload_name,
                hocr: None,
                error: Some(e),
            },
        });
    }

    if let Some(path) = own_config {
        let _ = tokio::fs::remove_file(path).await;
    }

    Ok(results)
}

/// One page: write it out, recognise it, take stdout, remove the temporary.
async fn run_one(
    command: &str,
    config_path: &str,
    upload_name: &str,
    bytes: Vec<u8>,
    language: &str,
) -> Result<String, String> {
    // Keep the original extension so Leptonica picks the right decoder.
    let extension = Path::new(upload_name)
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("png");

    let image_path = temp_path("ocr_page", extension);

    tokio::fs::write(&image_path, &bytes)
        .await
        .map_err(|e| format!("could not write the page for recognition: {e}"))?;

    // Arguments go in one at a time rather than through a shell, so a path
    // with a space in it is not a problem.
    let output = Command::new(command)
        .arg(&image_path)
        .arg("stdout")
        .arg("-l")
        .arg(language)
        .arg(config_path)
        .output()
        .await;

    let _ = tokio::fs::remove_file(&image_path).await;

    let output = output.map_err(|e| format!("could not run {command}: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("{command} exited with {}", exit_label(&output.status))
        } else {
            stderr
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_list_yields_directory_and_codes() {
        let text = "List of available languages in \"/usr/share/tesseract-ocr/5/tessdata/\" (3):\n\
                    dan\neng\nosd\n";
        let (dir, langs) = parse_languages(text);
        assert_eq!(dir.as_deref(), Some("/usr/share/tesseract-ocr/5/tessdata/"));
        assert_eq!(langs, vec!["dan", "eng", "osd"]);
    }

    /// Older Tesseract omits the count and the quoting varies; the codes still
    /// have to come through, and prose lines must not be mistaken for codes.
    #[test]
    fn language_list_ignores_prose_lines() {
        let text = "List of available languages (2):\n\
                    Warning: this is not a language\neng\nosd\n";
        let (dir, langs) = parse_languages(text);
        assert_eq!(dir, None);
        assert_eq!(langs, vec!["eng", "osd"]);
    }

    #[test]
    fn blank_command_falls_back_to_path_lookup() {
        let settings = LocalTesseractSettings {
            command: Some("   ".to_string()),
            config_path: Some(String::new()),
        };
        assert_eq!(settings.command(), "tesseract");
        assert_eq!(settings.config_path(), None);
    }

    #[test]
    fn hocr_config_matches_the_microservice() {
        // Drift here would make a local scan differ from a remote one.
        assert!(HOCR_CONFIG.contains("tessedit_create_hocr 1"));
        assert!(HOCR_CONFIG.contains("hocr_font_info 0"));
        assert!(HOCR_CONFIG.contains("user_defined_dpi 320"));
    }
}
