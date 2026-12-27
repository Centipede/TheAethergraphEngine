//! REST surface for Compile mode: what the mappings hold, and what one section
//! reads as.
//!
//! Two of the three are read-only and serve the screen on which a mapping can
//! be looked at. The third compiles: it writes `compilations/<path_full>/`, so
//! it is a POST, because a GET that leaves files behind would be a lie. See
//! [`section_compile`](crate::routes::projects::section_compile).

use axum::extract::{Path as RoutePath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use crate::routes::projects::{section_compile, storage};
use crate::state::AppState;

/// Refuse a project that does not exist before anything is read, and keep the
/// name from walking out of the projects directory.
fn check_project(state: &AppState, machine_name: &str) -> Result<(), Response> {
    if !storage::is_valid_machine_name(machine_name) {
        return Err((StatusCode::BAD_REQUEST, "invalid project name").into_response());
    }
    storage::read_project(&state.projects_dir, machine_name)
        .map(|_| ())
        .map_err(|status| status.into_response())
}

/// Every mapping the book holds: which sections carry content, and how much.
///
/// A book with no mappings answers with an empty list rather than a 404. That
/// is the state of every book until a headline is promoted, and the screen says
/// so in words of its own.
pub async fn mappings_get(
    State(state): State<AppState>,
    RoutePath(machine_name): RoutePath<String>,
) -> Response {
    if let Err(response) = check_project(&state, &machine_name) {
        return response;
    }
    Json(section_compile::summaries(&state.projects_dir, &machine_name)).into_response()
}

/// One section, read back as text.
///
/// `404` where the section has no mapping, which is both "nothing derived one
/// yet" and "this section holds no content"; the screen reports it as an empty
/// section either way, since neither is a fault.
pub async fn compiled_get(
    State(state): State<AppState>,
    RoutePath((machine_name, path_full)): RoutePath<(String, String)>,
) -> Response {
    if let Err(response) = check_project(&state, &machine_name) {
        return response;
    }
    match section_compile::compile(&state.projects_dir, &machine_name, &path_full) {
        Ok(Some(section)) => Json(section).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            format!("no mapping for '{path_full}'"),
        )
            .into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e).into_response(),
    }
}

/// Compile one section to Markdown, and say what was written.
///
/// A POST because it writes: `section.md` and the cropped pictures beside it.
/// Rerunning it is the way to pick up an edit, and it rebuilds the folder
/// rather than adding to it.
pub async fn compile_post(
    State(state): State<AppState>,
    RoutePath((machine_name, path_full)): RoutePath<(String, String)>,
) -> Response {
    if let Err(response) = check_project(&state, &machine_name) {
        return response;
    }
    match section_compile::compile_markdown(&state.projects_dir, &machine_name, &path_full) {
        Ok(Some(report)) => Json(report).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            format!("no mapping for '{path_full}'"),
        )
            .into_response(),
        Err(message) => (StatusCode::BAD_REQUEST, message).into_response(),
    }
}
