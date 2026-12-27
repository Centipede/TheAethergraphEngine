use crate::hocr_parser;
use crate::hocr_parser::horizontal_tb::{self, HorizontalTbOptions};
use crate::hocr_parser::{HocrBlockKind, HocrPage, HocrPath, ParserConfig};
use crate::routes::projects::forms::{AddRequest, CareaClustersResponse, ChangeTextRequest, MorphRequest, MergeItemsRequest, MergeRequest, SplitRequest, RescanRequest};
use crate::routes::projects::handlers_api::get_hocr_json;
use crate::routes::projects::hocr_edit;
use crate::routes::projects::storage;
use crate::routes::projects::section_map;
use crate::routes::projects::structure_sync;
use crate::state::AppState;
use axum::Json;
use axum::extract::{Path, State, Query};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde_json::json;
use std::path::PathBuf;
use serde::Serialize;
// ── HELPERS ──────────────────────────────────────────────────────────

#[derive(Serialize)]
struct HocrUpdateResponse<'a> {
    page: &'a HocrPage,
    new_id: Option<String>,
}

fn save_and_report(
    page: &HocrPage,
    projects_dir: &PathBuf,
    machine_name: &str,
    stem: &str,
    new_id: Option<String>,
) -> impl IntoResponse {
    // Every block/carea/line/word mutation funnels through here, and hocr_edit::persist
    // is the one place that knows an hOCR write must also reconcile the structure
    // database -- including the removals that cascade up from a deleted word. It uses
    // the page we already hold rather than re-reading what we just wrote.
    if let Err(_e) = hocr_edit::persist(page, projects_dir, machine_name, stem) {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    return Json(HocrUpdateResponse { page, new_id }).into_response();
}

// ── CAREA ────────────────────────────────────────────────────────────

pub async fn carea_merge(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
    Json(payload): Json<MergeRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(path1) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(path2) = hocr_parser::find_node(&page, &payload.other_id) else { return StatusCode::NOT_FOUND.into_response() };
    let HocrPath::Carea { carea: carea1 } = path1 else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let HocrPath::Carea { carea: carea2 } = path2 else {
        return StatusCode::NOT_FOUND.into_response();
    };

    page.merge_carea(carea1, carea2);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn careas_merge(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Json(payload): Json<MergeItemsRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let paths = payload.item_ids.iter().map(|id| hocr_parser::find_node(&page, id)).collect::<Vec<_>>();

    if paths.iter().any(|path| !matches!(path, Some(HocrPath::Carea { .. }))) {
        return StatusCode::BAD_REQUEST.into_response();
    }

    let mut careas = paths.iter().map(|path| if let Some(HocrPath::Carea { carea }) = path { *carea } else { unreachable!() }).collect::<Vec<usize>>();

    match page.merge_careas(&mut careas) {
        Ok(()) => {}
        Err(err) => return (StatusCode::BAD_REQUEST, Json(json!({"error": err}))).into_response(),
    }

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn carea_split(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
    Json(payload): Json<SplitRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let before_id = payload.before_id.clone();
    let after_id = payload.after_id.clone();
    let Some(carea_path) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(before) = hocr_parser::find_node(&page, &before_id) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(after) = hocr_parser::find_node(&page, &after_id) else { return StatusCode::NOT_FOUND.into_response() };

    let HocrPath::Carea { carea } = carea_path else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let HocrPath::Block {
        carea: carea1,
        block: block1,
    } = before
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let HocrPath::Block {
        carea: carea2,
        block: block2,
    } = after
    else {
        return StatusCode::NOT_FOUND.into_response();
    };

    if !(carea == carea1 && carea1 == carea2) {
        return (
            StatusCode::BAD_REQUEST,
            "blocks must belong to the same carea",
        )
            .into_response();
    }

    if !block1 == block2 - 1 {
        return (
            StatusCode::BAD_REQUEST,
            "Can only split blocks that are adjacent to each other.",
        )
            .into_response();
    }

    page.split_carea(carea, block1, block2);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn carea_move_up(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(path) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let HocrPath::Carea { carea } = path else {
        return StatusCode::NOT_FOUND.into_response();
    };

    page.move_carea_up(carea);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn carea_move_down(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(path) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let HocrPath::Carea { carea } = path else {
        return StatusCode::NOT_FOUND.into_response();
    };

    page.move_carea_down(carea);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn carea_add(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Json(payload): Json<AddRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };

    let new_id = match page.add_carea(payload.bbox, payload.erase_underneath, payload.erase_overlap) {
        Ok(id) => Some(id),
        Err(_) => None,
    };

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, new_id).into_response()
}

pub async fn carea_remove(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(path) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let HocrPath::Carea { carea } = path else {
        return StatusCode::NOT_FOUND.into_response();
    };

    page.remove_carea(carea);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn carea_rescan(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
    Json(payload): Json<RescanRequest>,
) -> impl IntoResponse {
    // 1. Parse current page hOCR
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };

    // 2. Find the selected carea by ID
    let carea_index = match hocr_parser::find_node(&page, &id) {
        Some(HocrPath::Carea { carea }) => carea,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let carea_bbox = page.careas[carea_index].bbox;
    let dx = carea_bbox.left().max(0);
    let dy = carea_bbox.top().max(0);

    // 3. Identify child image blocks within that carea
    let image_blocks: Vec<hocr_parser::HocrBbox> = page.careas[carea_index].blocks.iter()
        .filter(|b| b.kind == HocrBlockKind::Image)
        .map(|b| b.bbox)
        .collect();

    // 4. Load the page image from disk
    let pages_db_path = state.projects_dir.join(&machine_name).join("pages").join("pagedata.json");
    let pages_db = storage::load_page_db(&pages_db_path);
    let page_meta = match pages_db.pages.iter().find(|p| {
        println!("{:?}", std::path::Path::new(&p.scan).file_stem());
        std::path::Path::new(&p.scan).file_stem().and_then(|s| s.to_str()) == Some(&stem)
    }) {
        Some(p) => p,
        None => return StatusCode::NOT_FOUND.into_response(),
    };

    let scan_path = state.projects_dir.join(&machine_name).join("pages").join("scans").join(&page_meta.scan);
    let img_bytes = match tokio::fs::read(&scan_path).await {
        Ok(b) => b,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };

    // 5. Get page CropEdges
    let crop_edges = page_meta.crop_edges;

    // Load project metadata to get processing settings
    let project = match storage::read_project(&state.projects_dir, &machine_name) {
        Ok(p) => p,
        Err(status) => return status.into_response(),
    };

    // 6. Call image_utils::extract_and_process_carea_image (with 50px padding and settings).
    // A Block hint around this carea has already done its work at scan time and
    // would now only return a blank image, so it is left out of the mask.
    let hints = crate::image_utils::hints_for_region(&page_meta.hints, carea_bbox);
    let processed_bytes = match crate::image_utils::extract_and_process_carea_image(
        &img_bytes,
        carea_bbox,
        crop_edges,
        &image_blocks,
        &hints,
        50,
        project.processing.as_ref(),
    ) {
        Ok(b) => b,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };

    // 7. Recognise the resulting image with whichever backend Settings selects.
    let target = match crate::ocr::resolve(&state) {
        Ok(target) => target,
        Err(e) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error": e})),
            )
                .into_response();
        }
    };

    let ocr_results = match crate::ocr::run(&target, vec![("rescan.png".to_string(), processed_bytes)], &payload.language).await {
        Ok(r) => r,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };

    let hocr_text = match ocr_results.into_iter().next() {
        Some(r) => match r.hocr {
            Some(h) => h,
            None => return (StatusCode::INTERNAL_SERVER_ERROR, r.error.unwrap_or("OCR failed".to_string())).into_response(),
        },
        None => return (StatusCode::INTERNAL_SERVER_ERROR, "OCR failed").into_response(),
    };

    // 8. Parse the returned hOCR as a HocrPage
    let mut new_page = match tokio::task::spawn_blocking(move || crate::hocr_parser::parse(&hocr_text, ParserConfig::default())).await.unwrap_or(None) {
        Some(p) => p,
        None => return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to parse OCR result").into_response(),
    };
    new_page.cascade_lang(Some(&payload.language));

    // 9. Shift the coordinates of the new OCR results by (+dx - 50, +dy - 50)
    let mut new_careas = new_page.careas;
    for nc in &mut new_careas {
        nc.shift(dx - 50, dy - 50);
    }

    // 10. Merge the results back into the original page
    page.replace_or_merge_carea(carea_index, new_careas);

    // 11. Save the updated hOCR and return the page JSON
    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn carea_change_flow(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
    Json(payload): Json<MorphRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };

    let carea_index = match hocr_parser::find_node(&page, &id) {
        Some(HocrPath::Carea { carea }) => carea,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };

    let flow = if payload.turn_into.is_empty() {
        None
    } else {
        Some(payload.turn_into)
    };

    page.change_carea_flow(carea_index, flow);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn carea_change_layout(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
    Json(payload): Json<MorphRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };

    let carea_index = match hocr_parser::find_node(&page, &id) {
        Some(HocrPath::Carea { carea }) => carea,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };

    let layout = if payload.turn_into.is_empty() {
        None
    } else {
        Some(payload.turn_into)
    };

    page.change_carea_layout(carea_index, layout);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn carea_change_flow_bulk(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Json(payload): Json<MorphRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };

    let paths = payload
        .item_ids
        .iter()
        .map(|id| hocr_parser::find_node(&page, id))
        .collect::<Vec<_>>();

    if paths
        .iter()
        .any(|path| !matches!(path, Some(HocrPath::Carea { .. })))
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "All items must be careas"})),
        )
            .into_response();
    }

    let mut careas = paths
        .iter()
        .map(|path| {
            if let Some(HocrPath::Carea { carea }) = path {
                *carea
            } else {
                unreachable!()
            }
        })
        .collect::<Vec<usize>>();

    if payload.merge {
        if let Err(err) = page.merge_careas(&mut careas) {
            return (StatusCode::BAD_REQUEST, Json(json!({"error": err}))).into_response();
        }
    }

    let flow = if payload.turn_into.is_empty() {
        None
    } else {
        Some(payload.turn_into)
    };

    if payload.merge {
        let carea_index = careas[0];
        page.change_carea_flow(carea_index, flow);
    } else {
        for carea_index in careas {
            page.change_carea_flow(carea_index, flow.clone());
        }
    }

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn carea_change_layout_bulk(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Json(payload): Json<MorphRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };

    let paths = payload
        .item_ids
        .iter()
        .map(|id| hocr_parser::find_node(&page, id))
        .collect::<Vec<_>>();

    if paths
        .iter()
        .any(|path| !matches!(path, Some(HocrPath::Carea { .. })))
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "All items must be careas"})),
        )
            .into_response();
    }

    let mut careas = paths
        .iter()
        .map(|path| {
            if let Some(HocrPath::Carea { carea }) = path {
                *carea
            } else {
                unreachable!()
            }
        })
        .collect::<Vec<usize>>();

    if payload.merge {
        if let Err(err) = page.merge_careas(&mut careas) {
            return (StatusCode::BAD_REQUEST, Json(json!({"error": err}))).into_response();
        }
    }

    let layout = if payload.turn_into.is_empty() {
        None
    } else {
        Some(payload.turn_into)
    };

    if payload.merge {
        let carea_index = careas[0];
        page.change_carea_layout(carea_index, layout);
    } else {
        for carea_index in careas {
            page.change_carea_layout(carea_index, layout.clone());
        }
    }

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

/// The page's careas grouped by the horizontal space they share, with the vertical gaps
/// inside each group: which careas look like one column, and whether they could be
/// merged into one.
///
/// Read-only, hence GET -- the rest of this family is POST only because the rest of it
/// mutates. The thresholds are query parameters so a page that clusters oddly can be
/// examined without a rebuild.
pub async fn careas_clusters(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Query(options): Query<HorizontalTbOptions>,
) -> impl IntoResponse {
    let page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };

    // The one page metric both this and the MCP view must agree on, so it is read from
    // the same place rather than worked out again here.
    let body_leading = crate::mcp::features::body_leading(&page);
    let items = horizontal_tb::carea_items(&page);
    let clusters = horizontal_tb::cluster(&items, body_leading, &options);

    Json(CareaClustersResponse {
        body_leading,
        options,
        clusters,
    })
    .into_response()
}

// ── BLOCK ────────────────────────────────────────────────────────────

pub async fn block_merge(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
    Json(payload): Json<MergeRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(path1) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(path2) = hocr_parser::find_node(&page, &payload.other_id) else { return StatusCode::NOT_FOUND.into_response() };
    let HocrPath::Block {
        carea: carea1,
        block: block1,
    } = path1
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let HocrPath::Block {
        carea: carea2,
        block: block2,
    } = path2
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if carea1 != carea2 {
        return StatusCode::BAD_REQUEST.into_response();
    }

    page.merge_block(carea1, block1, block2);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn blocks_merge(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Json(payload): Json<MergeItemsRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let paths = payload.item_ids.iter().map(|id| hocr_parser::find_node(&page, id)).collect::<Vec<_>>();

    if paths.iter().any(|path| !matches!(path, Some(HocrPath::Block { .. }))) {
        return StatusCode::BAD_REQUEST.into_response();
    }

    let mut blocks = paths.iter().map(|path| if let Some(HocrPath::Block { carea,  block }) = path { (*carea, *block) } else { unreachable!() }).collect::<Vec<(usize, usize)>>();

    match page.merge_blocks(&mut blocks) {
        Ok(()) => {}
        Err(err) => return (StatusCode::BAD_REQUEST, Json(json!({"error": err}))).into_response(),
    }

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn block_split(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
    Json(payload): Json<SplitRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let before_id = payload.before_id.clone();
    let after_id = payload.after_id.clone();
    let Some(block_path) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(before) = hocr_parser::find_node(&page, &before_id) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(after) = hocr_parser::find_node(&page, &after_id) else { return StatusCode::NOT_FOUND.into_response() };

    let HocrPath::Block { carea, block } = block_path else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let HocrPath::Line {
        carea: carea1,
        block: block1,
        line: line1,
    } = before
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let HocrPath::Line {
        carea: carea2,
        block: block2,
        line: line2,
    } = after
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !(carea == carea1 && carea1 == carea2 && block == block1 && block1 == block2) {
        return (
            StatusCode::BAD_REQUEST,
            "lines must belong to the same block",
        )
            .into_response();
    }

    if !line1 == line2 - 1 {
        return (
            StatusCode::BAD_REQUEST,
            "Can only split lines that are adjacent to each other.",
        )
            .into_response();
    }

    page.split_block(carea1, block1, line1, line2);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn block_move_up(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(path) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let HocrPath::Block { carea, block } = path else {
        return StatusCode::NOT_FOUND.into_response();
    };

    page.move_block_up(carea, block);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn block_move_down(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(path) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let HocrPath::Block { carea, block } = path else {
        return StatusCode::NOT_FOUND.into_response();
    };

    page.move_block_down(carea, block);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn block_add(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Json(payload): Json<AddRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };

    let result = if let Some(to_carea) = payload.to_carea {
        if let Some(HocrPath::Carea { carea }) = hocr_parser::find_node(&page, &to_carea) {
            page.add_block(Some(carea), payload.bbox, payload.block_type, payload.shrink_wrap_carea, payload.erase_underneath, payload.erase_overlap)
        }
        else {
            return (StatusCode::NOT_FOUND, "to_carea not found").into_response();
        }
    }
    else {
        page.add_block(None, payload.bbox, payload.block_type, payload.shrink_wrap_carea, payload.erase_underneath, payload.erase_overlap)
    };

    let new_id = match result {
        Ok(id) => Some(id),
        Err(_) => None,
    };

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, new_id).into_response()
}

pub async fn block_remove(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(path) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let HocrPath::Block { carea, block } = path else {
        return StatusCode::NOT_FOUND.into_response();
    };

    page.remove_block(carea, block);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn block_change_type(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
    Json(payload): Json<MorphRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };

    let Some(HocrPath::Block { carea, block }) = hocr_parser::find_node(&page, &id) else {
        return StatusCode::NOT_FOUND.into_response();
    };

    let Some(kind) = HocrBlockKind::from_json_name(&payload.turn_into) else {
        return StatusCode::BAD_REQUEST.into_response();
    };

    page.change_block_kind(carea, block, kind);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn block_change_type_bulk(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Json(payload): Json<MorphRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };

    let Some(kind) = HocrBlockKind::from_json_name(&payload.turn_into) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "Invalid block kind"})),
        )
            .into_response();
    };

    // Shared with the MCP mark_heading tool, so both paths merge and retype identically.
    if payload.merge {
        if let Err(err) = hocr_edit::merge_and_retype(&mut page, &payload.item_ids, kind) {
            return (StatusCode::BAD_REQUEST, Json(json!({"error": err}))).into_response();
        }
    } else {
        let blocks = match hocr_edit::resolve_blocks(&page, &payload.item_ids) {
            Ok(blocks) => blocks,
            Err(err) => {
                return (StatusCode::BAD_REQUEST, Json(json!({"error": err}))).into_response();
            }
        };
        for (carea, block) in blocks {
            page.change_block_kind(carea, block, kind.clone());
        }
    }

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn block_toggle_hint(
    State(state): State<AppState>,
    Path((machine_name, stem, id, hint_name)): Path<(String, String, String, String)>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };

    let Some(HocrPath::Block { carea, block }) = hocr_parser::find_node(&page, &id) else {
        return StatusCode::NOT_FOUND.into_response();
    };

    if let Err(err) = page.toggle_block_hint(carea, block, &hint_name) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": err}))).into_response();
    }

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

// ── LINE ─────────────────────────────────────────────────────────────

pub async fn line_merge(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
    Json(payload): Json<MergeRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(path1) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(path2) = hocr_parser::find_node(&page, &payload.other_id) else { return StatusCode::NOT_FOUND.into_response() };
    let HocrPath::Line {
        carea: carea1,
        block: block1,
        line: line1,
    } = path1
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let HocrPath::Line {
        carea: carea2,
        block: block2,
        line: line2,
    } = path2
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if carea1 != carea2 || block1 != block2 {
        return StatusCode::BAD_REQUEST.into_response();
    }

    page.merge_line(carea1, block1, line1, line2);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn lines_merge(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Json(payload): Json<MergeItemsRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let paths = payload
        .item_ids
        .iter()
        .map(|id| hocr_parser::find_node(&page, id))
        .collect::<Vec<_>>();

    if paths
        .iter()
        .any(|path| !matches!(path, Some(HocrPath::Line { .. })))
    {
        return StatusCode::BAD_REQUEST.into_response();
    }

    let mut lines = paths
        .iter()
        .map(|path| {
            if let Some(HocrPath::Line {
                carea,
                block,
                line,
            }) = path
            {
                (*carea, *block, *line)
            } else {
                unreachable!()
            }
        })
        .collect::<Vec<(usize, usize, usize)>>();

    match page.merge_lines(&mut lines) {
        Ok(()) => {}
        Err(err) => return (StatusCode::BAD_REQUEST, Json(json!({"error": err}))).into_response(),
    }

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn line_move_up(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(path) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let HocrPath::Line { carea, block, line } = path else {
        return StatusCode::NOT_FOUND.into_response();
    };

    page.move_line_up(carea, block, line);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn line_move_down(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(path) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let HocrPath::Line { carea, block, line } = path else {
        return StatusCode::NOT_FOUND.into_response();
    };

    page.move_line_down(carea, block, line);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn line_add(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Json(payload): Json<AddRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(to_block) = payload.to_block else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(HocrPath::Block { carea, block }) = hocr_parser::find_node(&page, &to_block) else {
        return StatusCode::NOT_FOUND.into_response();
    };

    page.add_line(carea, block, payload.bbox);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn line_remove(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(path) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let HocrPath::Line { carea, block, line } = path else {
        return StatusCode::NOT_FOUND.into_response();
    };

    page.remove_line(carea, block, line);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

// ── WORD ─────────────────────────────────────────────────────────────

/// Correct one word's text, and record how sure of it the caller is.
///
/// The box and the language are left as they were, since neither changes when a reading
/// is corrected. The confidence does: `wconf` is the caller's own, and the interface
/// sends 100, because a person retyping a word is looking straight at it.
///
/// One word per call, because that is what the user does in the interface: the agent-side
/// twin in `mcp` takes a whole page's corrections at once.
pub async fn word_change_text(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
    Json(payload): Json<ChangeTextRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };

    if let Err(err) = hocr_edit::change_word_text(&mut page, &id, &payload.text, payload.wconf) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": err}))).into_response();
    }

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn word_merge(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
    Json(payload): Json<MergeRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(path1) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(path2) = hocr_parser::find_node(&page, &payload.other_id) else { return StatusCode::NOT_FOUND.into_response() };
    let HocrPath::Word {
        carea: carea1,
        block: block1,
        line: line1,
        word: word1,
    } = path1
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let HocrPath::Word {
        carea: carea2,
        block: block2,
        line: line2,
        word: word2,
    } = path2
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if carea1 != carea2 || block1 != block2 || line1 != line2 {
        return StatusCode::BAD_REQUEST.into_response();
    }

    page.merge_word(carea1, block1, line1, word1, word2);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn words_merge(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Json(payload): Json<MergeItemsRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let paths = payload
        .item_ids
        .iter()
        .map(|id| hocr_parser::find_node(&page, id))
        .collect::<Vec<_>>();

    if paths
        .iter()
        .any(|path| !matches!(path, Some(HocrPath::Word { .. })))
    {
        return StatusCode::BAD_REQUEST.into_response();
    }

    let mut words = paths
        .iter()
        .map(|path| {
            if let Some(HocrPath::Word {
                carea,
                block,
                line,
                word,
            }) = path
            {
                (*carea, *block, *line, *word)
            } else {
                unreachable!()
            }
        })
        .collect::<Vec<(usize, usize, usize, usize)>>();

    match page.merge_words(&mut words) {
        Ok(()) => {}
        Err(err) => return (StatusCode::BAD_REQUEST, Json(json!({"error": err}))).into_response(),
    }

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn word_move_up(
    State(_state): State<AppState>,
    Path((_machine_name, _stem, _id)): Path<(String, String, String)>,
) -> impl IntoResponse {
    StatusCode::NOT_IMPLEMENTED
}

pub async fn word_move_down(
    State(_state): State<AppState>,
    Path((_machine_name, _stem, _id)): Path<(String, String, String)>,
) -> impl IntoResponse {
    StatusCode::NOT_IMPLEMENTED
}

pub async fn word_add(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
    Json(payload): Json<AddRequest>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(to_line) = payload.to_block else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(HocrPath::Line { carea, block, line }) = hocr_parser::find_node(&page, &to_line)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };

    page.add_word(carea, block, line, payload.bbox, payload.text);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn word_remove(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
) -> impl IntoResponse {
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };
    let Some(path) = hocr_parser::find_node(&page, &id) else { return StatusCode::NOT_FOUND.into_response() };
    let HocrPath::Word {
        carea,
        block,
        line,
        word,
    } = path
    else {
        return StatusCode::NOT_FOUND.into_response();
    };

    page.remove_word(carea, block, line, word);

    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

pub async fn word_rescan(
    State(state): State<AppState>,
    Path((machine_name, stem, id)): Path<(String, String, String)>,
    Json(payload): Json<RescanRequest>,
) -> impl IntoResponse {
    // 1. Parse current page hOCR
    let mut page = match parse_page(&state.projects_dir, &machine_name, &stem).await {
        Ok(page) => page,
        Err(status_code) => return status_code.into_response(),
    };

    // 2. Find the selected word by ID
    let word_path = match hocr_parser::find_node(&page, &id) {
        Some(HocrPath::Word {
            carea,
            block,
            line,
            word,
        }) => HocrPath::Word {
            carea,
            block,
            line,
            word,
        },
        _ => return StatusCode::NOT_FOUND.into_response(),
    };

    let HocrPath::Word {
        carea: c_idx,
        block: b_idx,
        line: l_idx,
        word: w_idx,
    } = word_path
    else {
        unreachable!()
    };
    let word_bbox = page.careas[c_idx].blocks[b_idx].lines[l_idx].words[w_idx].bbox;
    let dx = word_bbox.left().max(0);
    let dy = word_bbox.top().max(0);

    // 3. Load the page image from disk
    let pages_db_path = state
        .projects_dir
        .join(&machine_name)
        .join("pages")
        .join("pagedata.json");
    let pages_db = storage::load_page_db(&pages_db_path);
    let page_meta = match pages_db.pages.iter().find(|p| {
        std::path::Path::new(&p.scan)
            .file_stem()
            .and_then(|s| s.to_str())
            == Some(&stem)
    }) {
        Some(p) => p,
        None => return StatusCode::NOT_FOUND.into_response(),
    };

    let scan_path = state
        .projects_dir
        .join(&machine_name)
        .join("pages")
        .join("scans")
        .join(&page_meta.scan);
    let img_bytes = match tokio::fs::read(&scan_path).await {
        Ok(b) => b,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };

    // 4. Get page CropEdges
    let crop_edges = page_meta.crop_edges;

    // Load project metadata to get processing settings
    let project = match storage::read_project(&state.projects_dir, &machine_name) {
        Ok(p) => p,
        Err(status) => return status.into_response(),
    };

    // 5. Extract image segment using word_bbox (with 50px padding and settings)
    // For word rescan, we don't have child image blocks to mask. A Block hint
    // around this word is dropped for the same reason as in carea_rescan.
    let hints = crate::image_utils::hints_for_region(&page_meta.hints, word_bbox);
    let processed_bytes = match crate::image_utils::extract_and_process_carea_image(
        &img_bytes,
        word_bbox,
        crop_edges,
        &[],
        &hints,
        50,
        project.processing.as_ref(),
    ) {
        Ok(b) => b,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };

    // 6. Recognise with whichever backend Settings selects.
    let target = match crate::ocr::resolve(&state) {
        Ok(target) => target,
        Err(e) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error": e})),
            )
                .into_response();
        }
    };

    let ocr_results = match crate::ocr::run(
        &target,
        vec![("rescan.png".to_string(), processed_bytes)],
        &payload.language,
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };

    let hocr_text = match ocr_results.into_iter().next() {
        Some(r) => match r.hocr {
            Some(h) => h,
            None => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    r.error.unwrap_or("OCR failed".to_string()),
                )
                    .into_response()
            }
        },
        None => return (StatusCode::INTERNAL_SERVER_ERROR, "OCR failed").into_response(),
    };

    println!("{:?}", hocr_text.clone());

    // 7. Parse the returned hOCR as a HocrPage
    let mut new_page =
        match tokio::task::spawn_blocking(move || crate::hocr_parser::parse(&hocr_text, ParserConfig::default()))
            .await
            .unwrap_or(None)
        {
            Some(p) => p,
            None => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to parse OCR result",
                )
                    .into_response()
            }
        };
    new_page.cascade_lang(Some(&payload.language));

    // 8. Harvest all words from new_page and shift them by (+dx - 50, +dy - 50)
    let mut new_words = new_page.collect_all_words();
    for nw in &mut new_words {
        nw.shift(dx - 50, dy - 50);
    }

    // 9. Replace the original word with the new words
    page.replace_words(&id, new_words);

    // 10. Save the updated hOCR and return the page JSON
    save_and_report(&page, &state.projects_dir, &machine_name, &stem, None).into_response()
}

// ── TOOLS ────────────────────────────────────────────────────────────

pub async fn parse_page(
    projects_dir: &PathBuf,
    machine_name: &str,
    stem: &str,
) -> Result<HocrPage, StatusCode> {
    let Some(hocr_path) = storage::hocr_active_path(&projects_dir, &machine_name, &stem) else {
        return Err(StatusCode::NOT_FOUND);
    };

    let html = match tokio::fs::read_to_string(&hocr_path).await {
        Ok(s) => s,
        Err(_) => return Err(StatusCode::INTERNAL_SERVER_ERROR),
    };

    let page = tokio::task::spawn_blocking(move || crate::hocr_parser::parse(&html, ParserConfig::default()))
        .await
        .unwrap_or(None);

    match page {
        Some(mut p) => {
            p.page_id = stem.to_string();
            Ok(p)
        }
        None => Err(StatusCode::UNPROCESSABLE_ENTITY),
    }
}

pub async fn restore_from_original(
    State(state): State<AppState>,
    Path((machine_name, stem)): Path<(String, String)>,
) -> impl IntoResponse {
    let edited_path = storage::hocr_edited_path(&state.projects_dir, &machine_name, &stem);
    let original_path = storage::hocr_original_path(&state.projects_dir, &machine_name, &stem);

    if !edited_path.exists() {
        return StatusCode::NOT_FOUND.into_response();
    }

    if let Err(_e) = std::fs::copy(&original_path, &edited_path) {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }

    // Reverts every hand-marked heading on the page in one step, and writes the
    // file directly rather than through save_and_report, so it needs its own
    // reconcile.
    structure_sync::sync_stems(
        &state.projects_dir,
        &machine_name,
        std::slice::from_ref(&stem),
    );
    section_map::sync_stems(
        &state.projects_dir,
        &machine_name,
        std::slice::from_ref(&stem),
    );

    get_hocr_json(State(state), Path((machine_name, stem)), Query(ParserConfig::default()))
        .await
        .into_response()
}
