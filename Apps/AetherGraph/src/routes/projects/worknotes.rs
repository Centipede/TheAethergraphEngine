//! Work items: the AI↔human handover on a book, a page or a section.
//!
//! Stored one file per project, at `metadata/worknotes.json`, created on first
//! write -- a project with no work items has no file, which is the ordinary
//! state of most projects. See `Documentation/Planning/WorkItems.md` for the
//! vocabulary and the reasoning behind it.
//!
//! # Everything that writes goes through [`with_worknotes`]
//!
//! It takes [`AppState::worknotes_lock`], loads, hands the database to a
//! closure, and saves only if the closure says something changed. The REST
//! handlers and the MCP tools both call it, so there is no second path to the
//! file and nowhere that could forget the lock. Reads do not need it: a save is
//! a rename, so a reader sees either the whole old file or the whole new one.
//!
//! # These are post-it notes
//!
//! No history, no revision counter, no undo, and a delete leaves nothing
//! behind. Deliberate: a work item is expected to live for days and be thrown
//! away once the page it is about has been dealt with. The one concession to
//! care is that loading is fallible -- see [`try_load`].

use std::fs;
use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;

use crate::routes::projects::models::{
    Actor, Audience, WorkItem, WorkItemKind, WorkNotes, WorkReply, WorkScope, WorkStatus,
    WorkTarget, Worker, WORK_NOTES_VERSION,
};
use crate::state::AppState;

// ── ERRORS ───────────────────────────────────────────────────────────────────

/// Why a work-item operation did not happen.
///
/// Three cases rather than one string, because the two callers need to tell
/// them apart: HTTP wants 404 against 400, and MCP wants `resource_not_found`
/// against `invalid_params`. Every message is written to be read by whoever hit
/// it -- an agent as often as a person -- so it says what to do next.
#[derive(Debug)]
pub enum WorkError {
    NotFound(String),
    Invalid(String),
    Io(String),
}

impl WorkError {
    pub fn message(&self) -> &str {
        match self {
            Self::NotFound(m) | Self::Invalid(m) | Self::Io(m) => m,
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Invalid(_) => StatusCode::BAD_REQUEST,
            Self::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

// ── INPUT SHAPES ─────────────────────────────────────────────────────────────

/// A work item as somebody asks for it, before it has an id or a timestamp.
#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct NewWorkItem {
    pub kind: WorkItemKind,
    pub target: WorkTarget,
    pub title: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub excerpt: Option<String>,
    #[serde(default)]
    pub audience: Option<Audience>,
}

/// The fields of a work item that may be changed afterwards.
///
/// Absent means "leave this alone", which is what keeps a caller that knows
/// about one field from clearing the ones it has never heard of. An empty
/// string in `body` or `excerpt` clears that field.
#[derive(Deserialize, Default, Clone, Debug)]
pub struct WorkItemPatch {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub excerpt: Option<String>,
    #[serde(default)]
    pub target: Option<WorkTarget>,
    #[serde(default)]
    pub audience: Option<Audience>,
    #[serde(default)]
    pub status: Option<WorkStatus>,
}

// ── STORAGE ──────────────────────────────────────────────────────────────────

/// Path of a project's work items.
///
/// Mirrored by [`crate::state::AppState::project_worknotes_path`]; this free
/// function exists for the code paths that hold only a `projects_dir`.
pub fn worknotes_path(projects_dir: &Path, machine_name: &str) -> PathBuf {
    projects_dir
        .join(machine_name)
        .join("metadata")
        .join("worknotes.json")
}

/// Read a project's work items.
///
/// A missing file yields an empty database: that is the legitimate state of a
/// project nobody has left a note on. Anything else -- an I/O error, or JSON
/// that will not parse -- is an error, for the same reason
/// [`crate::routes::projects::storage::try_load_structure_db`] is fallible:
/// treating an unreadable file as empty would show the user no work items for a
/// file that is merely damaged, and the next write would make that permanent.
pub fn try_load(path: &Path) -> Result<WorkNotes, WorkError> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(WorkNotes::default()),
        Err(e) => {
            return Err(WorkError::Io(format!(
                "could not read {}: {e}",
                path.display()
            )))
        }
    };
    serde_json::from_str(&raw).map_err(|e| {
        WorkError::Io(format!(
            "could not parse {}: {e}. Nothing was changed; the file needs looking at by \
             hand before work items can be used on this project.",
            path.display()
        ))
    })
}

/// Write the work items so a crash cannot leave a half-written file.
///
/// Same temp-file-plus-rename as
/// [`crate::routes::projects::storage::save_structure_db_atomic`]: `rename`
/// within a directory is atomic, so a reader sees either the old file or the
/// new one, and a reader therefore needs no lock.
pub fn save_atomic(path: &Path, db: &WorkNotes) -> Result<(), WorkError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| WorkError::Io(format!("could not create {}: {e}", parent.display())))?;
    }
    let json = serde_json::to_string_pretty(db)
        .map_err(|e| WorkError::Io(format!("could not serialise work items: {e}")))?;

    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json)
        .map_err(|e| WorkError::Io(format!("could not write {}: {e}", tmp.display())))?;
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(WorkError::Io(format!(
                "could not replace {}: {e}",
                path.display()
            )))
        }
    }
}

/// A project's work items, as they stand.
pub fn read(state: &AppState, machine_name: &str) -> Result<WorkNotes, WorkError> {
    try_load(&state.project_worknotes_path(machine_name))
}

/// Load, change and save a project's work items under the write lock.
///
/// The closure returns what the caller wants back and whether anything
/// changed; a database nobody changed is not rewritten. Every `?` inside the
/// closure leaves the file exactly as it was, so a refused call costs nothing.
pub fn with_worknotes<T>(
    state: &AppState,
    machine_name: &str,
    edit: impl FnOnce(&mut WorkNotes) -> Result<(T, bool), WorkError>,
) -> Result<T, WorkError> {
    let path = state.project_worknotes_path(machine_name);

    let _guard = state
        .worknotes_lock
        .lock()
        .map_err(|_| WorkError::Io("work-item lock poisoned".to_string()))?;

    let mut db = try_load(&path)?;
    let (out, changed) = edit(&mut db)?;

    if changed {
        // An older file that predates a shape change is brought up to date the
        // moment it is written, so version only ever moves forwards.
        db.version = WORK_NOTES_VERSION;
        save_atomic(&path, &db)?;
    }

    Ok(out)
}

// ── TIME ─────────────────────────────────────────────────────────────────────

/// Now, as RFC 3339 in UTC, to the second.
///
/// UTC rather than local time: these timestamps are compared and sorted, and
/// the machine's offset is nobody's business. The UI formats them for reading.
///
/// The fraction is dropped so every timestamp in the file has the same shape,
/// which keeps a plain string comparison a correct ordering and keeps the file
/// readable. A second is far finer than anything here needs: the point of
/// these is "this morning" against "last Tuesday".
pub fn now_rfc3339() -> String {
    time::OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .unwrap_or_else(|_| time::OffsetDateTime::now_utc())
        .format(&Rfc3339)
        .unwrap_or_else(|_| String::from("1970-01-01T00:00:00Z"))
}

// ── VALIDATION ───────────────────────────────────────────────────────────────

fn trimmed(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn kind_names() -> String {
    WorkItemKind::ALL
        .iter()
        .map(|k| k.json_name())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Check one proposed item, and tidy what it says.
///
/// Returns the item as it will be stored: title and ids trimmed, blank body and
/// excerpt turned into absence, duplicate ids dropped. The rules it enforces
/// are the ones the UI also enforces, but they live here because an MCP client
/// is not the UI.
///
/// Note what is *not* checked: whether the page exists, and whether the element
/// ids are on it. Ids go stale by design -- a merge or a rescan renumbers them
/// -- so a stale id is never an error anywhere in this feature.
pub fn validate(mut item: NewWorkItem) -> Result<NewWorkItem, WorkError> {
    item.title = item.title.trim().to_string();
    if item.title.is_empty() {
        return Err(WorkError::Invalid(format!(
            "A work item needs a title: one short line naming what has to be done. The \
             detail goes in `body`. (kind {})",
            item.kind.json_name()
        )));
    }

    item.body = trimmed(item.body);
    item.excerpt = trimmed(item.excerpt);

    let scope = item.target.scope;
    if !item.kind.allows_scope(scope) {
        return Err(WorkError::Invalid(format!(
            "A `{}` work item is about one page, so it needs scope \"page\" and a page, \
             not scope \"{}\". Only `message` and `note` make sense away from a page. \
             The kinds are: {}.",
            item.kind.json_name(),
            scope.json_name(),
            kind_names()
        )));
    }

    item.target.page = trimmed(item.target.page.clone());
    item.target.section = trimmed(item.target.section.clone());

    match scope {
        WorkScope::Page if item.target.page.is_none() => {
            return Err(WorkError::Invalid(
                "A page-scoped work item needs `page`: the scan stem, such as \
                 \"side-011\", not the printed page name. Call list_pages for the mapping."
                    .to_string(),
            ))
        }
        WorkScope::Section if item.target.section.is_none() => {
            return Err(WorkError::Invalid(
                "A section-scoped work item needs `section`: the section's path_id from \
                 the structure database."
                    .to_string(),
            ))
        }
        WorkScope::Book if item.target.page.is_some() || item.target.section.is_some() => {
            return Err(WorkError::Invalid(
                "A book-scoped work item names no page and no section. Use scope \"page\" \
                 if this is about one page."
                    .to_string(),
            ))
        }
        _ => {}
    }

    // Trim, drop blanks, and keep the first of any repeat: the order is the
    // order the caller listed them in, which is usually document order.
    let mut ids: Vec<String> = Vec::new();
    for id in item.target.element_ids.drain(..) {
        let id = id.trim().to_string();
        if id.is_empty() || ids.contains(&id) {
            continue;
        }
        ids.push(id);
    }
    item.target.element_ids = ids;

    if item.kind.requires_element_ids() && item.target.element_ids.is_empty() {
        return Err(WorkError::Invalid(format!(
            "A `{}` work item has to say which elements it is about: pass the carea, \
             block, line or word ids in `target.element_ids`. They come from get_page \
             (with include_lines or include_words for the smaller ones).",
            item.kind.json_name()
        )));
    }

    if scope != WorkScope::Page && !item.target.element_ids.is_empty() {
        return Err(WorkError::Invalid(
            "Element ids belong to a page, so an item carrying them needs scope \"page\" \
             and the page they are on."
                .to_string(),
        ));
    }

    Ok(item)
}

// ── MUTATIONS ────────────────────────────────────────────────────────────────

fn position_of(db: &WorkNotes, id: &str) -> Result<usize, WorkError> {
    db.items
        .iter()
        .position(|item| item.id == id)
        .ok_or_else(|| {
            WorkError::NotFound(format!(
                "No work item '{id}' in this project. Ids look like `wi-11`; \
                 list_work_items gives the ones that exist. An item somebody has deleted \
                 does not come back."
            ))
        })
}

/// Add items, or add none at all.
///
/// Every item is validated before any is appended, so one bad entry in a batch
/// of forty leaves the file untouched and the caller free to correct and retry.
/// That matters because filing items is the tail end of a long sweep: a
/// half-written queue is worse than none.
pub fn add(
    db: &mut WorkNotes,
    items: Vec<NewWorkItem>,
    author: Actor,
) -> Result<Vec<WorkItem>, WorkError> {
    if items.is_empty() {
        return Err(WorkError::Invalid(
            "No work items given. Pass at least one.".to_string(),
        ));
    }

    // Which item went wrong matters only when there was more than one; said of
    // a single item it is noise, and this message is read by people as well as
    // by agents.
    let batched = items.len() > 1;
    let checked: Vec<NewWorkItem> = items
        .into_iter()
        .enumerate()
        .map(|(i, item)| {
            validate(item).map_err(|e| match e {
                WorkError::Invalid(m) if batched => WorkError::Invalid(format!(
                    "Item {} of this call was refused, so NOTHING was written: {m}",
                    i + 1
                )),
                other => other,
            })
        })
        .collect::<Result<_, _>>()?;

    let now = now_rfc3339();
    let mut created = Vec::with_capacity(checked.len());

    for item in checked {
        let id = format!("wi-{}", db.next_id);
        db.next_id += 1;

        let stored = WorkItem {
            id,
            kind: item.kind,
            status: WorkStatus::Open,
            target: item.target,
            title: item.title,
            body: item.body,
            excerpt: item.excerpt,
            author: author.clone(),
            audience: item.audience.unwrap_or_default(),
            created_at: now.clone(),
            updated_at: now.clone(),
            closed_at: None,
            closed_by: None,
            replies: vec![],
        };
        db.items.push(stored.clone());
        created.push(stored);
    }

    Ok(created)
}

/// Change the fields a patch names, and only those.
pub fn patch(
    db: &mut WorkNotes,
    id: &str,
    patch: WorkItemPatch,
    actor: Actor,
) -> Result<WorkItem, WorkError> {
    let index = position_of(db, id)?;

    // Validate the proposed shape before anything is assigned, by running the
    // would-be item through the same checks a new one gets. Otherwise a patch
    // could leave a `fix_hocr` item with no ids, which `add` would have refused.
    let current = &db.items[index];
    let proposed = NewWorkItem {
        kind: current.kind,
        target: patch.target.clone().unwrap_or_else(|| current.target.clone()),
        title: patch.title.clone().unwrap_or_else(|| current.title.clone()),
        body: patch.body.clone().or_else(|| current.body.clone()),
        excerpt: patch.excerpt.clone().or_else(|| current.excerpt.clone()),
        audience: Some(patch.audience.unwrap_or(current.audience)),
    };
    let checked = validate(proposed)?;

    let item = &mut db.items[index];
    item.title = checked.title;
    // An empty string is how a caller clears these, which `validate` has
    // already turned into absence.
    if patch.body.is_some() {
        item.body = checked.body;
    }
    if patch.excerpt.is_some() {
        item.excerpt = checked.excerpt;
    }
    if patch.target.is_some() {
        item.target = checked.target;
    }
    if let Some(audience) = patch.audience {
        item.audience = audience;
    }
    if let Some(status) = patch.status {
        apply_status(item, status, actor.by);
    }
    item.updated_at = now_rfc3339();

    Ok(item.clone())
}

/// Open or close an item, recording who did it.
pub fn set_status(
    db: &mut WorkNotes,
    id: &str,
    status: WorkStatus,
    actor: Actor,
) -> Result<WorkItem, WorkError> {
    let index = position_of(db, id)?;
    let item = &mut db.items[index];
    apply_status(item, status, actor.by);
    item.updated_at = now_rfc3339();
    Ok(item.clone())
}

/// Both sides may close an item, so who did it is always on the record: an
/// agent closing the user's note has to be visible, not silent.
fn apply_status(item: &mut WorkItem, status: WorkStatus, by: Worker) {
    item.status = status;
    match status {
        WorkStatus::Done => {
            item.closed_at = Some(now_rfc3339());
            item.closed_by = Some(by);
        }
        WorkStatus::Open => {
            item.closed_at = None;
            item.closed_by = None;
        }
    }
}

/// Add a line of conversation to an item.
///
/// This is how an `interpret_word` question gets its answer, and how either
/// side adds to an item without rewriting what the other wrote.
pub fn append_reply(
    db: &mut WorkNotes,
    id: &str,
    actor: Actor,
    text: &str,
) -> Result<WorkItem, WorkError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(WorkError::Invalid(
            "A reply needs something in it.".to_string(),
        ));
    }

    let index = position_of(db, id)?;
    let item = &mut db.items[index];
    item.replies.push(WorkReply {
        author: actor,
        at: now_rfc3339(),
        text: text.to_string(),
    });
    item.updated_at = now_rfc3339();
    Ok(item.clone())
}

/// Remove an item and hand it back.
///
/// The whole item is returned because this is the one action here that leaves
/// no trace in the file: the caller's own output is the only copy, and the only
/// way to put back something deleted by mistake.
pub fn remove(db: &mut WorkNotes, id: &str) -> Result<WorkItem, WorkError> {
    let index = position_of(db, id)?;
    Ok(db.items.remove(index))
}

#[cfg(test)]
mod tests;
