//! PDF ingestion endpoints.
//!
//! A PDF is uploaded once into `pages/sources/`, probed and previewed without
//! touching the book, and then imported as a cancellable background job that
//! rasterises each selected page into `pages/scans/`.
//!
//! Every Pdfium call happens inside `spawn_blocking`: rasterising at 320 DPI is
//! hundreds of milliseconds of CPU-bound FFI and must not run on a Tokio
//! worker. The import renders one page per blocking task, with await points in
//! between, because `AbortHandle::abort` cannot interrupt a blocking task —
//! only the gaps between them.

use axum::{
    Json,
    extract::{Multipart, Path, Query, State},
    http::{StatusCode, header},
    response::IntoResponse,
};

use crate::pdf::{self, PdfError, PdfImageFormat, RenderOpts, naming};
use crate::routes::projects::forms::{
    JobState, PdfAvailability, PdfImportConflict, PdfImportJobStatus, PdfImportPageResult,
    PdfImportRequest, PdfNamePreviewRequest, PdfNamePreviewResponse, PdfPreviewQuery,
    PdfProbeQuery, PdfProbeResponse, PdfSourceResponse, PdfTextQuery, PdfTextResponse,
};
use crate::routes::projects::models::{IMPORT_ORDER_GAP, Page};
use crate::routes::projects::{images, storage};
use crate::state::AppState;

/// Upload cap for a source PDF. Generous: a 600-page colour scan is large.
const MAX_SOURCE_BYTES: usize = 2 * 1024 * 1024 * 1024;

/// Key under which a PDF import registers itself in `state.active_jobs`.
///
/// Prefixed so it cannot be mistaken for the OCR job's bare `machine_name`,
/// which `scan_pages_get` uses for its server-restart detection.
pub fn job_key(machine_name: &str) -> String {
    format!("pdf-import:{machine_name}")
}

/// The renderer chosen in Settings.
fn configured_backend(state: &AppState) -> pdf::PdfRenderBackend {
    state.settings.read().unwrap().pdf.backend
}

fn configured_library_path(state: &AppState) -> Option<String> {
    state
        .settings
        .read()
        .unwrap()
        .pdf
        .library_path()
        .map(str::to_string)
}

/// Map a backend error onto a status code. A missing library is a server
/// configuration problem, not a bad request.
fn pdf_error_response(err: PdfError) -> axum::response::Response {
    let status = match err {
        PdfError::LibraryUnavailable(_) | PdfError::BackendUnavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE
        }
        // Not a bad request: the document is fine, this renderer just cannot
        // do what was asked of it.
        PdfError::TextUnavailable(_) => StatusCode::NOT_IMPLEMENTED,
        PdfError::Document(_) | PdfError::Page { .. } => StatusCode::BAD_REQUEST,
        PdfError::Encode(_) | PdfError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (
        status,
        Json(serde_json::json!({ "error": err.to_string() })),
    )
        .into_response()
}

/// Reject a backend that is configured but not implemented.
///
/// An early guard, so a reserved backend answers once at the top of a handler
/// rather than in the middle of a job. The dispatch in [`pdf`] refuses it again
/// on its own account.
fn check_backend(state: &AppState) -> Result<(), PdfError> {
    match configured_backend(state) {
        pdf::PdfRenderBackend::Hayro | pdf::PdfRenderBackend::Pdfium => Ok(()),
        pdf::PdfRenderBackend::Microservice => Err(PdfError::BackendUnavailable(
            "PDF rendering via a microservice is not implemented yet; \
             choose Hayro or PDFium in Settings."
                .to_string(),
        )),
    }
}

/// Resolve a source name from the URL against what the project actually holds.
///
/// Comparing against the directory listing rather than sanitising the input is
/// what makes path traversal impossible here.
fn resolve_source(
    state: &AppState,
    machine_name: &str,
    name: &str,
) -> Result<std::path::PathBuf, axum::response::Response> {
    if !storage::is_valid_machine_name(machine_name) {
        return Err(StatusCode::BAD_REQUEST.into_response());
    }
    let known = storage::list_pdf_sources(&state.projects_dir, machine_name);
    if !known.iter().any(|n| n == name) {
        return Err((
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": format!("no source PDF named '{name}' in this project") })),
        )
            .into_response());
    }
    Ok(storage::pdf_source_path(&state.projects_dir, machine_name, name))
}

// ── Availability ─────────────────────────────────────────────────────────

/// Whether PDF import can run. The UI calls this to decide whether to enable
/// its PDF buttons, so it must never fail.
pub async fn pdf_availability_get(State(state): State<AppState>) -> impl IntoResponse {
    let configured = configured_library_path(&state);
    let backend = configured_backend(&state);

    let availability =
        tokio::task::spawn_blocking(move || pdf::availability(backend, configured.as_deref()))
            .await
            .map(|a| PdfAvailability {
                available: a.available,
                backend: a.backend,
                can_extract_text: a.can_extract_text,
                library: a.library,
                pinned_release: a.pinned_release,
                error: a.error,
            })
            .unwrap_or_else(|e| PdfAvailability {
                available: false,
                backend,
                can_extract_text: false,
                library: None,
                pinned_release: None,
                error: Some(format!("could not probe the PDF renderer: {e}")),
            });

    Json(availability)
}

// ── Sources ──────────────────────────────────────────────────────────────

pub async fn pdf_sources_get(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
) -> impl IntoResponse {
    if !storage::is_valid_machine_name(&machine_name) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    Json(storage::list_pdf_sources(&state.projects_dir, &machine_name)).into_response()
}

/// Store an uploaded PDF in the project and report its page count.
///
/// Kept after import: re-rendering at another DPI should not need a second
/// upload, and the later text-layer work needs the original.
pub async fn pdf_source_post(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    mut multipart: Multipart,
) -> impl IntoResponse {
    if !storage::is_valid_machine_name(&machine_name) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let pages_dir = state.projects_dir.join(&machine_name).join("pages");
    if !pages_dir.exists() {
        return StatusCode::NOT_FOUND.into_response();
    }
    if let Err(e) = check_backend(&state) {
        return pdf_error_response(e);
    }

    let sources_dir = storage::pdf_sources_dir(&state.projects_dir, &machine_name);
    if std::fs::create_dir_all(&sources_dir).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }

    let mut stored: Option<(String, u64)> = None;

    while let Ok(Some(field)) = multipart.next_field().await {
        let Some(filename) = field.file_name().map(str::to_string) else {
            continue;
        };
        if !filename.to_ascii_lowercase().ends_with(".pdf") {
            continue;
        }
        let Ok(data) = field.bytes().await else {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "upload was interrupted" })),
            )
                .into_response();
        };
        if data.len() > MAX_SOURCE_BYTES {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(serde_json::json!({ "error": "that PDF is too large to import" })),
            )
                .into_response();
        }
        if !data.starts_with(b"%PDF") {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "that file is not a PDF" })),
            )
                .into_response();
        }

        let name = format!("{}.pdf", naming::sanitize_stem(&filename));
        let name = images::resolve_scan_filename(&sources_dir, &name);
        if std::fs::write(sources_dir.join(&name), &data).is_err() {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        stored = Some((name, data.len() as u64));
        break;
    }

    let Some((name, size_bytes)) = stored else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "choose a PDF file to import" })),
        )
            .into_response();
    };

    // Confirm the renderer can actually open it before reporting success, so a
    // corrupt file fails here rather than at preview time.
    let path = sources_dir.join(&name);
    let configured = configured_library_path(&state);
    let backend = configured_backend(&state);
    let count = tokio::task::spawn_blocking(move || {
        pdf::page_count(backend, configured.as_deref(), &path)
    })
    .await;

    match count {
        Ok(Ok(page_count)) => Json(PdfSourceResponse { name, size_bytes, page_count }).into_response(),
        Ok(Err(e)) => {
            // Do not keep a source we cannot read.
            let _ = std::fs::remove_file(sources_dir.join(&name));
            pdf_error_response(e)
        }
        Err(e) => {
            let _ = std::fs::remove_file(sources_dir.join(&name));
            pdf_error_response(PdfError::Io(format!("render task failed: {e}")))
        }
    }
}

pub async fn pdf_source_delete(
    State(state): State<AppState>,
    Path((machine_name, name)): Path<(String, String)>,
) -> impl IntoResponse {
    let path = match resolve_source(&state, &machine_name, &name) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    match std::fs::remove_file(path) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

// ── Probe, preview, text ─────────────────────────────────────────────────

/// Report a source's geometry and whether it carries text, plus the filename
/// to prefill the import field with. Writes nothing to the book.
pub async fn pdf_probe_get(
    State(state): State<AppState>,
    Path((machine_name, name)): Path<(String, String)>,
    Query(query): Query<PdfProbeQuery>,
) -> impl IntoResponse {
    let path = match resolve_source(&state, &machine_name, &name) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    if let Err(e) = check_backend(&state) {
        return pdf_error_response(e);
    }

    let defaults = state.settings.read().unwrap().pdf.clone();
    let dpi = query
        .dpi
        .unwrap_or(defaults.default_dpi)
        .clamp(pdf::MIN_DPI, pdf::MAX_DPI);

    let configured = configured_library_path(&state);
    let backend = configured_backend(&state);
    let probe = tokio::task::spawn_blocking(move || {
        pdf::probe(backend, configured.as_deref(), &path, dpi)
    })
    .await;

    let probe = match probe {
        Ok(Ok(p)) => p,
        Ok(Err(e)) => return pdf_error_response(e),
        Err(e) => return pdf_error_response(PdfError::Io(format!("probe task failed: {e}"))),
    };

    // Continue the project's existing numbering if it has one.
    let pagedb = storage::load_page_db(&state.project_pagesdb_path(&machine_name));
    let scans: Vec<&str> = pagedb.pages.iter().map(|p| p.scan.as_str()).collect();
    let suggested = naming::suggest_pattern(scans, &name);

    Json(PdfProbeResponse {
        name,
        page_count: probe.page_count,
        has_text_layer: probe.has_text_layer,
        text_layer: probe.text_layer,
        pages: probe.pages,
        dpi,
        suggested_first_filename: suggested.stem_for(suggested.start),
    })
    .into_response()
}

/// Render one page and return it as an image, so the render can be judged
/// before committing to an import.
pub async fn pdf_preview_get(
    State(state): State<AppState>,
    Path((machine_name, name)): Path<(String, String)>,
    Query(query): Query<PdfPreviewQuery>,
) -> impl IntoResponse {
    let path = match resolve_source(&state, &machine_name, &name) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    if let Err(e) = check_backend(&state) {
        return pdf_error_response(e);
    }

    let defaults = state.settings.read().unwrap().pdf.clone();
    let opts = RenderOpts {
        dpi: query.dpi.unwrap_or(defaults.default_dpi),
        // Always JPEG for the preview: it is a screen image, and a 320 DPI
        // PNG of a full page is a needlessly large thing to push at a browser.
        format: PdfImageFormat::Jpeg,
        grayscale: query.grayscale.unwrap_or(defaults.grayscale),
    }
    .with_clamped_dpi();

    let configured = configured_library_path(&state);
    let backend = configured_backend(&state);
    let page = query.page;
    let rendered = tokio::task::spawn_blocking(move || {
        pdf::render_page(backend, configured.as_deref(), &path, page, &opts)
    })
    .await;

    match rendered {
        Ok(Ok(bytes)) => (
            [
                (header::CONTENT_TYPE, "image/jpeg"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response(),
        Ok(Err(e)) => pdf_error_response(e),
        Err(e) => pdf_error_response(PdfError::Io(format!("render task failed: {e}"))),
    }
}

/// A page's embedded text.
///
/// Read-only. It exists so the quality of a born-digital PDF's own text can be
/// judged in the import dialog; turning it into hOCR is deliberately out of
/// scope for now.
pub async fn pdf_text_get(
    State(state): State<AppState>,
    Path((machine_name, name)): Path<(String, String)>,
    Query(query): Query<PdfTextQuery>,
) -> impl IntoResponse {
    let path = match resolve_source(&state, &machine_name, &name) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    if let Err(e) = check_backend(&state) {
        return pdf_error_response(e);
    }

    let configured = configured_library_path(&state);
    let backend = configured_backend(&state);
    let page = query.page;
    let text = tokio::task::spawn_blocking(move || {
        pdf::page_text(backend, configured.as_deref(), &path, page)
    })
    .await;

    match text {
        Ok(Ok(text)) => Json(PdfTextResponse {
            page,
            has_text: !text.trim().is_empty(),
            text,
        })
        .into_response(),
        Ok(Err(e)) => pdf_error_response(e),
        Err(e) => pdf_error_response(PdfError::Io(format!("text task failed: {e}"))),
    }
}

// ── Naming dry-run ───────────────────────────────────────────────────────

/// Work out what an import *would* be named, without importing.
///
/// Lets the dialog echo the first and last filename, and warn about conflicts,
/// while the user is still typing.
pub async fn pdf_names_post(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(payload): Json<PdfNamePreviewRequest>,
) -> impl IntoResponse {
    let path = match resolve_source(&state, &machine_name, &payload.source) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let configured = configured_library_path(&state);
    let backend = configured_backend(&state);
    let count = match tokio::task::spawn_blocking(move || {
        pdf::page_count(backend, configured.as_deref(), &path)
    })
    .await
    {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return pdf_error_response(e),
        Err(e) => return pdf_error_response(PdfError::Io(format!("probe task failed: {e}"))),
    };

    let pages = match select_pages(count, payload.from_page, payload.to_page) {
        Ok(p) => p,
        Err(message) => {
            return Json(PdfNamePreviewResponse {
                count: 0,
                first: None,
                last: None,
                conflicts: Vec::new(),
                error: Some(message),
            })
            .into_response();
        }
    };

    let format = payload
        .format
        .unwrap_or(state.settings.read().unwrap().pdf.default_format);

    let pattern = match naming::parse_pattern(&payload.first_page_filename) {
        Ok(p) => p,
        Err(e) => {
            return Json(PdfNamePreviewResponse {
                count: 0,
                first: None,
                last: None,
                conflicts: Vec::new(),
                error: Some(e.to_string()),
            })
            .into_response();
        }
    };

    let planned = match naming::plan_names(&pattern, &pages, format.extension()) {
        Ok(p) => p,
        Err(e) => {
            return Json(PdfNamePreviewResponse {
                count: 0,
                first: None,
                last: None,
                conflicts: Vec::new(),
                error: Some(e.to_string()),
            })
            .into_response();
        }
    };

    let pagedb = storage::load_page_db(&state.project_pagesdb_path(&machine_name));
    let existing = storage::existing_scan_stems(&state.projects_dir, &machine_name, &pagedb);

    Json(PdfNamePreviewResponse {
        count: planned.len(),
        first: planned.first().map(|p| p.filename.clone()),
        last: planned.last().map(|p| p.filename.clone()),
        conflicts: naming::collisions(&planned, &existing),
        error: None,
    })
    .into_response()
}

/// Expand an inclusive, zero-based page range against a document's length.
fn select_pages(count: u16, from: Option<u16>, to: Option<u16>) -> Result<Vec<u16>, String> {
    if count == 0 {
        return Err("that PDF has no pages".to_string());
    }
    let last = count - 1;
    let from = from.unwrap_or(0);
    let to = to.unwrap_or(last);

    if from > last {
        return Err(format!(
            "the first page ({}) is past the end of a {count}-page document",
            from + 1
        ));
    }
    if to > last {
        return Err(format!(
            "the last page ({}) is past the end of a {count}-page document",
            to + 1
        ));
    }
    if from > to {
        return Err("the first page must not come after the last".to_string());
    }

    Ok((from..=to).collect())
}

// ── Import job ───────────────────────────────────────────────────────────

pub async fn pdf_import_post(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(payload): Json<PdfImportRequest>,
) -> impl IntoResponse {
    let source_path = match resolve_source(&state, &machine_name, &payload.source) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    if let Err(e) = check_backend(&state) {
        return pdf_error_response(e);
    }
    if payload.after.is_some() && payload.before.is_some() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "give either 'after' or 'before', not both" })),
        )
            .into_response();
    }

    // One page-mutating job per project at a time. The OCR job registers under
    // the bare machine name; this one under a prefixed key.
    {
        let active = state.active_jobs.read().unwrap();
        if active.contains_key(&job_key(&machine_name)) {
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({ "error": "a PDF import is already running for this project" })),
            )
                .into_response();
        }
        if active.contains_key(&machine_name) {
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({
                    "error": "an OCR scan job is running for this project; \
                              both change the page list, so wait for it to finish"
                })),
            )
                .into_response();
        }
    }

    let settings = state.settings.read().unwrap().pdf.clone();
    let opts = RenderOpts {
        dpi: payload.dpi.unwrap_or(settings.default_dpi),
        format: payload.format.unwrap_or(settings.default_format),
        grayscale: payload.grayscale.unwrap_or(settings.grayscale),
    }
    .with_clamped_dpi();

    let configured = configured_library_path(&state);
    // Fixed once, as the job starts. Changing the renderer in Settings halfway
    // through an import must not swap renderers mid-book.
    let backend = configured_backend(&state);

    // Resolve the page selection against the real document.
    let probe_path = source_path.clone();
    let probe_configured = configured.clone();
    let count = match tokio::task::spawn_blocking(move || {
        pdf::page_count(backend, probe_configured.as_deref(), &probe_path)
    })
    .await
    {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return pdf_error_response(e),
        Err(e) => return pdf_error_response(PdfError::Io(format!("probe task failed: {e}"))),
    };

    let pages = match select_pages(count, payload.from_page, payload.to_page) {
        Ok(p) => p,
        Err(message) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": message })),
            )
                .into_response();
        }
    };

    let pattern = match naming::parse_pattern(&payload.first_page_filename) {
        Ok(p) => p,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": e.to_string() })),
            )
                .into_response();
        }
    };

    let planned = match naming::plan_names(&pattern, &pages, opts.format.extension()) {
        Ok(p) => p,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": e.to_string() })),
            )
                .into_response();
        }
    };

    // Refuse up front rather than silently letter-suffixing: a conflict means
    // the chosen numbering overlaps pages the book already has, and quietly
    // writing `side-437b.png` would hide that.
    let pagedb = storage::load_page_db(&state.project_pagesdb_path(&machine_name));
    let existing = storage::existing_scan_stems(&state.projects_dir, &machine_name, &pagedb);
    let conflicts = naming::collisions(&planned, &existing);
    if !conflicts.is_empty() {
        return (
            StatusCode::CONFLICT,
            Json(PdfImportConflict {
                error: format!(
                    "{} of the names this would create already exist in the project",
                    conflicts.len()
                ),
                conflicts,
            }),
        )
            .into_response();
    }
    let internal = naming::internal_duplicates(&planned);
    if !internal.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(PdfImportConflict {
                error: "the chosen numbering would reuse a name within this import".to_string(),
                conflicts: internal,
            }),
        )
            .into_response();
    }

    let status = PdfImportJobStatus {
        source: payload.source.clone(),
        total_pages: planned.len(),
        processed_pages: 0,
        status: JobState::Running,
        results: Vec::new(),
        error: None,
    };
    if let Err(e) = storage::save_pdf_job_status(&state.projects_dir, &machine_name, &status) {
        return pdf_error_response(PdfError::Io(e.to_string()));
    }

    let handle = tokio::spawn(run_import_job(
        state.clone(),
        machine_name.clone(),
        source_path,
        backend,
        configured,
        planned,
        opts,
        payload.after,
        payload.before,
        payload.import_text,
        status.clone(),
    ));

    state
        .active_jobs
        .write()
        .unwrap()
        .insert(job_key(&machine_name), handle.abort_handle());

    Json(status).into_response()
}

#[allow(clippy::too_many_arguments)]
async fn run_import_job(
    state: AppState,
    machine_name: String,
    source_path: std::path::PathBuf,
    backend: pdf::PdfRenderBackend,
    configured: Option<String>,
    planned: Vec<naming::PlannedPage>,
    opts: RenderOpts,
    after: Option<usize>,
    before: Option<usize>,
    import_text: bool,
    mut status: PdfImportJobStatus,
) {
    let projects_dir = state.projects_dir();
    let pages_dir = projects_dir.join(&machine_name).join("pages");
    let scans_dir = pages_dir.join("scans");
    let thumbs_dir = pages_dir.join("thumbs");
    let source_name = source_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string());

    if std::fs::create_dir_all(&scans_dir).is_err() || std::fs::create_dir_all(&thumbs_dir).is_err()
    {
        status.status = JobState::Failed;
        status.error = Some("could not create the project's image directories".to_string());
        let _ = storage::save_pdf_job_status(&projects_dir, &machine_name, &status);
        state.active_jobs.write().unwrap().remove(&job_key(&machine_name));
        return;
    }

    let pagedb_path = storage::pagedb_path(&projects_dir, &machine_name);

    // Batch number and import-order base are fixed once, from the state of the
    // book as the import starts.
    let (batch, base_import_order, initial_len) = {
        let db = storage::load_page_db(&pagedb_path);
        let base = db
            .pages
            .iter()
            .map(|p| p.import_order)
            .max()
            .map_or(0, |max| max + IMPORT_ORDER_GAP);
        (db.next_batch, base, db.pages.len())
    };

    // Where the first imported page goes. Subsequent pages follow it, so the
    // imported run keeps the document's own order.
    let mut insert_at = match (after, before) {
        (Some(after), None) => Some((after + 1).min(initial_len)),
        (None, Some(before)) => Some(before.min(initial_len)),
        _ => None,
    };

    for (i, plan) in planned.iter().enumerate() {
        let path = source_path.clone();
        let cfg = configured.clone();
        let page_index = plan.pdf_page_index;
        let render_opts = opts;

        // One blocking task per page: `abort()` cannot interrupt a blocking
        // task, only the await between them, so this is what makes the job
        // cancellable.
        let rendered = tokio::task::spawn_blocking(move || {
            pdf::render_page(backend, cfg.as_deref(), &path, page_index, &render_opts)
        })
        .await;

        let bytes = match rendered {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(e)) => {
                status.results.push(PdfImportPageResult {
                    pdf_page: page_index,
                    scan: plan.filename.clone(),
                    success: false,
                    error: Some(e.to_string()),
                });
                status.processed_pages += 1;
                let _ = storage::save_pdf_job_status(&projects_dir, &machine_name, &status);
                continue;
            }
            Err(e) => {
                status.results.push(PdfImportPageResult {
                    pdf_page: page_index,
                    scan: plan.filename.clone(),
                    success: false,
                    error: Some(format!("render task failed: {e}")),
                });
                status.processed_pages += 1;
                let _ = storage::save_pdf_job_status(&projects_dir, &machine_name, &status);
                continue;
            }
        };

        if let Err(e) = std::fs::write(scans_dir.join(&plan.filename), &bytes) {
            status.results.push(PdfImportPageResult {
                pdf_page: page_index,
                scan: plan.filename.clone(),
                success: false,
                error: Some(format!("could not write {}: {e}", plan.filename)),
            });
            status.processed_pages += 1;
            let _ = storage::save_pdf_job_status(&projects_dir, &machine_name, &status);
            continue;
        }

        let thumb_name = format!("{}.jpg", plan.stem);
        let (sw, sh, tw, th) = images::generate_thumb(&bytes, &thumbs_dir.join(&thumb_name))
            .unwrap_or((0, 0, 0, 0));

        let page = Page {
            index: 0,
            name: String::new(),
            scan: plan.filename.clone(),
            scan_width: sw,
            scan_height: sh,
            thumb: thumb_name,
            thumb_width: tw,
            thumb_height: th,
            batch,
            import_order: base_import_order + (i as u32) * IMPORT_ORDER_GAP,
            // Remember the way back to the PDF, so the text layer can be taken
            // later, once the page has a crop and hints worth respecting.
            pdf_source: source_name.clone(),
            pdf_page: Some(page_index),
            pdf_dpi: Some(opts.dpi),
            ..Page::default()
        };

        // Re-read rather than holding a copy across the whole run: rendering a
        // page takes long enough that the user may well have renamed pages in
        // the page list meanwhile, and a stale copy would silently undo that.
        let mut pagedb = storage::load_page_db(&pagedb_path);
        pagedb.next_batch = pagedb.next_batch.max(batch + 1);

        match insert_at {
            Some(pos) => {
                let pos = pos.min(pagedb.pages.len());
                pagedb.pages.insert(pos, page);
                insert_at = Some(pos + 1);
            }
            None => pagedb.pages.push(page),
        }

        // Saved per page, so a cancelled or crashed job leaves a coherent book
        // rather than losing everything rendered so far.
        storage::reindex(&mut pagedb);
        let _ = storage::save_page_db(&pagedb_path, &pagedb);

        // Whole-page text, with no crop or hints to respect: this page has only
        // just come into existence. A failure here is reported on the page but
        // does not fail the import — the scan itself is already written, and
        // the text can be taken again from Recognise.
        if import_text {
            if let Err(e) = import_page_text(
                &projects_dir,
                &machine_name,
                &source_path,
                backend,
                configured.as_deref(),
                page_index,
                &opts,
                &plan.filename,
                sw,
                sh,
            ) {
                status.results.push(PdfImportPageResult {
                    pdf_page: page_index,
                    scan: plan.filename.clone(),
                    success: true,
                    error: Some(format!("page imported, but its text was not: {e}")),
                });
                status.processed_pages += 1;
                let _ = storage::save_pdf_job_status(&projects_dir, &machine_name, &status);
                continue;
            }
        }

        status.results.push(PdfImportPageResult {
            pdf_page: page_index,
            scan: plan.filename.clone(),
            success: true,
            error: None,
        });
        status.processed_pages += 1;
        let _ = storage::save_pdf_job_status(&projects_dir, &machine_name, &status);
    }

    if status.status == JobState::Running {
        let failures = status.results.iter().filter(|r| !r.success).count();
        status.status = if failures == status.results.len() && !status.results.is_empty() {
            status.error = Some("every page failed to render".to_string());
            JobState::Failed
        } else {
            if failures > 0 {
                status.error = Some(format!("{failures} page(s) failed to render"));
            }
            JobState::Completed
        };
        let _ = storage::save_pdf_job_status(&projects_dir, &machine_name, &status);
    }

    state.active_jobs.write().unwrap().remove(&job_key(&machine_name));
}

pub async fn pdf_import_get(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
) -> impl IntoResponse {
    let projects_dir = state.projects_dir();
    match storage::load_pdf_job_status(&projects_dir, &machine_name) {
        Some(mut status) => {
            if status.status == JobState::Running {
                let active = state.active_jobs.read().unwrap();
                if !active.contains_key(&job_key(&machine_name)) {
                    // Marked running on disk with no handle in memory: the
                    // server restarted under it.
                    status.status = JobState::Failed;
                    status.error = Some("Import interrupted by server restart".to_string());
                    let _ = storage::save_pdf_job_status(&projects_dir, &machine_name, &status);
                }
            }
            Json(status).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn pdf_import_delete(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
) -> impl IntoResponse {
    let projects_dir = state.projects_dir();

    if let Some(handle) = state
        .active_jobs
        .write()
        .unwrap()
        .remove(&job_key(&machine_name))
    {
        handle.abort();
    }

    match storage::load_pdf_job_status(&projects_dir, &machine_name) {
        Some(mut status) => {
            if status.status == JobState::Running {
                status.status = JobState::Cancelled;
                let _ = storage::save_pdf_job_status(&projects_dir, &machine_name, &status);
            }
            Json(status).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_key_cannot_collide_with_the_ocr_job() {
        assert_ne!(job_key("book"), "book");
        assert_eq!(job_key("book"), "pdf-import:book");
    }

    #[test]
    fn whole_document_is_selected_by_default() {
        assert_eq!(select_pages(3, None, None).unwrap(), [0, 1, 2]);
    }

    #[test]
    fn an_inclusive_range_is_honoured() {
        assert_eq!(select_pages(10, Some(2), Some(4)).unwrap(), [2, 3, 4]);
        assert_eq!(select_pages(10, Some(9), Some(9)).unwrap(), [9]);
        assert_eq!(select_pages(10, Some(5), None).unwrap(), [5, 6, 7, 8, 9]);
        assert_eq!(select_pages(10, None, Some(1)).unwrap(), [0, 1]);
    }

    #[test]
    fn out_of_range_and_inverted_selections_are_rejected() {
        assert!(select_pages(0, None, None).is_err());
        assert!(select_pages(3, Some(3), None).is_err());
        assert!(select_pages(3, None, Some(3)).is_err());
        assert!(select_pages(3, Some(2), Some(1)).is_err());
    }

    #[test]
    fn range_errors_are_reported_in_human_page_numbers() {
        let err = select_pages(3, Some(7), None).unwrap_err();
        // Zero-based 7 is page 8 to a reader.
        assert!(err.contains("(8)"), "got {err}");
    }
}

/// Build hOCR for a page straight out of the PDF, at import time.
///
/// Deliberately geometry-free beyond the page box: nothing has been cropped or
/// hinted yet. [`super::handlers_api_pdf_text`] is the version that respects
/// those, once they exist.
#[allow(clippy::too_many_arguments)]
fn import_page_text(
    projects_dir: &std::path::Path,
    machine_name: &str,
    source_path: &std::path::Path,
    backend: pdf::PdfRenderBackend,
    configured: Option<&str>,
    page_index: u16,
    opts: &RenderOpts,
    scan_filename: &str,
    scan_width: u32,
    scan_height: u32,
) -> Result<(), String> {
    let chars = pdf::page_chars(backend, configured, source_path, page_index, opts.dpi)
        .map_err(|e| e.to_string())?;
    if chars.is_empty() {
        return Err("no text layer on this page".to_string());
    }

    let stem = std::path::Path::new(scan_filename)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| scan_filename.to_string());

    let built = crate::pdf::hocr::build(
        &stem,
        &chars,
        &crate::pdf::hocr::PageGeometry::whole(scan_width, scan_height),
        &crate::pdf::hocr::BuildOpts::default(),
    );
    if built.page.careas.is_empty() {
        return Err("no text could be read from this PDF page".to_string());
    }
    let mut page = built.page;
    if !built.dropcaps.is_empty() {
        page.inject_dropcaps(built.dropcaps);
    }

    storage::save_hocr_original(
        &projects_dir.to_path_buf(),
        machine_name,
        scan_filename,
        &page.to_hocr_html(),
    )
    .map_err(|e| e.to_string())?;

    crate::routes::projects::structure_sync::sync_stems(
        &projects_dir.to_path_buf(),
        machine_name,
        std::slice::from_ref(&scan_filename.to_string()),
    );
    crate::routes::projects::section_map::sync_stems(
        &projects_dir.to_path_buf(),
        machine_name,
        std::slice::from_ref(&scan_filename.to_string()),
    );
    Ok(())
}
