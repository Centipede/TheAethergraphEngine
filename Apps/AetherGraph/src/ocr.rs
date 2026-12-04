//! Choosing where recognition runs, and sending pages there.
//!
//! Every OCR call site goes through this module. Before it existed, each of the
//! three sites carried its own copy of "server 1 if online, else server 2, else
//! give up", which is why a local backend could not simply be added to one of
//! them.

use crate::app_settings::{LocalTesseractSettings, OcrBackend, OcrServerConfig};
use crate::ocr_client::OcrPageResult;
use crate::ocr_poll::ServerStatus;
use crate::state::AppState;

/// What a resolved OCR backend looks like to a caller.
///
/// The settings are copied out rather than borrowed so a long-running scan job
/// does not hold a lock on, or follow later edits to, the app settings: a job
/// recognises every page with the backend it started with.
pub enum OcrTarget {
    Local(LocalTesseractSettings),
    Service(OcrServerConfig),
}

/// Decide what to recognise with, honouring the configured choice.
///
/// Exclusive by design. `Local` never falls through to a server and
/// `Microservice` never falls back to the local binary: a scan that quietly
/// ran somewhere other than where it was configured to run would be a worse
/// outcome than one that refuses and says why.
pub fn resolve(state: &AppState) -> Result<OcrTarget, String> {
    let settings = state.settings.read().unwrap();

    match settings.ocr_backend {
        OcrBackend::Local => Ok(OcrTarget::Local(settings.ocr_local.clone())),
        OcrBackend::Microservice => {
            let ocr_status = state.ocr_status.read().unwrap();

            // Priority order: the first server is preferred while it answers.
            if matches!(ocr_status.server_1, ServerStatus::Online) {
                if let Some(server) = settings.ocr_server_1.clone() {
                    return Ok(OcrTarget::Service(server));
                }
            }
            if matches!(ocr_status.server_2, ServerStatus::Online) {
                if let Some(server) = settings.ocr_server_2.clone() {
                    return Ok(OcrTarget::Service(server));
                }
            }

            // Name both servers' states: "no OCR server available" left the
            // user with nowhere to look.
            Err(format!(
                "no OCR microservice is online (1st: {}, 2nd: {}). \
                 Check the servers in Settings, or switch OCR to the local Tesseract.",
                describe_status(&ocr_status.server_1),
                describe_status(&ocr_status.server_2),
            ))
        }
    }
}

fn describe_status(status: &ServerStatus) -> &'static str {
    match status {
        ServerStatus::Online => "online",
        ServerStatus::Offline => "offline",
        ServerStatus::Unconfigured => "not configured",
    }
}

/// Recognise pages with an already-resolved backend.
pub async fn run(
    target: &OcrTarget,
    pages: Vec<(String, Vec<u8>)>,
    language: &str,
) -> Result<Vec<OcrPageResult>, String> {
    match target {
        OcrTarget::Local(settings) => crate::ocr_local::run(settings, pages, language).await,
        OcrTarget::Service(server) => {
            crate::ocr_client::call_ocr_service(server, pages, language).await
        }
    }
}
