//! REST surface for work items. The UI's half of the handover; the agent's
//! half is in `crate::mcp`.
//!
//! Everything that writes goes through
//! [`crate::routes::projects::worknotes::with_worknotes`], so these handlers
//! hold no logic of their own beyond turning a [`WorkError`] into a status
//! code. Every write is attributed to [`Actor::human`]: this API is the
//! interface the person is using, and an agent never reaches it -- it has the
//! MCP tools, which stamp themselves.
//!
//! Granular routes rather than one whole-file PUT, because the UI and an agent
//! write concurrently: a PUT of the whole database would quietly drop whatever
//! the other side had added since the page was loaded.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;

use crate::routes::projects::models::Actor;
use crate::routes::projects::storage;
use crate::routes::projects::worknotes::{self, NewWorkItem, WorkError, WorkItemPatch};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct ReplyRequest {
    pub text: String,
}

fn fail(e: WorkError) -> Response {
    (e.status(), e.message().to_string()).into_response()
}

/// Refuse a project that does not exist, before anything is written.
///
/// Two reasons. A mistyped `machine_name` would otherwise create
/// `projects/<typo>/metadata/worknotes.json` and a stray project directory with
/// it; and `is_valid_machine_name` allows only alphanumerics, `-` and `_`,
/// which is what keeps a path segment from walking out of the projects
/// directory.
fn check_project(state: &AppState, machine_name: &str) -> Result<(), Response> {
    if !storage::is_valid_machine_name(machine_name) {
        return Err((StatusCode::BAD_REQUEST, "invalid project name").into_response());
    }
    storage::read_project(&state.projects_dir, machine_name)
        .map(|_| ())
        .map_err(|status| status.into_response())
}

pub async fn worknotes_get(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
) -> Response {
    if let Err(response) = check_project(&state, &machine_name) {
        return response;
    }
    match worknotes::read(&state, &machine_name) {
        Ok(db) => Json(db).into_response(),
        Err(e) => fail(e),
    }
}

pub async fn worknotes_post(
    State(state): State<AppState>,
    Path(machine_name): Path<String>,
    Json(payload): Json<NewWorkItem>,
) -> Response {
    if let Err(response) = check_project(&state, &machine_name) {
        return response;
    }

    let created = worknotes::with_worknotes(&state, &machine_name, |db| {
        let mut created = worknotes::add(db, vec![payload], Actor::human())?;
        Ok((created.remove(0), true))
    });

    match created {
        Ok(item) => (StatusCode::CREATED, Json(item)).into_response(),
        Err(e) => fail(e),
    }
}

pub async fn worknote_patch(
    State(state): State<AppState>,
    Path((machine_name, id)): Path<(String, String)>,
    Json(payload): Json<WorkItemPatch>,
) -> Response {
    if let Err(response) = check_project(&state, &machine_name) {
        return response;
    }

    let patched = worknotes::with_worknotes(&state, &machine_name, |db| {
        let item = worknotes::patch(db, &id, payload, Actor::human())?;
        Ok((item, true))
    });

    match patched {
        Ok(item) => Json(item).into_response(),
        Err(e) => fail(e),
    }
}

pub async fn worknote_reply_post(
    State(state): State<AppState>,
    Path((machine_name, id)): Path<(String, String)>,
    Json(payload): Json<ReplyRequest>,
) -> Response {
    if let Err(response) = check_project(&state, &machine_name) {
        return response;
    }

    let replied = worknotes::with_worknotes(&state, &machine_name, |db| {
        let item = worknotes::append_reply(db, &id, Actor::human(), &payload.text)?;
        Ok((item, true))
    });

    match replied {
        Ok(item) => Json(item).into_response(),
        Err(e) => fail(e),
    }
}

/// Delete an item, returning it.
///
/// The response body is the whole item, because nothing else keeps a copy:
/// there is no history here, so the caller's own response is the only way back
/// from a deletion that should not have happened.
pub async fn worknote_delete(
    State(state): State<AppState>,
    Path((machine_name, id)): Path<(String, String)>,
) -> Response {
    if let Err(response) = check_project(&state, &machine_name) {
        return response;
    }

    let removed = worknotes::with_worknotes(&state, &machine_name, |db| {
        let item = worknotes::remove(db, &id)?;
        Ok((item, true))
    });

    match removed {
        Ok(item) => Json(item).into_response(),
        Err(e) => fail(e),
    }
}
