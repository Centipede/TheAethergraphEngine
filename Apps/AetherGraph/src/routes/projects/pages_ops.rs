//! Writing the page database, and the two syncs that must follow it.
//!
//! The page database owns the book's page-level facts: which scans there are, in
//! what order, under what printed names, with what crop, processing settings and
//! hints. Two derived things are keyed off those facts -- the structure
//! database, which cites a headline by printed page name, and the section
//! mappings, which take their order from the page order -- so a write here is
//! not finished when the file is saved.
//!
//! Both syncs were spelled out at each call site, which is why this module
//! exists: there were two copies of the pair before the MCP hint tools wanted a
//! third, and a pair copied three times is a pair that will eventually be copied
//! incompletely. [`save_and_sync`] is the one name for "the page database
//! changed", and every path that changes it goes through here.
//!
//! The syncs run once for a write, however many pages that write touched:
//! `sync_page_db_change` is given both snapshots and works out the renames
//! itself, and `sync_book` re-derives the whole book's mappings because a
//! mapping is cut from the book's stream and cannot honestly be rebuilt in part.
//! Calling either per page would be both wrong and slower.

use std::path::PathBuf;

use crate::routes::projects::models::PageDb;
use crate::routes::projects::{section_map, storage, structure_sync};

/// Save the page database and bring the structure database and the mappings
/// back in step with it.
///
/// `previous` must be the database as it stood before this change: the
/// structure database is keyed by printed page name, and pairing the two
/// snapshots on `Page.scan` is the only way to tell which page became which.
/// Read it before the new one is built, not after.
///
/// The syncs run only when the save succeeded -- there is nothing to reconcile
/// against a file that was not written -- and they log rather than fail, so a
/// mapping problem cannot turn a saved change into an error. Returns whatever
/// the save returned.
pub fn save_and_sync(
    projects_dir: &PathBuf,
    machine_name: &str,
    previous: &PageDb,
    new: &PageDb,
) -> std::io::Result<()> {
    let path = storage::pagedb_path(projects_dir, machine_name);
    storage::save_page_db(&path, new)?;
    sync(projects_dir, machine_name, previous, new);
    Ok(())
}

/// The syncs alone, for a caller that has already written the file itself.
///
/// `post_remove_images` reindexes and saves through its own path; it still owes
/// the same two calls, and this is them under the name the rest of the project
/// uses.
pub fn sync(projects_dir: &PathBuf, machine_name: &str, previous: &PageDb, new: &PageDb) {
    structure_sync::sync_page_db_change(projects_dir, machine_name, previous, new);
    section_map::sync_book(projects_dir, machine_name);
}
