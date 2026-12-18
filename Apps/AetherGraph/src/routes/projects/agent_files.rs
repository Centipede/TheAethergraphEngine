//! The agent's own corner of the projects directory.
//!
//! AetherGraph is run beside an agent that has the same disk: the server reads
//! `projects/<machine>/` and so does the agent, from the same folder. Working
//! that way, the two of them settled on three files of their own, none of which
//! the server has ever known about:
//!
//! * `projects/CLAUDE.md` — what holds for every book here. Read first.
//! * `projects/<machine>/agent/NOTES.md` — what was learned about one book.
//! * `projects/<machine>/agent/tools/` — scripts worth keeping for next time.
//!
//! This module is the UI's way in to them: the person can read what the agent
//! wrote about their book, and correct it. See
//! `Documentation/Planning/AgentFiles.md`.
//!
//! # Why these are not work items
//!
//! A work item is a post-it, thrown away once the page it names is dealt with.
//! These notes are the opposite: they are the standing brief, and the agent
//! rereads them at the start of every session. So they stay as Markdown the
//! agent can open with no tooling, exactly where it already puts them, and this
//! module never reformats or re-owns them.
//!
//! # Two writers, no lock
//!
//! The agent edits `NOTES.md` with its own file tools, which this process knows
//! nothing about -- a mutex here would guard one of the two writers. Instead a
//! write carries the modification time the editor was opened on, and a file
//! that has moved on since refuses the write ([`AgentError::Conflict`]); the
//! page then offers to reload. A save is still a temp file plus a rename, so a
//! reader -- agent or browser -- never sees half a file.

use std::fs;
use std::path::{Component, Path, PathBuf};

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::state::AppState;

// ── LIMITS ───────────────────────────────────────────────────────────────────

/// The largest note this API will accept or hand out.
///
/// Generous for prose -- a long `NOTES.md` is a few tens of kilobytes -- and
/// small enough that a file which has grown into a data dump is reported rather
/// than loaded into a textarea that would choke on it.
pub const MAX_NOTE_BYTES: u64 = 1024 * 1024;

/// The largest tool file the viewer will fetch. Scripts are small; anything
/// over this is listed, with its size, and left on disk.
pub const MAX_TOOL_BYTES: u64 = 256 * 1024;

/// How deep `agent/tools/` is walked. Two levels of grouping is as much
/// structure as a scratch folder of scripts ever grows.
const MAX_TOOL_DEPTH: usize = 3;

/// How many tool files are listed before the listing says "and more".
const MAX_TOOL_FILES: usize = 200;

// ── ERRORS ───────────────────────────────────────────────────────────────────

/// Why a read or a write of an agent file did not happen.
///
/// Shaped like [`crate::routes::projects::worknotes::WorkError`], with
/// `Conflict` added: that is the case this module exists to handle well, and
/// the message is written for whoever is about to lose an edit.
#[derive(Debug)]
pub enum AgentError {
    NotFound(String),
    Invalid(String),
    Conflict(String),
    Io(String),
}

impl AgentError {
    pub fn message(&self) -> &str {
        match self {
            Self::NotFound(m) | Self::Invalid(m) | Self::Conflict(m) | Self::Io(m) => m,
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Invalid(_) => StatusCode::BAD_REQUEST,
            Self::Conflict(_) => StatusCode::CONFLICT,
            Self::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

// ── SHAPES ───────────────────────────────────────────────────────────────────

/// A Markdown file as the editor needs it: its text, and what to send back.
#[derive(Serialize, Debug, Clone)]
pub struct NoteDoc {
    /// Where it lives, relative to the projects directory, so the page can tell
    /// the person which file they are editing.
    pub path: String,
    /// False when nothing is there yet. `text` is then empty and the page
    /// offers to start the file rather than showing an empty document as if it
    /// had been read.
    pub exists: bool,
    pub text: String,
    /// Modification time, RFC 3339 in UTC. Echoed back on save as
    /// `base_modified`; `None` while the file does not exist.
    pub modified: Option<String>,
    pub bytes: u64,
}

/// One file under `agent/tools/`.
#[derive(Serialize, Debug, Clone)]
pub struct ToolFile {
    /// Relative to the tools folder, `/`-separated. This is also what the
    /// viewer sends back to read the file.
    pub path: String,
    pub bytes: u64,
    pub modified: Option<String>,
    /// Whether the viewer may fetch it: see [`MAX_TOOL_BYTES`]. Whether it is
    /// text is only settled when it is read.
    pub readable: bool,
}

/// What is in `agent/tools/`, if anything.
#[derive(Serialize, Debug, Clone)]
pub struct ToolListing {
    /// False when the folder itself is missing, which is the ordinary state of
    /// a project the agent has not written scripts for.
    pub exists: bool,
    pub files: Vec<ToolFile>,
    /// True when the walk hit [`MAX_TOOL_FILES`] or [`MAX_TOOL_DEPTH`], so the
    /// page can say the list is not the whole folder.
    pub truncated: bool,
}

/// A tool file's contents.
#[derive(Serialize, Debug, Clone)]
pub struct ToolDoc {
    pub path: String,
    pub text: String,
    pub bytes: u64,
    pub modified: Option<String>,
}

/// A save: the new text, and the file as the editor last saw it.
#[derive(Deserialize, Debug, Clone)]
pub struct NoteSave {
    pub text: String,
    /// The `modified` from the GET this edit started from. `None` means "there
    /// was no file"; a file that exists by now is therefore a conflict too,
    /// which is what stops two first saves from losing one of them.
    #[serde(default)]
    pub base_modified: Option<String>,
    /// The `bytes` from the same GET, checked alongside the time.
    ///
    /// Modification times here are truncated to the second, so an agent writing
    /// within the same second as the page's read would slip past a time-only
    /// check; a rewrite that also leaves the length unchanged is rarer still.
    /// Optional so a caller that does not send it still gets the time check.
    #[serde(default)]
    pub base_bytes: Option<u64>,
}

// ── PATHS ────────────────────────────────────────────────────────────────────

/// `projects/CLAUDE.md`: the brief that holds for every book on this machine.
pub fn shared_notes_path(projects_dir: &Path) -> PathBuf {
    projects_dir.join("CLAUDE.md")
}

/// `projects/<machine>/agent/`.
pub fn agent_dir(projects_dir: &Path, machine_name: &str) -> PathBuf {
    projects_dir.join(machine_name).join("agent")
}

/// `projects/<machine>/agent/NOTES.md`.
pub fn project_notes_path(projects_dir: &Path, machine_name: &str) -> PathBuf {
    agent_dir(projects_dir, machine_name).join("NOTES.md")
}

/// `projects/<machine>/agent/tools/`.
pub fn tools_dir(projects_dir: &Path, machine_name: &str) -> PathBuf {
    agent_dir(projects_dir, machine_name).join("tools")
}

/// How a path under the projects directory is shown to the person.
///
/// The absolute path is the server's business and differs between machines;
/// what the page needs is the name the agent would use.
fn display_path(projects_dir: &Path, path: &Path) -> String {
    path.strip_prefix(projects_dir)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

// ── TIME ─────────────────────────────────────────────────────────────────────

/// A file's modification time as RFC 3339 in UTC, to the second.
///
/// Same shape and the same reasoning as
/// [`crate::routes::projects::worknotes::now_rfc3339`]: it is compared as a
/// string, so every timestamp here is truncated the same way. Truncation is
/// also what makes the comparison stable across filesystems that store a
/// coarser time than they report.
fn modified_at(meta: &fs::Metadata) -> Option<String> {
    let stamp: OffsetDateTime = meta.modified().ok()?.into();
    stamp.replace_nanosecond(0).ok()?.format(&Rfc3339).ok()
}

// ── READING ──────────────────────────────────────────────────────────────────

/// Read a Markdown file for the editor.
///
/// A missing file is not an error: that is the ordinary state of a project the
/// agent has not taken notes on, and the page says so. A file that is there but
/// unreadable is an error, for the reason
/// [`crate::routes::projects::worknotes::try_load`] gives -- showing an empty
/// document for a file that is merely unreadable invites a save that would
/// destroy it.
pub fn read_note(projects_dir: &Path, path: &Path) -> Result<NoteDoc, AgentError> {
    let shown = display_path(projects_dir, path);

    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(NoteDoc {
                path: shown,
                exists: false,
                text: String::new(),
                modified: None,
                bytes: 0,
            })
        }
        Err(e) => return Err(AgentError::Io(format!("could not read {shown}: {e}"))),
    };

    if !meta.is_file() {
        return Err(AgentError::Invalid(format!(
            "{shown} is not a file. The notes have to be a Markdown file for this page to \
             show them."
        )));
    }

    if meta.len() > MAX_NOTE_BYTES {
        return Err(AgentError::Invalid(format!(
            "{shown} is {} bytes, over the {MAX_NOTE_BYTES} this editor will load. It needs \
             looking at by hand.",
            meta.len()
        )));
    }

    let text = fs::read_to_string(path).map_err(|e| {
        AgentError::Io(format!(
            "could not read {shown}: {e}. If it is not UTF-8 text, this page cannot edit it."
        ))
    })?;

    Ok(NoteDoc {
        path: shown,
        exists: true,
        modified: modified_at(&meta),
        bytes: meta.len(),
        text,
    })
}

/// List `agent/tools/`, deepest-first within each folder, by path.
///
/// Bounded on purpose: this is a folder the agent writes into unsupervised, and
/// the page is a convenience, not a file manager. Symlinks are listed as files
/// but never followed, so a link into the home directory cannot turn the
/// listing into a tour of the disk.
pub fn list_tools(dir: &Path) -> Result<ToolListing, AgentError> {
    let mut listing = ToolListing {
        exists: dir.is_dir(),
        files: Vec::new(),
        truncated: false,
    };

    if !listing.exists {
        return Ok(listing);
    }

    walk_tools(dir, dir, 1, &mut listing)?;
    listing.files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(listing)
}

fn walk_tools(
    root: &Path,
    dir: &Path,
    depth: usize,
    listing: &mut ToolListing,
) -> Result<(), AgentError> {
    let entries = fs::read_dir(dir)
        .map_err(|e| AgentError::Io(format!("could not read {}: {e}", dir.display())))?;

    for entry in entries {
        let entry =
            entry.map_err(|e| AgentError::Io(format!("could not read {}: {e}", dir.display())))?;

        if listing.files.len() >= MAX_TOOL_FILES {
            listing.truncated = true;
            return Ok(());
        }

        let path = entry.path();
        // `symlink_metadata`, not `metadata`: a link is described as the link
        // it is, and a link to a directory is never descended into.
        let Ok(meta) = entry.path().symlink_metadata() else {
            continue;
        };

        if meta.is_dir() {
            if depth >= MAX_TOOL_DEPTH {
                listing.truncated = true;
                continue;
            }
            walk_tools(root, &path, depth + 1, listing)?;
            continue;
        }

        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");

        listing.files.push(ToolFile {
            path: relative,
            bytes: meta.len(),
            modified: modified_at(&meta),
            readable: !meta.file_type().is_symlink() && meta.len() <= MAX_TOOL_BYTES,
        });
    }

    Ok(())
}

/// Resolve a path the browser asked for against the tools folder.
///
/// Two checks, because either alone can be fooled. The components are vetted
/// first -- no `..`, no absolute path, no root -- which settles the string; then
/// both ends are canonicalised and compared, which settles symlinks, including
/// one planted inside the folder by something other than this server.
fn resolve_tool(dir: &Path, relative: &str) -> Result<PathBuf, AgentError> {
    let refused = || {
        AgentError::Invalid(format!(
            "'{relative}' is not a path inside the tools folder."
        ))
    };

    if relative.trim().is_empty() {
        return Err(refused());
    }

    let candidate = Path::new(relative);
    for component in candidate.components() {
        match component {
            Component::Normal(_) => {}
            _ => return Err(refused()),
        }
    }

    let full = dir.join(candidate);

    let real_dir = fs::canonicalize(dir)
        .map_err(|_| AgentError::NotFound("there is no tools folder on this project.".into()))?;
    let real_file = fs::canonicalize(&full)
        .map_err(|_| AgentError::NotFound(format!("there is no '{relative}' in the tools folder.")))?;

    if !real_file.starts_with(&real_dir) {
        return Err(refused());
    }

    Ok(real_file)
}

/// Read one file out of `agent/tools/` for the viewer.
pub fn read_tool(dir: &Path, relative: &str) -> Result<ToolDoc, AgentError> {
    let path = resolve_tool(dir, relative)?;

    let meta = fs::metadata(&path)
        .map_err(|e| AgentError::Io(format!("could not read '{relative}': {e}")))?;

    if !meta.is_file() {
        return Err(AgentError::Invalid(format!("'{relative}' is not a file.")));
    }

    if meta.len() > MAX_TOOL_BYTES {
        return Err(AgentError::Invalid(format!(
            "'{relative}' is {} bytes, over the {MAX_TOOL_BYTES} this page will show. It is \
             still there on disk for the agent.",
            meta.len()
        )));
    }

    let text = fs::read_to_string(&path).map_err(|_| {
        AgentError::Invalid(format!(
            "'{relative}' is not UTF-8 text, so there is nothing to show. It is still there on \
             disk for the agent."
        ))
    })?;

    Ok(ToolDoc {
        path: relative.to_string(),
        bytes: meta.len(),
        modified: modified_at(&meta),
        text,
    })
}

// ── WRITING ──────────────────────────────────────────────────────────────────

/// Save a Markdown file, unless somebody else has written it since.
///
/// The returned document is the file as it now stands, including its new
/// modification time, so the editor can go on from there without a second
/// fetch. On a conflict nothing is written and the error says what happened:
/// the agent writing `NOTES.md` while the person has it open is expected, not
/// exceptional.
pub fn write_note(
    projects_dir: &Path,
    path: &Path,
    save: &NoteSave,
) -> Result<NoteDoc, AgentError> {
    let shown = display_path(projects_dir, path);

    if save.text.len() as u64 > MAX_NOTE_BYTES {
        return Err(AgentError::Invalid(format!(
            "that is {} bytes, over the {MAX_NOTE_BYTES} this editor will save.",
            save.text.len()
        )));
    }

    let current = read_note(projects_dir, path)?;

    let size_moved = save
        .base_bytes
        .is_some_and(|bytes| current.exists && bytes != current.bytes);

    if current.modified != save.base_modified || size_moved {
        return Err(AgentError::Conflict(match (current.exists, &save.base_modified) {
            (true, None) => format!(
                "{shown} has been written since this page was opened -- probably by the agent. \
                 Reload to see it; your text is still in the editor."
            ),
            (false, Some(_)) => format!(
                "{shown} is gone -- it was deleted since this page was opened. Reload, and save \
                 again to write it afresh."
            ),
            _ => format!(
                "{shown} has changed since this page was opened -- probably the agent wrote it. \
                 Reload to see it; your text is still in the editor."
            ),
        }));
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| AgentError::Io(format!("could not create {}: {e}", parent.display())))?;
    }

    // Same temp-file-plus-rename as the JSON stores: a rename within a
    // directory is atomic, so the agent reading `NOTES.md` at the wrong moment
    // sees the old file or the new one, never a half-written one.
    let tmp = path.with_extension("md.tmp");
    fs::write(&tmp, &save.text)
        .map_err(|e| AgentError::Io(format!("could not write {}: {e}", tmp.display())))?;
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(AgentError::Io(format!(
            "could not replace {}: {e}",
            path.display()
        )));
    }

    read_note(projects_dir, path)
}

// ── STATE HELPERS ────────────────────────────────────────────────────────────

/// Everything the project's Agent page shows, in one answer.
///
/// One request rather than two, because the page is useless with half of it and
/// both halves come off the same folder.
#[derive(Serialize, Debug, Clone)]
pub struct AgentOverview {
    /// The folder itself, so the page can distinguish "no notes yet" from "no
    /// agent has ever worked here".
    pub folder: String,
    pub folder_exists: bool,
    pub notes: NoteDoc,
    pub tools: ToolListing,
}

pub fn read_overview(state: &AppState, machine_name: &str) -> Result<AgentOverview, AgentError> {
    let dir = agent_dir(&state.projects_dir, machine_name);
    Ok(AgentOverview {
        folder: display_path(&state.projects_dir, &dir),
        folder_exists: dir.is_dir(),
        notes: read_note(
            &state.projects_dir,
            &project_notes_path(&state.projects_dir, machine_name),
        )?,
        tools: list_tools(&tools_dir(&state.projects_dir, machine_name))?,
    })
}

#[cfg(test)]
mod tests;
