//! Taking a page's text from the PDF it was rasterised out of.
//!
//! This is the sibling of the Tesseract scan job in [`super::handlers_api`]:
//! same job shape, same status file pattern, same per-page results, but the
//! characters come from the source PDF instead of a recognition pass.
//!
//! It runs *after* ingest on purpose. A freshly imported page has no crop and
//! no hints, so there is nothing to respect yet; by the time the book has been
//! through Crop and Hint, the same marks that steer Tesseract can steer this —
//! text outside the crop or under a hint is dropped, the dropcaps and images the
//! user marked are injected back exactly as they are for OCR, and a Block hint's
//! characters are harvested in a pass of their own, which is what handing the
//! region to the recogniser by itself amounts to here.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;

use crate::pdf::hocr::{BuildOpts, PageGeometry};
use crate::routes::projects::models::Page;
use crate::routes::projects::{forms::*, hint_blocks, section_map, storage, structure_sync};
use crate::state::AppState;

/// Key for this job's abort handle.
pub fn job_key(machine_name: &str) -> String {
    format!("pdf-text:{machine_name}")
}

/// Is some other job already writing to this project?
///
/// The OCR scan and this one both rewrite `original.html`, so they must never
/// overlap; a PDF import is adding pages underneath us, which is no better.
/// Returns what is in the way, for the message.
pub fn conflicting_job(state: &AppState, machine_name: &str) -> Option<&'static str> {
    let jobs = state.active_jobs.read().unwrap();
    // The OCR scan registers under the bare machine name.
    if jobs.contains_key(machine_name) {
        return Some("an OCR scan is already running for this project");
    }
    if jobs.contains_key(&super::handlers_api_pdf::job_key(machine_name)) {
        return Some("a PDF import is already running for this project");
    }
    if jobs.contains_key(&job_key(machine_name)) {
        return Some("a PDF text import is already running for this project");
    }
    None
}

#[derive(Debug, Deserialize)]
pub struct PdfTextRequest {
    pub indices: Vec<usize>,
    #[serde(default)]
    pub force: bool,
    /// Drop oversized leading capitals rather than recording them as dropcaps.
    #[serde(default)]
    pub ignore_dropcaps: bool,
}

fn error(code: StatusCode, message: &str) -> Response {
    (code, Json(serde_json::json!({ "error": message }))).into_response()
}

pub async fn pdf_text_post(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(payload): Json<PdfTextRequest>,
) -> Response {
    if let Some(reason) = conflicting_job(&state, &machine_name) {
        return error(StatusCode::CONFLICT, reason);
    }

    // Taking a PDF's own text is the one thing Hayro cannot do. Say so once,
    // here, rather than starting a job that would fail identically on every
    // page.
    let backend = state.settings.read().unwrap().pdf.backend;
    if !backend.can_extract_text() {
        return error(
            StatusCode::NOT_IMPLEMENTED,
            &format!(
                "{} can rasterise a PDF but cannot read its own text. Switch \
                 the PDF render backend to PDFium in Settings to take the text \
                 layer, or recognise these pages with OCR instead.",
                backend.label(),
            ),
        );
    }

    let projects_dir = state.projects_dir();
    let pagedb = storage::load_page_db(&storage::pagedb_path(&projects_dir, &machine_name));

    let pages: Vec<Page> = payload
        .indices
        .iter()
        .filter_map(|idx| pagedb.pages.iter().find(|p| p.index == *idx).cloned())
        .collect();

    if pages.is_empty() {
        return error(StatusCode::BAD_REQUEST, "no valid pages");
    }

    // Same guard as the OCR scan: never discard hand edits without being told.
    if !payload.force {
        let conflicts: Vec<String> = pages
            .iter()
            .filter(|p| storage::has_edits(&projects_dir, &machine_name, &p.scan))
            .map(|p| if p.name.is_empty() { p.scan.clone() } else { p.name.clone() })
            .collect();
        if !conflicts.is_empty() {
            return (StatusCode::CONFLICT, Json(ScanConflict { pages: conflicts })).into_response();
        }
    }

    let configured = state
        .settings
        .read()
        .unwrap()
        .pdf
        .library_path()
        .map(|s| s.to_string());

    let status = ScanJobStatus {
        total_pages: pages.len(),
        processed_pages: 0,
        status: JobState::Running,
        results: Vec::new(),
        error: None,
    };
    let _ = storage::save_pdf_text_job_status(&projects_dir, &machine_name, &status);

    let handle = tokio::spawn(run_pdf_text_job(
        state.clone(),
        machine_name.clone(),
        pages,
        backend,
        configured,
        payload.ignore_dropcaps,
        status.clone(),
    ));
    state
        .active_jobs
        .write()
        .unwrap()
        .insert(job_key(&machine_name), handle.abort_handle());

    Json(status).into_response()
}

pub async fn pdf_text_get(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
) -> Response {
    let projects_dir = state.projects_dir();
    match storage::load_pdf_text_job_status(&projects_dir, &machine_name) {
        Some(mut status) => {
            let running = state
                .active_jobs
                .read()
                .unwrap()
                .contains_key(&job_key(&machine_name));
            if status.status == JobState::Running && !running {
                status.status = JobState::Failed;
                status.error = Some("Job interrupted by server restart".to_string());
                let _ = storage::save_pdf_text_job_status(&projects_dir, &machine_name, &status);
            }
            Json(status).into_response()
        }
        None => error(StatusCode::NOT_FOUND, "no PDF text job for this project"),
    }
}

pub async fn pdf_text_delete(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
) -> Response {
    if let Some(handle) = state.active_jobs.write().unwrap().remove(&job_key(&machine_name)) {
        handle.abort();
    }

    let projects_dir = state.projects_dir();
    match storage::load_pdf_text_job_status(&projects_dir, &machine_name) {
        Some(mut status) => {
            if status.status == JobState::Running {
                status.status = JobState::Cancelled;
                let _ = storage::save_pdf_text_job_status(&projects_dir, &machine_name, &status);
            }
            Json(status).into_response()
        }
        None => error(StatusCode::NOT_FOUND, "no PDF text job for this project"),
    }
}

/// Everything a page needs before its PDF can be read, or the reason it cannot.
fn source_for(
    projects_dir: &std::path::Path,
    machine_name: &str,
    page: &Page,
) -> Result<(std::path::PathBuf, u16, u32), String> {
    let Some(name) = page.pdf_source.as_ref() else {
        return Err("this page was not imported from a PDF".to_string());
    };
    let (Some(index), Some(dpi)) = (page.pdf_page, page.pdf_dpi) else {
        return Err("this page is missing its PDF page number or resolution".to_string());
    };
    let path = storage::pdf_source_path(projects_dir, machine_name, name);
    if !path.is_file() {
        return Err(format!("the source PDF '{name}' is no longer in this project"));
    }
    Ok((path, index, dpi))
}

async fn run_pdf_text_job(
    state: AppState,
    machine_name: String,
    pages: Vec<Page>,
    backend: crate::pdf::PdfRenderBackend,
    configured: Option<String>,
    ignore_dropcaps: bool,
    mut status: ScanJobStatus,
) {
    let projects_dir = state.projects_dir();

    for page in pages {
        let result = build_one(
            &projects_dir,
            &machine_name,
            &page,
            backend,
            &configured,
            ignore_dropcaps,
        )
        .await;

        match result {
            Ok(()) => status.results.push(ScanPageResult {
                scan: page.scan.clone(),
                success: true,
                error: None,
            }),
            Err(e) => status.results.push(ScanPageResult {
                scan: page.scan.clone(),
                success: false,
                error: Some(e),
            }),
        }

        status.processed_pages += 1;
        let _ = storage::save_pdf_text_job_status(&projects_dir, &machine_name, &status);
    }

    if status.status == JobState::Running {
        status.status = JobState::Completed;
        let _ = storage::save_pdf_text_job_status(&projects_dir, &machine_name, &status);
    }
    state.active_jobs.write().unwrap().remove(&job_key(&machine_name));
}

/// One page, from PDF characters to a saved `original.html`.
async fn build_one(
    projects_dir: &std::path::Path,
    machine_name: &str,
    page: &Page,
    backend: crate::pdf::PdfRenderBackend,
    configured: &Option<String>,
    ignore_dropcaps: bool,
) -> Result<(), String> {
    let (path, pdf_page, dpi) = source_for(projects_dir, machine_name, page)?;

    let cfg = configured.clone();
    let chars = tokio::task::spawn_blocking(move || {
        crate::pdf::page_chars(backend, cfg.as_deref(), &path, pdf_page, dpi)
    })
    .await
    .map_err(|_| "the PDF reader task panicked".to_string())?
    .map_err(|e| e.to_string())?;

    if chars.is_empty() {
        return Err("this PDF page carries no text layer".to_string());
    }

    // The scan is never actually cut, only masked, so hOCR coordinates live in
    // full-scan space and the crop is simply the region that survives.
    let (w, h) = (page.scan_width as i32, page.scan_height as i32);
    let c = page.crop_edges;
    let keep = [
        c.left as i32,
        c.top as i32,
        w - c.right as i32,
        h - c.bottom as i32,
    ];
    let geom = PageGeometry {
        width: w,
        height: h,
        keep,
        // Every hint type, exactly as `apply_hints_to_image` whites them all
        // out before Tesseract: DropCap and Image come back as structure below,
        // and a Block's own characters are harvested separately after this.
        exclude: page
            .hints
            .iter()
            .map(|hint| hint.area.to_bbox().0)
            .collect(),
    };

    let stem = std::path::Path::new(&page.scan)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| page.scan.clone());

    let built = crate::pdf::hocr::build(&stem, &chars, &geom, &BuildOpts { ignore_dropcaps });
    let mut found_dropcaps = built.dropcaps;

    // A Block hint is excluded from the harvest above, as every hint is, so its
    // characters would simply be lost. Gather them in a pass of their own -- the
    // text-layer twin of handing the region to the recogniser by itself -- with
    // the block's own area as the region that survives and every other hint
    // still excluded. No shift: the characters are already in scan space.
    let mut block_careas = Vec::new();
    for area in hint_blocks::block_areas(&page.hints) {
        let region = area.to_bbox();
        let block_geom = PageGeometry {
            width: w,
            height: h,
            keep: region.intersection(crate::hocr_parser::HocrBbox(keep)).0,
            exclude: crate::image_utils::hints_for_region(&page.hints, region)
                .iter()
                .map(|hint| hint.area.to_bbox().0)
                .collect(),
        };

        let block =
            crate::pdf::hocr::build(&stem, &chars, &block_geom, &BuildOpts { ignore_dropcaps });
        block_careas.extend(block.page.careas);
        found_dropcaps.extend(block.dropcaps);
    }

    // An empty result is worth explaining. "Nothing came out" reads as a bug
    // when in fact the crop or a hint covered everything on the page. A page
    // whose whole text sits inside a Block is not empty, so the blocks are
    // counted here too.
    if built.page.careas.is_empty() && block_careas.is_empty() {
        return Err(if built.excluded > 0 {
            format!(
                "every character on this page ({}) was removed by the crop or a hint",
                built.excluded
            )
        } else {
            "no text could be read from this PDF page".to_string()
        });
    }

    let mut hocr_page = built.page;
    hocr_page.insert_careas_by_position(block_careas);

    // The user's own marks win over anything inferred from font sizes.
    let (mut dropcaps, images) = hint_blocks::injections(&page.hints, ignore_dropcaps);
    dropcaps.extend(found_dropcaps);

    if !dropcaps.is_empty() {
        hocr_page.inject_dropcaps(dropcaps);
    }
    if !images.is_empty() {
        hocr_page.inject_images(images);
    }

    let html = hocr_page.to_hocr_html();
    storage::save_hocr_original(&projects_dir.to_path_buf(), machine_name, &page.scan, &html)
        .map_err(|e| e.to_string())?;

    // The page now holds brand-new output, so every previous block id is gone —
    // the same reasoning as a fresh Tesseract run.
    let edited = storage::hocr_edited_path(&projects_dir.to_path_buf(), machine_name, &page.scan);
    let _ = std::fs::remove_file(edited);
    structure_sync::sync_stems(
        &projects_dir.to_path_buf(),
        machine_name,
        std::slice::from_ref(&page.scan),
    );
    section_map::sync_stems(
        &projects_dir.to_path_buf(),
        machine_name,
        std::slice::from_ref(&page.scan),
    );

    Ok(())
}
