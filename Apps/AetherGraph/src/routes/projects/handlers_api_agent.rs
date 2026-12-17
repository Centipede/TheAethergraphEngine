//! REST surface for the agent's files: the shared brief, a project's notes,
//! and the scripts it keeps.
//!
//! Read and write only -- there is nothing to create, delete or rename here,
//! because the agent owns these files and this page is the person looking over
//! its shoulder. The one write is a whole-file PUT, which is how the other
//! single-document stores in this API work
//! (`put_project_structure`, `put_project_metadata`); work items are granular
//! instead because an agent appends to them item by item, and a Markdown note
//! has no items to append. The lost-update problem a whole-file PUT would
//! otherwise have is handled by the modification time the body carries -- see
//! [`crate::routes::projects::agent_files`].

use axum::extract::{Path as RoutePath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use crate::routes::projects::agent_files::{self, AgentError, NoteSave};
use crate::routes::projects::storage;
use crate::state::AppState;

fn fail(e: AgentError) -> Response {
    (e.status(), e.message().to_string()).into_response()
}

/// Refuse a project that does not exist, before anything is read or written.
///
/// Same guard as the work-item handlers use, and for the same two reasons: a
/// mistyped name would otherwise grow a stray `projects/<typo>/agent/` on the
/// first save, and `is_valid_machine_name` is what keeps the segment from
/// walking out of the projects directory.
fn check_project(state: &AppState, machine_name: &str) -> Result<(), Response> {
    if !storage::is_valid_machine_name(machine_name) {
        return Err((StatusCode::BAD_REQUEST, "invalid project name").into_response());
    }
    storage::read_project(&state.projects_dir, machine_name)
        .map(|_| ())
        .map_err(|status| status.into_response())
}

// ── SHARED BRIEF ─────────────────────────────────────────────────────────────

/// `projects/CLAUDE.md`, shown on the project list.
pub async fn shared_notes_get(State(state): State<AppState>) -> Response {
    match agent_files::read_note(
        &state.projects_dir,
        &agent_files::shared_notes_path(&state.projects_dir),
    ) {
        Ok(doc) => Json(doc).into_response(),
        Err(e) => fail(e),
    }
}

pub async fn shared_notes_put(
    State(state): State<AppState>,
    Json(payload): Json<NoteSave>,
) -> Response {
    match agent_files::write_note(
        &state.projects_dir,
        &agent_files::shared_notes_path(&state.projects_dir),
        &payload,
    ) {
        Ok(doc) => Json(doc).into_response(),
        Err(e) => fail(e),
    }
}

// ── A PROJECT'S AGENT FOLDER ─────────────────────────────────────────────────

/// Notes and tools together: what the project's Agent page opens with.
pub async fn agent_overview_get(
    State(state): State<AppState>,
    RoutePath(machine_name): RoutePath<String>,
) -> Response {
    if let Err(response) = check_project(&state, &machine_name) {
        return response;
    }
    match agent_files::read_overview(&state, &machine_name) {
        Ok(overview) => Json(overview).into_response(),
        Err(e) => fail(e),
    }
}

pub async fn agent_notes_get(
    State(state): State<AppState>,
    RoutePath(machine_name): RoutePath<String>,
) -> Response {
    if let Err(response) = check_project(&state, &machine_name) {
        return response;
    }
    match agent_files::read_note(
        &state.projects_dir,
        &agent_files::project_notes_path(&state.projects_dir, &machine_name),
    ) {
        Ok(doc) => Json(doc).into_response(),
        Err(e) => fail(e),
    }
}

pub async fn agent_notes_put(
    State(state): State<AppState>,
    RoutePath(machine_name): RoutePath<String>,
    Json(payload): Json<NoteSave>,
) -> Response {
    if let Err(response) = check_project(&state, &machine_name) {
        return response;
    }
    match agent_files::write_note(
        &state.projects_dir,
        &agent_files::project_notes_path(&state.projects_dir, &machine_name),
        &payload,
    ) {
        Ok(doc) => Json(doc).into_response(),
        Err(e) => fail(e),
    }
}

pub async fn agent_tools_get(
    State(state): State<AppState>,
    RoutePath(machine_name): RoutePath<String>,
) -> Response {
    if let Err(response) = check_project(&state, &machine_name) {
        return response;
    }
    match agent_files::list_tools(&agent_files::tools_dir(&state.projects_dir, &machine_name)) {
        Ok(listing) => Json(listing).into_response(),
        Err(e) => fail(e),
    }
}

/// One script, as text.
///
/// The path is a wildcard because the agent groups its scripts into
/// subfolders; everything that makes that safe is in
/// [`crate::routes::projects::agent_files::read_tool`], which is the only
/// function that turns one of these strings into a path.
pub async fn agent_tool_get(
    State(state): State<AppState>,
    RoutePath((machine_name, tool_path)): RoutePath<(String, String)>,
) -> Response {
    if let Err(response) = check_project(&state, &machine_name) {
        return response;
    }
    match agent_files::read_tool(
        &agent_files::tools_dir(&state.projects_dir, &machine_name),
        &tool_path,
    ) {
        Ok(doc) => Json(doc).into_response(),
        Err(e) => fail(e),
    }
}
