//! REST surface for the Bindery: what has been compiled of a book, and the
//! export of it.
//!
//! Two routes. The GET is the screen's reading of where the book stands -- one
//! row per section, whether it is compiled, whether that compilation is behind
//! its mapping -- and writes nothing. The POST is the export, which writes
//! outside every project, into `exports/`. See
//! [`export`](crate::routes::projects::export).

use axum::extract::{Path as RoutePath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use crate::routes::projects::export::{self, ExportMode};
use crate::routes::projects::models::Project;
use crate::routes::projects::storage;
use crate::state::AppState;

/// One section, as the Bindery's table lists it.
///
/// A flat row rather than a tree: `depth` is what the screen indents by, and a
/// tree would have to be flattened again to be drawn. The order is the book's.
#[derive(serde::Serialize)]
pub struct SpineRow {
    pub path_full: String,
    pub depth: usize,
    pub title: String,
    pub children: Vec<String>,
    /// Whether this section has been compiled.
    pub compiled: bool,
    /// Whether it carries content at all -- a parent above its chapters may
    /// not.
    pub mapped: bool,
    /// Whether its compilation is older than its mapping.
    pub stale: bool,
    pub images: usize,
}

/// Refuse a project that does not exist before anything is read, and keep the
/// name from walking out of the projects directory.
fn project(state: &AppState, machine_name: &str) -> Result<Project, Response> {
    if !storage::is_valid_machine_name(machine_name) {
        return Err((StatusCode::BAD_REQUEST, "invalid project name").into_response());
    }
    storage::read_project(&state.projects_dir, machine_name).map_err(|status| status.into_response())
}

/// Where the book stands: every section, and what has been compiled of it.
///
/// A book with nothing compiled answers with its sections and `compiled: false`
/// on each, rather than with an error: that is the state of every book until
/// the Codex has been round it, and the screen says so in words of its own.
pub async fn spine_get(
    State(state): State<AppState>,
    RoutePath(machine_name): RoutePath<String>,
) -> Response {
    let project = match project(&state, &machine_name) {
        Ok(project) => project,
        Err(response) => return response,
    };

    match export::spine(&state.projects_dir, &project) {
        Ok(spine) => Json(
            spine
                .into_iter()
                .map(|entry| SpineRow {
                    path_full: entry.path_full,
                    depth: entry.depth,
                    title: entry.title,
                    children: entry.children,
                    compiled: entry.markdown.is_some(),
                    mapped: entry.mapped,
                    stale: entry.stale,
                    images: entry.images.len(),
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(message) => (StatusCode::BAD_REQUEST, message).into_response(),
    }
}

/// Export the book, and say what was written.
///
/// A POST because it writes, and the folder it writes is rebuilt rather than
/// added to. `404` for a format the Bindery does not have, which is the honest
/// answer: the route named something that does not exist.
pub async fn export_post(
    State(state): State<AppState>,
    RoutePath((machine_name, mode)): RoutePath<(String, String)>,
) -> Response {
    let project = match project(&state, &machine_name) {
        Ok(project) => project,
        Err(response) => return response,
    };

    let Some(mode) = ExportMode::from_slug(&mode) else {
        return (StatusCode::NOT_FOUND, format!("no export format '{mode}'")).into_response();
    };

    match export::export(&state.projects_dir, &state.exports_dir, &project, mode) {
        Ok(report) => Json(report).into_response(),
        Err(message) => (StatusCode::INTERNAL_SERVER_ERROR, message).into_response(),
    }
}
