use crate::routes::projects::forms::{
    CreateProject, IngestQuery, RemoveRequest, ScanConflict, ScanPageResult, ScanRequest,
    SettingsUpdate, AutoAssistRequest, AutoBridgeRequest, OcrLocalAvailability,
    ScanJobStatus, JobState, AgentFocusResponse, SyncHeadlinesRequest,
    SectionPropertiesRequest, FlowsRequest, NumberingRequest, AddSectionsRequest, DeleteSectionsRequest,
    OrganiseSectionsRequest,
};
use crate::routes::projects::models::{IMPORT_ORDER_GAP, Page, PageDb, Project, StructureDb};
use crate::routes::projects::{
    hint_blocks, images, section_map, storage, structure_commit, structure_edit, structure_paths,
    structure_sync, structure_validate,
};
use crate::routes::projects::structure_commit::Commit;
use crate::state::AppState;
use crate::hocr_parser::ParserConfig;
use crate::hocr_parser::navigation::{preceding_block, succeeding_block};
use axum::Json;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse};
use tokio::fs;

pub async fn settings_service_status_get(State(state): State<AppState>) -> impl IntoResponse {
    Json(storage::check_service_status(&state))
}

pub async fn settings_get(State(state): State<AppState>) -> impl IntoResponse {
    Json(storage::read_settings(&state))
}

/// Probe the configured local Tesseract, so a missing install or a mistyped
/// path is visible in Settings instead of failing the first scan.
///
/// No `spawn_blocking`, unlike the PDFium probe: spawning a process is already
/// asynchronous, and nothing here occupies a worker thread.
pub async fn ocr_local_availability_get(State(state): State<AppState>) -> impl IntoResponse {
    let settings = state.settings.read().unwrap().ocr_local.clone();
    let probed = crate::ocr_local::availability(&settings).await;

    Json(OcrLocalAvailability {
        available: probed.available,
        command: probed.command,
        version: probed.version,
        tessdata_dir: probed.tessdata_dir,
        languages: probed.languages,
        error: probed.error,
    })
}

pub async fn settings_post(
    State(state): State<AppState>,
    Json(payload): Json<SettingsUpdate>,
) -> impl IntoResponse {
    match storage::write_settings(&state, &payload) {
        Ok(()) => Json(storage::read_settings(&state)).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": err.to_string() })),
        )
            .into_response(),
    }
}

pub async fn list_projects(State(state): State<AppState>) -> impl IntoResponse {
    Json(storage::read_project_entries(&state))
}

pub async fn create_project(
    State(state): State<AppState>,
    Json(mut payload): Json<CreateProject>,
) -> impl IntoResponse {
    payload.machine_name = payload.machine_name.trim().to_string();
    payload.name = payload.name.trim().to_string();

    if !storage::is_valid_machine_name(&payload.machine_name) || payload.name.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": "invalid name"})),
        )
            .into_response();
    }

    let project_dir = state.projects_dir.join(&payload.machine_name);
    if project_dir.exists() {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({"error": "project already exists"})),
        )
            .into_response();
    }

    match storage::create_project_on_disk(&state, &payload.name, &payload.machine_name) {
        Ok(_) => (
            StatusCode::CREATED,
            Json(storage::read_project(&state.projects_dir, &payload.machine_name).unwrap()),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

pub async fn get_project_metadata(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
) -> impl IntoResponse {
    let project = match storage::read_project(&state.projects_dir, &machine_name) {
        Ok(project) => project,
        Err(status) => return status.into_response(),
    };

    Json(project).into_response()
}

pub async fn put_project_metadata(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(project): Json<crate::routes::projects::models::Project>,
) -> impl IntoResponse {
    let current_project = match storage::read_project(&state.projects_dir, &machine_name) {
        Ok(p) => p,
        Err(status) => return status.into_response(),
    };

    let current_flows: std::collections::HashSet<&String> =
        current_project.flows.iter().map(|f| &f.name).collect();
    let new_flows: std::collections::HashSet<&String> =
        project.flows.iter().map(|f| &f.name).collect();
    let removed_flows: std::collections::HashSet<&String> =
        current_flows.difference(&new_flows).cloned().collect();

    let current_layouts: std::collections::HashSet<&String> =
        current_project.layouts.iter().map(|l| &l.name).collect();
    let new_layouts: std::collections::HashSet<&String> =
        project.layouts.iter().map(|l| &l.name).collect();
    let removed_layouts: std::collections::HashSet<&String> =
        current_layouts.difference(&new_layouts).cloned().collect();

    if !removed_flows.is_empty() || !removed_layouts.is_empty() {
        let pagedb = storage::load_page_db(&state.project_pagesdb_path(&machine_name));
        let mut blocking: std::collections::HashMap<String, Vec<String>> =
            std::collections::HashMap::new();

        for page in &pagedb.pages {
            if let Some(hocr_path) =
                storage::hocr_active_path(&state.projects_dir, &machine_name, &page.scan)
            {
                if let Ok(html) = std::fs::read_to_string(&hocr_path) {
                    if let Some(hocr_page) = crate::hocr_parser::parse(&html, ParserConfig::default()) {
                        let page_label = if page.name.is_empty() {
                            page.scan.clone()
                        } else {
                            page.name.clone()
                        };
                        for carea in &hocr_page.careas {
                            if let Some(ref flow) = carea.flow {
                                if removed_flows.contains(flow) {
                                    blocking
                                        .entry(flow.clone())
                                        .or_default()
                                        .push(page_label.clone());
                                }
                            }
                            if let Some(ref layout) = carea.layout {
                                if removed_layouts.contains(layout) {
                                    blocking
                                        .entry(layout.clone())
                                        .or_default()
                                        .push(page_label.clone());
                                }
                            }
                        }
                    }
                }
            }
        }

        if !blocking.is_empty() {
            for pages in blocking.values_mut() {
                pages.sort();
                pages.dedup();
            }
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({
                    "error": "Cannot remove items currently in use",
                    "blocking": blocking
                })),
            )
                .into_response();
        }
    }

    match storage::write_project(&state.projects_dir, &machine_name, &project) {
        Ok(_) => (StatusCode::OK, Json(project)).into_response(),
        Err(status) => status.into_response(),
    }
}

pub async fn post_append_images(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Query(query): Query<IngestQuery>,
    mut multipart: Multipart,
) -> impl IntoResponse {
    let pages_dir = state.projects_dir.join(&machine_name).join("pages");
    if !pages_dir.exists() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let scans_dir = pages_dir.join("scans");
    let thumbs_dir = pages_dir.join("thumbs");
    if std::fs::create_dir_all(&scans_dir).is_err() || std::fs::create_dir_all(&thumbs_dir).is_err()
    {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }

    let pagedb_path = pages_dir.join("pagedata.json");
    let mut pagedb = storage::load_page_db(&pagedb_path);

    // Collect and validate all files before writing anything, so we can sort
    // by filename and assign contiguous order keys within the batch.
    let mut incoming: Vec<(String, axum::body::Bytes)> = Vec::new();
    while let Ok(Some(field)) = multipart.next_field().await {
        let filename = match field.file_name() {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => continue,
        };
        let ext = std::path::Path::new(&filename)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase());
        if !matches!(
            ext.as_deref(),
            Some("jpg") | Some("jpeg") | Some("png") | Some("tif") | Some("tiff") | Some("webp")
        ) {
            continue;
        }
        let Ok(data) = field.bytes().await else {
            continue;
        };
        incoming.push((filename, data));
    }
    incoming.sort_by(|(a, _), (b, _)| a.cmp(b));

    let batch = pagedb.next_batch;
    pagedb.next_batch += 1;
    let base_import_order = pagedb
        .pages
        .iter()
        .map(|p| p.import_order)
        .max()
        .map_or(0, |max| max + IMPORT_ORDER_GAP);

    let mut new_pages: Vec<Page> = Vec::new();
    for (i, (filename, data)) in incoming.into_iter().enumerate() {
        let final_name = images::resolve_scan_filename(&scans_dir, &filename);
        if std::fs::write(scans_dir.join(&final_name), &data).is_err() {
            continue;
        }
        let stem = std::path::Path::new(&final_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&final_name);
        let thumb_name = format!("{stem}.jpg");
        let (sw, sh, tw, th) =
            images::generate_thumb(&data, &thumbs_dir.join(&thumb_name)).unwrap_or((0, 0, 0, 0));
        let import_order = base_import_order + (i as u32) * IMPORT_ORDER_GAP;
        new_pages.push(Page {
            index: 0,
            name: String::new(),
            scan: final_name,
            scan_width: sw,
            scan_height: sh,
            thumb: thumb_name,
            thumb_width: tw,
            thumb_height: th,
            batch,
            import_order,
            ..Page::default()
        });
    }

    match (query.after, query.before) {
        (Some(_), Some(_)) => {
            return StatusCode::BAD_REQUEST.into_response();
        }
        (None, None) => {
            pagedb.pages.extend(new_pages);
        }
        (Some(after), None) => {
            let insert_pos = (after + 1).min(pagedb.pages.len());
            for (i, page) in new_pages.into_iter().enumerate() {
                pagedb.pages.insert(insert_pos + i, page);
            }
        }
        (None, Some(before)) => {
            let insert_pos = before.min(pagedb.pages.len());
            for (i, page) in new_pages.into_iter().enumerate() {
                pagedb.pages.insert(insert_pos + i, page);
            }
        }
    }

    storage::reindex(&mut pagedb);
    if storage::save_page_db(&pagedb_path, &pagedb).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    get_project_pagesdb(State(state), Path(machine_name))
        .await
        .into_response()
}

pub async fn post_remove_images(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(payload): Json<RemoveRequest>,
) -> impl IntoResponse {
    let db_path = state
        .projects_dir
        .join(&machine_name)
        .join("pages")
        .join("pagedata.json");
    let mut db = storage::load_page_db(&db_path);
    let previous = db.clone();
    let to_remove: std::collections::HashSet<usize> = payload.indices.into_iter().collect();
    db.pages.retain(|p| !to_remove.contains(&p.index));
    storage::reindex(&mut db);
    let _ = storage::save_page_db(&db_path, &db);
    structure_sync::sync_page_db_change(&state.projects_dir, &machine_name, &previous, &db);
    section_map::sync_book(&state.projects_dir, &machine_name);
    get_project_pagesdb(State(state), Path(machine_name))
        .await
        .into_response()
}

pub async fn get_hocr_json(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Query(config): Query<ParserConfig>,
) -> impl IntoResponse {
    let Some(hocr_path) = storage::hocr_active_path(&state.projects_dir, &machine_name, &stem)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };

    let html = match tokio::fs::read_to_string(&hocr_path).await {
        Ok(s) => s,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };

    let projects_dir = state.projects_dir().clone();
    let machine_name_clone = machine_name.clone();
    let stem_clone = stem.clone();

    let page = tokio::task::spawn_blocking(move || {
        let mut p = crate::hocr_parser::parse(&html, config.clone())?;
        if config.block_metrics {
            if let Some(provider) =
                crate::hocr_parser::FileSystemPageProvider::new(projects_dir, &machine_name_clone)
            {
                p.calculate_all_metrics(&provider, &stem_clone);
                // Cross-boundary conflicts are derived here rather than stored,
                // so a conflict shows up on both blocks of an edge as soon as
                // both sides have been analysed -- no re-bridge required, and
                // no marker left behind once the conflict is resolved.
                p.annotate_cross_boundaries(&provider, &stem_clone);
            }
        }
        Some(p)
    })
    .await
    .unwrap_or(None);

    match page {
        Some(mut p) => {
            p.page_id = stem;
            Json(p).into_response()
        }
        None => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error": "failed to parse hOCR"})),
        )
            .into_response(),
    }
}

pub async fn get_hocr_status(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
) -> impl IntoResponse {
    let pagedb = storage::load_page_db(&state.project_pagesdb_path(&machine_name));
    let scanned = storage::list_scanned(&state.projects_dir, &machine_name, &pagedb.pages);
    Json(serde_json::json!({ "scanned": scanned }))
}

async fn run_scan_job(
    state: AppState,
    machine_name: String,
    pages: Vec<Page>,
    language: String,
    processing_settings: Option<crate::routes::projects::models::ProcessingSettings>,
    target: crate::ocr::OcrTarget,
) {
    let projects_dir = state.projects_dir();
    let total_pages = pages.len();

    let mut job_status = ScanJobStatus {
        total_pages,
        processed_pages: 0,
        status: JobState::Running,
        results: Vec::new(),
        error: None,
    };

    // Initial save
    let _ = storage::save_job_status(&projects_dir, &machine_name, &job_status);

    let scans_dir = projects_dir
        .join(&machine_name)
        .join("pages")
        .join("scans");

    for page in pages {
        // Read and process image
        let raw = match tokio::fs::read(scans_dir.join(&page.scan)).await {
            Ok(b) => b,
            Err(e) => {
                job_status.status = JobState::Failed;
                job_status.error = Some(format!("failed to read {}: {}", page.scan, e));
                let _ = storage::save_job_status(&projects_dir, &machine_name, &job_status);
                break;
            }
        };

        let crop = page.crop_edges;
        let hints = page.hints.clone();
        let scan_name = page.scan.clone();
        let settings = processing_settings.clone();

        // The masked page is what OCR recogniser sees, Block hints whited out
        // with everything else. Their own recognition needs the scan as it came
        // off disk, so keep a copy before the mask takes ownership -- and only
        // when there is a block to recognise.
        let raw_for_blocks = (!hint_blocks::block_areas(&page.hints).is_empty())
            .then(|| raw.clone());

        let bytes_result = tokio::task::spawn_blocking(move || {
            crate::image_utils::apply_crop_mask(&raw, crop, settings.as_ref(), &hints)
        })
        .await;

        let bytes = match bytes_result {
            Ok(Ok(b)) => b,
            Ok(Err(e)) => {
                job_status.results.push(ScanPageResult {
                    scan: scan_name,
                    success: false,
                    error: Some(format!("failed to mask: {}", e)),
                });
                job_status.processed_pages += 1;
                let _ = storage::save_job_status(&projects_dir, &machine_name, &job_status);
                continue;
            }
            Err(_) => {
                job_status.results.push(ScanPageResult {
                    scan: scan_name,
                    success: false,
                    error: Some("image task panicked".to_string()),
                });
                job_status.processed_pages += 1;
                let _ = storage::save_job_status(&projects_dir, &machine_name, &job_status);
                continue;
            }
        };

        // Call OCR for THIS page
        let ocr_result = crate::ocr::run(
            &target,
            vec![(page.scan.clone(), bytes)],
            &language,
        )
        .await;

        match ocr_result {
            Ok(mut results) if !results.is_empty() => {
                let ocr = results.remove(0);
                if let Some(original_hocr) = ocr.hocr {
                    // Every Block hint now goes through recognition on its own.
                    // This is the last async step, so the rebuild below is one
                    // uninterrupted piece of blocking work.
                    let (blocks, mut hint_notes) = match raw_for_blocks {
                        Some(raw) => {
                            hint_blocks::recognise(
                                &target,
                                raw,
                                &page,
                                processing_settings.as_ref(),
                                &language,
                            )
                            .await
                        }
                        None => (Vec::new(), Vec::new()),
                    };

                    // The blocks' careas go in first and the user's dropcaps and
                    // images after them, so a dropcap or an image inside a block
                    // finds the line it belongs to.
                    let hints = page.hints.clone();
                    let hocr_to_save = if hint_blocks::needs_further_processing(&hints) {
                        let hocr_str = original_hocr.clone();
                        let lang = language.clone();
                        let processed = tokio::task::spawn_blocking(move || {
                            let mut hocr_page =
                                crate::hocr_parser::parse(&hocr_str, ParserConfig::default())?;
                            let notes = hint_blocks::merge(&mut hocr_page, &blocks, &lang);
                            hint_blocks::inject(&mut hocr_page, &hints, false);
                            Some((hocr_page.to_hocr_html(), notes))
                        })
                        .await;
                        match processed {
                            Ok(Some((html, notes))) => {
                                hint_notes.extend(notes);
                                html
                            }
                            _ => original_hocr,
                        }
                    } else {
                        original_hocr
                    };

                    match storage::save_hocr_original(
                        &projects_dir,
                        &machine_name,
                        &page.scan,
                        &hocr_to_save,
                    ) {
                        Ok(()) => {
                            let edited_path = storage::hocr_edited_path(
                                &projects_dir,
                                &machine_name,
                                &page.scan,
                            );
                            let _ = tokio::fs::remove_file(edited_path).await;
                            // The page now holds brand-new Tesseract output, so
                            // every previous block id and kind is gone.
                            structure_sync::sync_stems(
                                &projects_dir,
                                &machine_name,
                                std::slice::from_ref(&page.scan),
                            );
                            section_map::sync_stems(
                                &projects_dir,
                                &machine_name,
                                std::slice::from_ref(&page.scan),
                            );
                            // A block that failed is worth saying out loud, but
                            // the page itself came through: `RecogniseMode`
                            // shows the note beside a successful row.
                            job_status.results.push(ScanPageResult {
                                scan: page.scan.clone(),
                                success: true,
                                error: (!hint_notes.is_empty())
                                    .then(|| hint_notes.join("; ")),
                            });
                        }
                        Err(e) => {
                            job_status.results.push(ScanPageResult {
                                scan: page.scan.clone(),
                                success: false,
                                error: Some(e.to_string()),
                            });
                        }
                    }
                } else {
                    job_status.results.push(ScanPageResult {
                        scan: page.scan.clone(),
                        success: false,
                        error: ocr.error,
                    });
                }
            }
            Ok(_) => {
                job_status.results.push(ScanPageResult {
                    scan: page.scan.clone(),
                    success: false,
                    error: Some("No results from OCR service".to_string()),
                });
            }
            Err(e) => {
                job_status.results.push(ScanPageResult {
                    scan: page.scan.clone(),
                    success: false,
                    error: Some(e),
                });
            }
        }

        job_status.processed_pages += 1;
        let _ = storage::save_job_status(&projects_dir, &machine_name, &job_status);
    }

    if job_status.status == JobState::Running {
        job_status.status = JobState::Completed;
        let _ = storage::save_job_status(&projects_dir, &machine_name, &job_status);
    }

    // Clean up active job handle
    let mut active_jobs = state.active_jobs.write().unwrap();
    active_jobs.remove(&machine_name);
}

pub async fn scan_pages_post(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(payload): Json<ScanRequest>,
) -> impl IntoResponse {
    // Check if a job is already running. Taking the text from a PDF writes the
    // same `original.html` this job does, so the two must exclude each other.
    if let Some(reason) =
        crate::routes::projects::handlers_api_pdf_text::conflicting_job(&state, &machine_name)
    {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": reason })),
        )
            .into_response();
    }

    // Load pagedb and resolve the requested pages by index
    let pagedb_path = state.project_pagesdb_path(&machine_name);
    let pagedb = storage::load_page_db(&pagedb_path);

    let pages: Vec<Page> = payload
        .indices
        .iter()
        .filter_map(|&idx| pagedb.pages.iter().find(|p| p.index == idx).cloned())
        .collect();

    if pages.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": "no valid pages"})),
        )
            .into_response();
    }

    // Conflict check: pages that have been edited block a forced re-scan
    if !payload.force {
        let conflicts: Vec<String> = pages
            .iter()
            .filter(|p| storage::has_edits(&state.projects_dir, &machine_name, &p.scan))
            .map(|p| {
                if p.name.is_empty() {
                    p.scan.clone()
                } else {
                    p.name.clone()
                }
            })
            .collect();

        if !conflicts.is_empty() {
            return (
                StatusCode::CONFLICT,
                Json(ScanConflict { pages: conflicts }),
            )
                .into_response();
        }
    }

    // Whichever backend Settings says, resolved once for the whole job.
    let target = match crate::ocr::resolve(&state) {
        Ok(target) => target,
        Err(e) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({"error": e})),
            )
                .into_response();
        }
    };

    // Load project metadata to get processing settings
    let project = match storage::read_project(&state.projects_dir, &machine_name) {
        Ok(p) => p,
        Err(status) => return status.into_response(),
    };
    let processing_settings = project.processing.clone();

    let job_status = ScanJobStatus {
        total_pages: pages.len(),
        processed_pages: 0,
        status: JobState::Running,
        results: Vec::new(),
        error: None,
    };

    // Spawn job
    let handle = tokio::spawn(run_scan_job(
        state.clone(),
        machine_name.clone(),
        pages,
        payload.language,
        processing_settings,
        target,
    ));

    // Store handle
    {
        let mut active_jobs = state.active_jobs.write().unwrap();
        active_jobs.insert(machine_name, handle.abort_handle());
    }

    Json(job_status).into_response()
}

pub async fn scan_pages_get(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
) -> impl IntoResponse {
    let projects_dir = state.projects_dir();
    match storage::load_job_status(&projects_dir, &machine_name) {
        Some(mut status) => {
            if status.status == JobState::Running {
                let active_jobs = state.active_jobs.read().unwrap();
                if !active_jobs.contains_key(&machine_name) {
                    // Job is marked running in file but no handle in memory -> server restart
                    status.status = JobState::Failed;
                    status.error = Some("Job interrupted by server restart".to_string());
                    let _ = storage::save_job_status(&projects_dir, &machine_name, &status);
                }
            }
            Json(status).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn scan_pages_delete(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
) -> impl IntoResponse {
    let projects_dir = state.projects_dir();

    // Abort the task if it's running
    {
        let mut active_jobs = state.active_jobs.write().unwrap();
        if let Some(handle) = active_jobs.remove(&machine_name) {
            handle.abort();
        }
    }

    // Update status file to "Cancelled"
    if let Some(mut status) = storage::load_job_status(&projects_dir, &machine_name) {
        if status.status == JobState::Running {
            status.status = JobState::Cancelled;
            let _ = storage::save_job_status(&projects_dir, &machine_name, &status);
        }
        Json(status).into_response()
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

pub async fn get_project_pagesdb(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
) -> impl IntoResponse {
    let pagedb_path = state.project_pagesdb_path(&machine_name);
    let pagedb = storage::load_page_db(&pagedb_path);
    Json(pagedb).into_response()
}

pub async fn put_project_pagesdb(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(pagedb): Json<PageDb>,
) -> impl IntoResponse {
    let pagedb_path = state.project_pagesdb_path(&machine_name);
    if !pagedb_path.exists() {
        return StatusCode::NOT_FOUND.into_response();
    }
    // Read the previous state before overwriting it: the structure database is
    // keyed by page name, so renames have to be translated, and the only way to
    // tell which page became which is to pair them up on Page.scan.
    let previous = storage::load_page_db(&pagedb_path);
    match storage::save_page_db(&pagedb_path, &pagedb) {
        Ok(_) => {
            structure_sync::sync_page_db_change(
                &state.projects_dir,
                &machine_name,
                &previous,
                &pagedb,
            );
            section_map::sync_book(&state.projects_dir, &machine_name);
            StatusCode::OK.into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub async fn save_all_pages(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
) -> impl IntoResponse {
    let pagedb_path = state.project_pagesdb_path(&machine_name);
    let pagedb = storage::load_page_db(&pagedb_path);

    let mut success_count = 0;
    let mut failure_count = 0;
    let mut synced_stems: Vec<String> = Vec::new();

    for page in &pagedb.pages {
        if let Some(active_path) = storage::hocr_active_path(&state.projects_dir, &machine_name, &page.scan) {
            match fs::read_to_string(&active_path).await {
                Ok(html) => {
                    if let Some(hocr_page) = crate::hocr_parser::parse(&html, ParserConfig::default()) {
                        let normalized_html = hocr_page.to_hocr_html();
                        match storage::save_hocr_edited(&state.projects_dir, &machine_name, &page.scan, &normalized_html) {
                            Ok(_) => {
                                success_count += 1;
                                synced_stems.push(page.scan.clone());
                            }
                            Err(_) => failure_count += 1,
                        }
                    } else {
                        failure_count += 1;
                    }
                }
                Err(_) => failure_count += 1,
            }
        }
    }

    // The round-trip can drop blocks the parser cannot represent, so the
    // structure database has to be brought back in line with what is now on
    // disk.
    structure_sync::sync_stems(&state.projects_dir, &machine_name, &synced_stems);
    section_map::sync_stems(&state.projects_dir, &machine_name, &synced_stems);

    Json(serde_json::json!({
        "success": true,
        "success_count": success_count,
        "failure_count": failure_count,
    }))
}

pub async fn get_project_structure(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
) -> impl IntoResponse {
    let path = state.project_structuredb_path(&machine_name);
    // Deliberately fallible: silently treating unparseable JSON as an empty
    // database would show the user an empty outline for a file that is merely
    // unreadable -- and invite them to overwrite it.
    match storage::try_load_structure_db(&path) {
        Ok(db) => Json(db).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

/// The structure tree flattened into rows, with both derived addresses and
/// everything validation found.
///
/// The Codex's table is a row per section, and a row needs `path_coded` -- so
/// the composition happens here rather than being reimplemented in the client.
/// `path_coded` is read-only anyway: it changes when a section is reparented or
/// renumbered, never by being typed into, so a fresh view after each save is
/// exactly as live as the field can be.
pub async fn get_project_structure_view(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
) -> impl IntoResponse {
    let project = match storage::read_project(&state.projects_dir, &machine_name) {
        Ok(project) => project,
        Err(status) => return status.into_response(),
    };
    let path = state.project_structuredb_path(&machine_name);
    match storage::try_load_structure_db(&path) {
        Ok(db) => Json(structure_view(&db, &project)).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

pub async fn put_project_structure(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(db): Json<StructureDb>,
) -> impl IntoResponse {
    let project = match storage::read_project(&state.projects_dir, &machine_name) {
        Ok(project) => project,
        Err(status) => return status.into_response(),
    };

    // The editor is the only place a tree gets reshaped by hand, so it is where
    // the invariants are kept. A tree whose addresses would resolve to the
    // wrong section is refused outright rather than written and left for a
    // later reader to discover; an incomplete one -- a code a sweep could not
    // settle -- is saved with the problem reported alongside it. See
    // `structure_validate::ProblemKind::blocks_save`.
    match structure_commit::commit(
        &state.projects_dir,
        &machine_name,
        &project,
        &db,
        true,
        true,
    ) {
        Commit::Refused { problems } => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "error": "The structure tree breaks an invariant and was not saved.",
                "problems": problems,
            })),
        )
            .into_response(),
        Commit::Failed { error } => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
        Commit::Saved { .. } => Json(structure_view(&db, &project)).into_response(),
    }
}

/// Write the picked sections' properties, and switch how their children are
/// organised.
///
/// Through `structure_edit`, which is also what the agent's
/// `change_section_properties` calls: the Codex's editor and the MCP tool have to
/// mean the same thing by a rename, or a book worked on from both sides ends up
/// with two conventions in it. `reassign` is the same opt-in here as there --
/// the editor sends it for each field the operator deliberately typed into,
/// which over a pick of thirty sections is the only way a value they can all
/// see gets replaced at all.
///
/// The whole pick in one request, as the flows operation takes one: the tree is
/// validated before it is written, so a pick where one shared `path_id` would
/// collide between siblings is refused entire rather than applied to the rows
/// that happened to come first.
pub async fn post_structure_section_properties(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(req): Json<SectionPropertiesRequest>,
) -> impl IntoResponse {
    structure_operation(&state, &machine_name, |db, project| {
        structure_edit::change_properties(
            db,
            project,
            &req.sections,
            &structure_edit::SectionProperties {
                path_id: req.path_id.clone(),
                number_code: req.number_code.clone(),
                title: req.title.clone(),
                pure_title: req.pure_title.clone(),
                title_prefix: req.title_prefix.clone(),
            },
            req.subsection_type,
            req.reassign,
        )
    })
    .await
}

/// Turn chosen headlines into sections, under a parent or at the root.
///
/// The headings' own words come along as starting titles, read from the pages'
/// hOCR here rather than in `structure_edit`, which stays pure. A page that
/// cannot be read contributes no title and still contributes its section: an
/// untitled section the operator names is worth more than a refusal.
pub async fn post_structure_sections(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(req): Json<AddSectionsRequest>,
) -> impl IntoResponse {
    let wanted: Vec<(String, String)> = req
        .headlines
        .iter()
        .map(|h| (h.page.clone(), h.block_id.clone()))
        .collect();
    let titles = structure_sync::heading_texts(&state.projects_dir, &machine_name, &wanted);

    structure_operation(&state, &machine_name, move |db, project| {
        let sources: Vec<structure_edit::NewSection> = req
            .headlines
            .iter()
            .map(|h| {
                // The level is the headline row's, which is a copy of what the
                // hOCR block says. A row written before `Headline::kind`
                // existed has none; `section` is the safe floor, and the
                // operator can raise it in the editor -- refusing the whole
                // call over it would strand exactly the books that most need
                // their structure built.
                let kind = db
                    .headlines
                    .iter()
                    .find(|row| row.page == h.page && row.block_id == h.block_id)
                    .and_then(|row| row.kind)
                    .unwrap_or(crate::routes::projects::models::SectionKind::Section);
                structure_edit::NewSection {
                    page: h.page.clone(),
                    block_id: h.block_id.clone(),
                    kind,
                    title: titles
                        .get(&format!("{}/{}", h.page, h.block_id))
                        .cloned()
                        .unwrap_or_default(),
                }
            })
            .collect();
        structure_edit::add_sections(db, project, req.parent.as_deref(), &sources)
    })
    .await
}

/// File chosen headlines under the sections they belong to.
///
/// The bulk counterpart of `post_structure_sections`: no parent comes in, since
/// working out where each heading hangs is the job. The reading order and the
/// headings' tracks are gathered here and handed to
/// [`structure_edit::organise_sections`], which stays pure -- the page database
/// knows the page order and the pages' hOCR knows which flow a block sits in,
/// and neither belongs in a function a unit test drives.
///
/// `preview` answers with the placement list and writes nothing, against a copy
/// of the tree: bulk nesting has no undo, so the operator can read what it
/// would do first.
pub async fn post_structure_organise(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(req): Json<OrganiseSectionsRequest>,
) -> impl IntoResponse {
    let wanted: Vec<(String, String)> = req
        .headlines
        .iter()
        .map(|h| (h.page.clone(), h.block_id.clone()))
        .collect();
    let facts = structure_sync::heading_facts(&state.projects_dir, &machine_name, &wanted);
    let context = structure_edit::PlacementContext {
        page_order: structure_sync::page_order(&state.projects_dir, &machine_name),
        block_flows: wanted
            .iter()
            .filter_map(|(page, block_id)| {
                facts
                    .get(&format!("{page}/{block_id}"))
                    .and_then(|fact| fact.flow.clone())
                    .map(|flow| ((page.clone(), block_id.clone()), flow))
            })
            .collect(),
    };

    structure_edit_request(&state, &machine_name, !req.preview, move |db, project| {
        let sources: Vec<structure_edit::NewSection> = req
            .headlines
            .iter()
            .map(|h| {
                // The level is the headline row's, exactly as in
                // `post_structure_sections`, and for the same reason: a row
                // written before `Headline::kind` existed has none, and
                // `section` is the safe floor.
                let kind = db
                    .headlines
                    .iter()
                    .find(|row| row.page == h.page && row.block_id == h.block_id)
                    .and_then(|row| row.kind)
                    .unwrap_or(crate::routes::projects::models::SectionKind::Section);
                structure_edit::NewSection {
                    page: h.page.clone(),
                    block_id: h.block_id.clone(),
                    kind,
                    title: facts
                        .get(&format!("{}/{}", h.page, h.block_id))
                        .map(|fact| fact.text.clone())
                        .unwrap_or_default(),
                }
            })
            .collect();
        structure_edit::organise_sections(db, project, &sources, &context)
    })
    .await
}

/// Delete sections.
pub async fn delete_structure_sections(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(req): Json<DeleteSectionsRequest>,
) -> impl IntoResponse {
    structure_operation(&state, &machine_name, move |db, _project| {
        structure_edit::delete_sections(db, &req.sections, req.with_subsections)
    })
    .await
}

/// Add parallel tracks to sections, or take them off again.
pub async fn post_structure_flows(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(req): Json<FlowsRequest>,
) -> impl IntoResponse {
    structure_operation(&state, &machine_name, |db, project| {
        if req.remove {
            structure_edit::remove_flows(db, &req.sections, &req.flow_names, req.discard_contents)
        } else {
            structure_edit::add_flows(db, project, &req.sections, &req.flow_names)
        }
    })
    .await
}

/// Sweep one level's `number_code`s from that level's code style.
pub async fn post_structure_numbering(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(req): Json<NumberingRequest>,
) -> impl IntoResponse {
    structure_operation(&state, &machine_name, |db, project| {
        structure_edit::number_level(db, project, req.level, req.under.as_deref(), req.reassign)
    })
    .await
}

/// Load, apply, validate, write, and answer with the fresh view.
///
/// The one path every structure edit takes, so there is nowhere a new operation
/// could forget to validate before writing. An operation that changed nothing
/// writes nothing: rewriting the file to the bytes it already holds would put a
/// lie in its mtime.
async fn structure_operation<F>(
    state: &AppState,
    machine_name: &str,
    operation: F,
) -> axum::response::Response
where
    F: FnOnce(
        &mut StructureDb,
        &Project,
    ) -> Result<structure_edit::EditReport, String>,
{
    structure_edit_request(state, machine_name, true, operation).await
}

/// The same path, with the write made optional.
///
/// A preview runs the operation against a copy and answers with the report
/// beside the tree as it still stands -- not the tree the operation made, which
/// would show the Codex a structure that is not in the file and quietly revert
/// at the next reload. Validation runs either way, so a preview reports an edit
/// that could not be saved rather than promising one.
async fn structure_edit_request<F>(
    state: &AppState,
    machine_name: &str,
    write: bool,
    operation: F,
) -> axum::response::Response
where
    F: FnOnce(
        &mut StructureDb,
        &Project,
    ) -> Result<structure_edit::EditReport, String>,
{
    let project = match storage::read_project(&state.projects_dir, machine_name) {
        Ok(project) => project,
        Err(status) => return status.into_response(),
    };
    let path = state.project_structuredb_path(machine_name);
    let stored = match storage::try_load_structure_db(&path) {
        Ok(db) => db,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };
    let mut db = stored.clone();

    let report = match operation(&mut db, &project) {
        Ok(report) => report,
        Err(e) => return (StatusCode::BAD_REQUEST, e).into_response(),
    };

    let map = match structure_commit::commit(
        &state.projects_dir,
        machine_name,
        &project,
        &db,
        write,
        !report.changed.is_empty(),
    ) {
        Commit::Refused { problems } => {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({
                    "error": "That edit would leave the structure tree breaking an invariant, \
                              so nothing was written.",
                    "problems": problems,
                })),
            )
                .into_response();
        }
        Commit::Failed { error } => {
            return (StatusCode::INTERNAL_SERVER_ERROR, error).into_response();
        }
        Commit::Saved { map, .. } => map,
    };

    let mut view = structure_view(if write { &db } else { &stored }, &project);
    if let Some(object) = view.as_object_mut() {
        object.insert("changed".to_string(), serde_json::json!(report.changed));
        object.insert("skipped".to_string(), serde_json::json!(report.skipped));
        // What keeping the mappings in step with this edit cost, where there
        // were any to keep. Null in a book nothing has been compiled from.
        object.insert("map".to_string(), serde_json::json!(map));
    }
    Json(view).into_response()
}

/// Compose the rows and the problems the Codex reads, for a tree in hand.
fn structure_view(db: &StructureDb, project: &Project) -> serde_json::Value {
    let rows: Vec<serde_json::Value> = structure_paths::walk(db, project)
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "path_full": row.path_full,
                "path_coded": row.path_coded,
                "depth": row.depth,
                "is_flow": row.is_flow,
                "is_default_flow": row.is_default_flow,
                "parent_path_full": row.parent_path_full,
                "section": row.section,
            })
        })
        .collect();

    serde_json::json!({
        "rows": rows,
        // The tree itself as well as the rows: the Codex's left sidebar shows
        // the headlines, which are not sections and so appear in no row.
        "structure": db,
        "problems": structure_validate::validate(db, project),
        // What the editor offers rather than lets the operator type: the flow
        // names this book uses, and which of them is the default flow.
        "flow_names": project.flows.iter().map(|f| &f.name).collect::<Vec<_>>(),
        "default_flow_name": project.default_flow_name(),
    })
}

/// Reconcile the structure database against the headings already on the pages.
///
/// The repair for a project whose headings were marked before the structure
/// database kept up with them: `structure_sync` otherwise only ever runs as a
/// side effect of an hOCR write, so those headings sit on the pages with no row
/// to their name. Reads hOCR and writes only `sectiondata.json` -- unlike
/// `save_all_pages`, which reaches the same end by rewriting every page.
pub async fn sync_structure_headlines(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(payload): Json<SyncHeadlinesRequest>,
) -> impl IntoResponse {
    if payload.stems.is_empty() {
        // The button disables itself on an empty selection; a direct call that
        // names no pages is a mistake, not a no-op worth reporting success for.
        return (StatusCode::BAD_REQUEST, "No pages given").into_response();
    }

    match structure_sync::sync_stems_reported(&state.projects_dir, &machine_name, &payload.stems) {
        Ok(report) => {
            // The reconcile links, unlinks and orphans sections, which is the
            // tree side of what a mapping is derived from. The pages were only
            // read, so the sweep is told nothing was written.
            section_map::sync_book(&state.projects_dir, &machine_name);
            Json(report).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

pub async fn auto_layout(
    State(_state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Json(payload): Json<AutoAssistRequest>,
) -> impl IntoResponse {
    if !payload.stems.is_empty() && payload.carea_ids.as_ref().map_or(false, |v| !v.is_empty()) {
        return (StatusCode::BAD_REQUEST, "Cannot specify both stems and carea_ids").into_response();
    }

    println!("Auto layout for project {}, page {}, selection: {:?}", machine_name, stem, payload.stems);
    StatusCode::OK.into_response()
}

pub async fn auto_flow(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Json(payload): Json<AutoAssistRequest>,
) -> impl IntoResponse {
    if !payload.stems.is_empty() && payload.carea_ids.as_ref().map_or(false, |v| !v.is_empty()) {
        return (StatusCode::BAD_REQUEST, "Cannot specify both stems and carea_ids").into_response();
    }

    let project = match storage::read_project(&state.projects_dir, &machine_name) {
        Ok(p) => p,
        Err(status) => return status.into_response(),
    };

    let flows = project.flows.clone();
    let layouts = project.layouts.clone();

    let (target_stems, carea_ids) = if let Some(ref ids) = payload.carea_ids {
        if !ids.is_empty() {
            (vec![stem], Some(ids.clone()))
        } else {
            (payload.stems.clone(), None)
        }
    } else {
        (payload.stems.clone(), None)
    };

    let mut synced_stems: Vec<String> = Vec::new();
    for target_stem in target_stems {
        let hocr_path = match storage::hocr_active_path(&state.projects_dir, &machine_name, &target_stem) {
            Some(path) => path,
            None => {
                println!("auto_flow: active HOCR path not found for stem {}", target_stem);
                continue;
            }
        };

        let html = match fs::read_to_string(&hocr_path).await {
            Ok(s) => s,
            Err(e) => {
                println!("auto_flow: failed to read HOCR for stem {}: {}", target_stem, e);
                continue;
            }
        };

        let flows = flows.clone();
        let layouts = layouts.clone();
        let carea_ids = carea_ids.clone();
        let result = tokio::task::spawn_blocking(move || {
            let mut page = crate::hocr_parser::parse(&html, ParserConfig::default())?;
            page.auto_flow(flows, layouts, true, carea_ids);
            Some(page.to_hocr_html())
        })
        .await;

        match result {
            Ok(Some(new_html)) => {
                if let Err(e) = storage::save_hocr_edited(&state.projects_dir, &machine_name, &target_stem, &new_html) {
                    println!("auto_flow: failed to save edited HOCR for stem {}: {}", target_stem, e);
                }
            }
            Ok(None) => {
                println!("auto_flow: failed to parse HOCR for stem {}", target_stem);
            }
            Err(e) => {
                println!("auto_flow: task panicked for stem {}: {}", target_stem, e);
            }
        }
        synced_stems.push(target_stem);
    }

    // Carea flow/layout only, so normally a no-op -- but it rewrites hOCR for
    // many pages at once, and reconciling keeps every write path uniform.
    structure_sync::sync_stems(&state.projects_dir, &machine_name, &synced_stems);
    section_map::sync_stems(&state.projects_dir, &machine_name, &synced_stems);

    StatusCode::OK.into_response()
}


pub async fn auto_bridge_page(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Json(payload): Json<AutoBridgeRequest>,
) -> impl IntoResponse {
    let projects_dir = state.projects_dir().clone();
    let result = tokio::task::spawn_blocking(move || {
        let provider =
            crate::hocr_parser::FileSystemPageProvider::new(projects_dir.clone(), &machine_name)?;
        let hocr_path = storage::hocr_active_path(&projects_dir, &machine_name, &stem)?;
        let html = std::fs::read_to_string(&hocr_path).ok()?;
        let mut page = crate::hocr_parser::parse(&html, ParserConfig::default())?;

        page.auto_bridge(&provider, &stem, &payload.thresholds, &payload.flow_set);

        let new_html = page.to_hocr_html();
        storage::save_hocr_edited(&projects_dir, &machine_name, &stem, &new_html).ok()?;
        // Hints and metrics only, so this reconcile is expected to be a no-op;
        // it is here so that no hOCR write path is left unsynced.
        structure_sync::sync_page(&projects_dir, &machine_name, &stem, &page);
        // Breaks, though, are exactly what a mapping is derived from: this is
        // the page's own verdict on which blocks continue which.
        section_map::sync_stems(&projects_dir, &machine_name, std::slice::from_ref(&stem));
        Some(())
    })
    .await;

    match result {
        Ok(Some(())) => StatusCode::OK.into_response(),
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

pub async fn auto_bridge_block(
    State(state): State<AppState>,
    Path((machine_name, stem, block_id)): Path<(String, String, String)>,
    Json(payload): Json<AutoBridgeRequest>,
) -> impl IntoResponse {
    let projects_dir = state.projects_dir().clone();
    let result = tokio::task::spawn_blocking(move || {
        let provider =
            crate::hocr_parser::FileSystemPageProvider::new(projects_dir.clone(), &machine_name)?;
        let hocr_path = storage::hocr_active_path(&projects_dir, &machine_name, &stem)?;
        let html = std::fs::read_to_string(&hocr_path).ok()?;
        let mut page = crate::hocr_parser::parse(&html, ParserConfig::default())?;

        let preceding = preceding_block(&provider, &stem, &block_id);
        let following = succeeding_block(&provider, &stem, &block_id);
        let self_path = page.get_block_path(&block_id);

        if let Some(block) = page
            .careas
            .iter_mut()
            .flat_map(|c| c.blocks.iter_mut())
            .find(|b| b.id == block_id)
        {
            let self_path = self_path?;
            let prec_ctx = preceding.as_ref().map(|(b, p, path)| (b, p.as_str(), *path));
            let foll_ctx = following.as_ref().map(|(b, p, path)| (b, p.as_str(), *path));

            block.update_metrics(prec_ctx, foll_ctx, &stem, self_path);
            block.auto_bridge(prec_ctx, foll_ctx, &stem, self_path, &payload.thresholds);

            let new_html = page.to_hocr_html();
            storage::save_hocr_edited(&projects_dir, &machine_name, &stem, &new_html).ok()?;
            structure_sync::sync_page(&projects_dir, &machine_name, &stem, &page);
            section_map::sync_stems(&projects_dir, &machine_name, std::slice::from_ref(&stem));
            Some(())
        } else {
            None
        }
    })
    .await;

    match result {
        Ok(Some(())) => StatusCode::OK.into_response(),
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

// ── AGENT FOCUS ──────────────────────────────────────────────────────────────

/// Where an agent is currently working, or `null` when nobody is driving.
///
/// Polled by the UI so the view can step along with an agent and show that it is doing
/// so. The state lives only in memory (see `AppState::agent_focus`) and describes a live
/// session, never the book.
pub async fn agent_focus_get(State(state): State<AppState>) -> impl IntoResponse {
    let focus = state.agent_focus.read().ok().and_then(|guard| {
        guard.as_ref().map(|f| AgentFocusResponse {
            machine_name: f.machine_name.clone(),
            page: f.stem.clone(),
            mode: f.mode.clone(),
            seq: f.seq,
            age_seconds: f
                .updated_at
                .elapsed()
                .map(|d| d.as_secs())
                .unwrap_or(0),
        })
    });

    Json(focus)
}

/// Hand control back to the user.
pub async fn agent_focus_delete(State(state): State<AppState>) -> impl IntoResponse {
    match state.agent_focus.write() {
        Ok(mut guard) => {
            *guard = None;
            StatusCode::NO_CONTENT
        }
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}
