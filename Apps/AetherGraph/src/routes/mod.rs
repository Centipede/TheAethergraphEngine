pub mod projects;

use axum::{
    extract::DefaultBodyLimit,
    http::{header, StatusCode},
    response::{IntoResponse},
    routing::{delete, get, patch, post},
    Router,
};
use rust_embed::RustEmbed;
use projects::{handlers_api, handlers_web};
use crate::routes::projects::handlers_api_hocr;
use crate::routes::projects::handlers_api_pdf;
use crate::routes::projects::handlers_api_pdf_text;
use crate::routes::projects::handlers_api_agent;
use crate::routes::projects::handlers_api_compile;
use crate::routes::projects::handlers_api_export;
use crate::routes::projects::handlers_api_worknotes;
use crate::state::AppState;

#[derive(RustEmbed)]
#[folder = "static/"]
struct Assets;

async fn static_handler(uri: axum::http::Uri) -> impl IntoResponse {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };

    match Assets::get(path) {
        Some(content) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            ([(header::CONTENT_TYPE, mime.as_ref().to_owned())], content.data).into_response()
        }
        None => match Assets::get("index.html") {
            Some(content) => {
                let mime = mime_guess::from_path("index.html").first_or_octet_stream();
                ([(header::CONTENT_TYPE, mime.as_ref().to_owned())], content.data).into_response()
            }
            None => StatusCode::NOT_FOUND.into_response(),
        },
    }
}

pub fn build_router(state: AppState) -> Router {

    // @formatter:off

    let api = Router::new()
        .route("/settings",                                                             get(handlers_api::settings_get).post(handlers_api::settings_post))
        .route("/settings/service/status",                                              get(handlers_api::settings_service_status_get))
        .route("/agent-focus",                                                          get(handlers_api::agent_focus_get).delete(handlers_api::agent_focus_delete))
        .route("/projects",                                                             get(handlers_api::list_projects).post(handlers_api::create_project))
        .route("/projects/{machine_name}",                                              get(handlers_api::get_project_metadata).put(handlers_api::put_project_metadata))
        .route("/projects/{machine_name}/structure",                                    get(handlers_api::get_project_structure).put(handlers_api::put_project_structure))
        .route("/projects/{machine_name}/structure/view",                               get(handlers_api::get_project_structure_view))
        .route("/projects/{machine_name}/structure/section",                            post(handlers_api::post_structure_section_properties))
        .route("/projects/{machine_name}/structure/sections",                           post(handlers_api::post_structure_sections).delete(handlers_api::delete_structure_sections))
        .route("/projects/{machine_name}/structure/organise",                           post(handlers_api::post_structure_organise))
        .route("/projects/{machine_name}/structure/flows",                              post(handlers_api::post_structure_flows))
        .route("/projects/{machine_name}/structure/numbering",                          post(handlers_api::post_structure_numbering))
        .route("/projects/{machine_name}/structure/headlines",                          post(handlers_api::sync_structure_headlines))
        .route("/projects/{machine_name}/sections/mappings",                            get(handlers_api_compile::mappings_get))
        .route("/projects/{machine_name}/sections/mappings/{path_full}",                get(handlers_api_compile::compiled_get))
        .route("/projects/{machine_name}/sections/compilations/{path_full}",            post(handlers_api_compile::compile_post))
        .route("/projects/{machine_name}/exports",                                      get(handlers_api_export::spine_get))
        .route("/projects/{machine_name}/exports/{mode}",                               post(handlers_api_export::export_post))
        .route("/projects/{machine_name}/pages",                                        get(handlers_api::get_project_pagesdb).put(handlers_api::put_project_pagesdb))
        .route("/projects/{machine_name}/pages/save-all",                               post(handlers_api::save_all_pages))
        .route("/projects/{machine_name}/pages/hocr-status",                            get(handlers_api::get_hocr_status))
        .route("/projects/{machine_name}/pages/{stem}/hocr-json",                       get(handlers_api::get_hocr_json))
        .route("/projects/{machine_name}/pages/{stem}/auto-layout",                     post(handlers_api::auto_layout))
        .route("/projects/{machine_name}/pages/{stem}/auto-flow",                       post(handlers_api::auto_flow))
        .route("/projects/{machine_name}/pages/{stem}/auto-bridge-page",                post(handlers_api::auto_bridge_page))
        .route("/projects/{machine_name}/pages/{stem}/hocr/blocks/{id}/auto-bridge",    post(handlers_api::auto_bridge_block))
        .route("/projects/{machine_name}/pages/{stem}/restore-original",                post(handlers_api_hocr::restore_from_original))
        .route("/projects/{machine_name}/pages/{stem}/hocr/careas/merge",               post(handlers_api_hocr::careas_merge))
        .route("/projects/{machine_name}/pages/{stem}/hocr/careas/change-flow",         post(handlers_api_hocr::carea_change_flow_bulk))
        .route("/projects/{machine_name}/pages/{stem}/hocr/careas/change-layout",       post(handlers_api_hocr::carea_change_layout_bulk))
        .route("/projects/{machine_name}/pages/{stem}/hocr/careas/add",                 post(handlers_api_hocr::carea_add))
        .route("/projects/{machine_name}/pages/{stem}/hocr/careas/clusters",            get(handlers_api_hocr::careas_clusters))
        .route("/projects/{machine_name}/pages/{stem}/hocr/careas/{id}/merge",          post(handlers_api_hocr::carea_merge))
        .route("/projects/{machine_name}/pages/{stem}/hocr/careas/{id}/split",          post(handlers_api_hocr::carea_split))
        .route("/projects/{machine_name}/pages/{stem}/hocr/careas/{id}/move-up",        post(handlers_api_hocr::carea_move_up))
        .route("/projects/{machine_name}/pages/{stem}/hocr/careas/{id}/move-down",      post(handlers_api_hocr::carea_move_down))
        .route("/projects/{machine_name}/pages/{stem}/hocr/careas/{id}/remove",         post(handlers_api_hocr::carea_remove))
        .route("/projects/{machine_name}/pages/{stem}/hocr/careas/{id}/rescan",         post(handlers_api_hocr::carea_rescan))
        .route("/projects/{machine_name}/pages/{stem}/hocr/careas/{id}/change-flow",    post(handlers_api_hocr::carea_change_flow))
        .route("/projects/{machine_name}/pages/{stem}/hocr/careas/{id}/change-layout",  post(handlers_api_hocr::carea_change_layout))
        .route("/projects/{machine_name}/pages/{stem}/hocr/blocks/add",                 post(handlers_api_hocr::block_add))
        .route("/projects/{machine_name}/pages/{stem}/hocr/blocks/merge",               post(handlers_api_hocr::blocks_merge))
        .route("/projects/{machine_name}/pages/{stem}/hocr/blocks/change-type",         post(handlers_api_hocr::block_change_type_bulk))
        .route("/projects/{machine_name}/pages/{stem}/hocr/blocks/{id}/merge",          post(handlers_api_hocr::block_merge))
        .route("/projects/{machine_name}/pages/{stem}/hocr/blocks/{id}/split",          post(handlers_api_hocr::block_split))
        .route("/projects/{machine_name}/pages/{stem}/hocr/blocks/{id}/move-up",        post(handlers_api_hocr::block_move_up))
        .route("/projects/{machine_name}/pages/{stem}/hocr/blocks/{id}/move-down",      post(handlers_api_hocr::block_move_down))
        .route("/projects/{machine_name}/pages/{stem}/hocr/blocks/{id}/remove",         post(handlers_api_hocr::block_remove))
        .route("/projects/{machine_name}/pages/{stem}/hocr/blocks/{id}/change-type",    post(handlers_api_hocr::block_change_type))
        .route("/projects/{machine_name}/pages/{stem}/hocr/blocks/{id}/toggle-hint/{hint_name}", post(handlers_api_hocr::block_toggle_hint))
        .route("/projects/{machine_name}/pages/{stem}/hocr/lines/add",                  post(handlers_api_hocr::line_add))
        .route("/projects/{machine_name}/pages/{stem}/hocr/lines/merge",                post(handlers_api_hocr::lines_merge))
        .route("/projects/{machine_name}/pages/{stem}/hocr/lines/{id}/merge",           post(handlers_api_hocr::line_merge))
        .route("/projects/{machine_name}/pages/{stem}/hocr/lines/{id}/move-up",         post(handlers_api_hocr::line_move_up))
        .route("/projects/{machine_name}/pages/{stem}/hocr/lines/{id}/move-down",       post(handlers_api_hocr::line_move_down))
        .route("/projects/{machine_name}/pages/{stem}/hocr/lines/{id}/remove",          post(handlers_api_hocr::line_remove))
        .route("/projects/{machine_name}/pages/{stem}/hocr/words/add",                  post(handlers_api_hocr::word_add))
        .route("/projects/{machine_name}/pages/{stem}/hocr/words/merge",                post(handlers_api_hocr::words_merge))
        .route("/projects/{machine_name}/pages/{stem}/hocr/words/{id}/merge",           post(handlers_api_hocr::word_merge))
        .route("/projects/{machine_name}/pages/{stem}/hocr/words/{id}/move-up",         post(handlers_api_hocr::word_move_up))
        .route("/projects/{machine_name}/pages/{stem}/hocr/words/{id}/move-down",       post(handlers_api_hocr::word_move_down))
        .route("/projects/{machine_name}/pages/{stem}/hocr/words/{id}/remove",          post(handlers_api_hocr::word_remove))
        .route("/projects/{machine_name}/pages/{stem}/hocr/words/{id}/rescan",          post(handlers_api_hocr::word_rescan))
        .route("/projects/{machine_name}/pages/{stem}/hocr/words/{id}/change-text",     post(handlers_api_hocr::word_change_text))
        .route("/projects/{machine_name}/pages/scan",                                   get(handlers_api::scan_pages_get).post(handlers_api::scan_pages_post).delete(handlers_api::scan_pages_delete))
        .route("/projects/{machine_name}/pages/append",                                 post(handlers_api::post_append_images).layer(DefaultBodyLimit::disable()))
        .route("/projects/{machine_name}/pages/insert",                                 post(handlers_api::post_append_images).layer(DefaultBodyLimit::disable()))
        .route("/projects/{machine_name}/pages/remove",                                 post(handlers_api::post_remove_images))
        .route("/ocr/local/availability",                                               get(handlers_api::ocr_local_availability_get))
        .route("/pdf/availability",                                                     get(handlers_api_pdf::pdf_availability_get))
        .route("/projects/{machine_name}/pdf/sources",                                  get(handlers_api_pdf::pdf_sources_get).post(handlers_api_pdf::pdf_source_post).layer(DefaultBodyLimit::disable()))
        .route("/projects/{machine_name}/pdf/sources/{name}",                           delete(handlers_api_pdf::pdf_source_delete))
        .route("/projects/{machine_name}/pdf/sources/{name}/probe",                     get(handlers_api_pdf::pdf_probe_get))
        .route("/projects/{machine_name}/pdf/sources/{name}/preview",                   get(handlers_api_pdf::pdf_preview_get))
        .route("/projects/{machine_name}/pdf/sources/{name}/text",                      get(handlers_api_pdf::pdf_text_get))
        .route("/projects/{machine_name}/pdf/names",                                    post(handlers_api_pdf::pdf_names_post))
        .route("/projects/{machine_name}/pdf/import",                                   get(handlers_api_pdf::pdf_import_get).post(handlers_api_pdf::pdf_import_post).delete(handlers_api_pdf::pdf_import_delete))
        .route("/projects/{machine_name}/worknotes",                                    get(handlers_api_worknotes::worknotes_get).post(handlers_api_worknotes::worknotes_post))
        .route("/projects/{machine_name}/worknotes/{id}",                               patch(handlers_api_worknotes::worknote_patch).delete(handlers_api_worknotes::worknote_delete))
        .route("/projects/{machine_name}/worknotes/{id}/replies",                       post(handlers_api_worknotes::worknote_reply_post))
        .route("/projects/{machine_name}/pages/pdf-text",                               get(handlers_api_pdf_text::pdf_text_get).post(handlers_api_pdf_text::pdf_text_post).delete(handlers_api_pdf_text::pdf_text_delete))
        .route("/agent/notes",                                                          get(handlers_api_agent::shared_notes_get).put(handlers_api_agent::shared_notes_put))
        .route("/agent/guide",                                                          get(handlers_api_agent::agent_guide_get))
        .route("/agent/guide/{topic}",                                                  get(handlers_api_agent::agent_guide_topic_get))
        .route("/projects/{machine_name}/agent",                                        get(handlers_api_agent::agent_overview_get))
        .route("/projects/{machine_name}/agent/notes",                                  get(handlers_api_agent::agent_notes_get).put(handlers_api_agent::agent_notes_put))
        .route("/projects/{machine_name}/agent/tools",                                  get(handlers_api_agent::agent_tools_get))
        .route("/projects/{machine_name}/agent/tools/{*tool_path}",                     get(handlers_api_agent::agent_tool_get))
        ;

    // @formatter:on

    let projects = Router::new()
        .route("/", get(handlers_web::vue_app))
        .fallback(handlers_web::vue_app);

    Router::new()
        .route("/", get(handlers_web::vue_app))
        .route("/media/projects/{machine_name}/pages/thumbs/{filename}", get(handlers_web::serve_thumb))
        .route("/media/projects/{machine_name}/pages/scans/{filename}", get(handlers_web::serve_scan))
        .nest("/projects", projects)
        .nest("/api", api)
        // Must come before the fallback, or the SPA catch-all swallows /mcp.
        .nest_service("/mcp", crate::mcp::service(state.clone()))
        .fallback(static_handler)
        .with_state(state)
}
