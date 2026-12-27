//! The one way a reshaped structure tree reaches disk.
//!
//! Three callers reshape a tree -- the Codex's whole-tree PUT, its per-operation
//! endpoints, and the MCP structure tools -- and each of them used to validate
//! and write for itself. Each was also documented as the only path, which is
//! what happens when there are three: nothing was wrong, but the next thing a
//! save has to do would have had to be remembered three times.
//!
//! It now has to be remembered once. A structure edit changes which blocks
//! belong to which section -- a heading linked, a section deleted, a subtree
//! re-parented so that every `path_full` beneath it is rewritten -- so the
//! mappings and the back-references on the pages are part of saving a tree, not
//! a separate job to be done later.
//!
//! The order is validate, write, then derive. Deriving last is what makes it
//! safe to have the mapping pass be best-effort: by the time it runs the tree
//! the operator asked for is already on disk, and a failed rebuild leaves stale
//! mappings rather than a lost edit. Stale is recoverable -- the next rebuild
//! corrects it -- and `section_map::rebuild` is a pure function of the pages and
//! the tree, so it has no state of its own to be caught half-way through.

use std::path::PathBuf;

use crate::routes::projects::models::{Project, StructureDb};
use crate::routes::projects::section_map::{self, MapReport};
use crate::routes::projects::storage;
use crate::routes::projects::structure_validate::{self, StructureProblem};

/// What a save came to.
pub enum Commit {
    /// The tree breaks an invariant, and nothing was written. A tree whose
    /// addresses would resolve to the wrong section is refused outright rather
    /// than written for a later reader to discover.
    Refused { problems: Vec<StructureProblem> },
    /// The tree was acceptable and could not be written. A separate variant
    /// from `Refused` because it says nothing about the operator's tree and
    /// has no section to point at: retrying is the answer, not editing.
    Failed { error: String },
    /// The tree was acceptable. `saved` is false when the caller asked for a
    /// preview, or when the operation changed nothing -- rewriting the file to
    /// the bytes it already holds would put a lie in its mtime.
    Saved {
        problems: Vec<StructureProblem>,
        saved: bool,
        /// What the mapping pass did, where it ran. `None` when the tree was
        /// not written, or when the project holds no mappings to keep.
        map: Option<MapReport>,
    },
}

impl Commit {
    /// The problems that stopped a save, in the one-line-per-section form every
    /// caller reports them in.
    pub fn blocking(problems: &[StructureProblem]) -> Vec<String> {
        problems
            .iter()
            .filter(|p| p.kind.blocks_save())
            .map(|p| format!("{} {}", p.path_full, p.message))
            .collect()
    }
}

/// Validate a tree, write it, and bring the mappings into line with it.
///
/// `write` is false for a preview: validation still runs, so a preview reports
/// an edit that could not be saved rather than promising one.
///
/// `changed` lets a caller that already knows its operation did nothing skip
/// the write. A caller holding only a tree -- the whole-tree PUT -- passes
/// true and lets the file comparison decide.
pub fn commit(
    projects_dir: &PathBuf,
    machine_name: &str,
    project: &Project,
    db: &StructureDb,
    write: bool,
    changed: bool,
) -> Commit {
    let problems = structure_validate::validate(db, project);
    if !structure_validate::may_save(&problems) {
        return Commit::Refused { problems };
    }

    if !write || !changed {
        return Commit::Saved {
            problems,
            saved: false,
            map: None,
        };
    }

    let path = storage::structuredb_path(projects_dir, machine_name);
    // What the tree said before this save, for the signature below. Read before
    // the write, since the write is what replaces it.
    let previous = storage::try_load_structure_db(&path).unwrap_or_default();
    if let Err(e) = storage::save_structure_db_atomic(&path, db) {
        return Commit::Failed {
            error: format!("could not save {}: {e}", path.display()),
        };
    }

    // Three questions, and the pass runs when any of them says so.
    //
    // **Did anything a mapping is derived from move?** Most structure saves
    // change a title, a code, a designation -- a sweep over forty sections
    // that cannot change which block belongs to which section. The signature
    // is what tells the two apart, and a save that fails it costs nothing
    // beyond reading the tree twice.
    //
    // **Does the tree ask for mappings it has not got?** Asked of the tree and
    // not of `sections/mappings/`: the mappings are what this pass creates, so
    // a guard that waited for one to exist waited forever, which was the
    // bootstrap gap this replaces. It is also the repair: a book whose derived
    // side was deleted gets it back on the next save.
    //
    // **Do mappings exist that the tree no longer asks for?** Deleting the last
    // section leaves a tree with nothing to map, a folder of files about
    // sections that have gone, and pages still citing them. Pruning those is
    // the pass's other half, and it has to run precisely when the first
    // question says there is nothing to do.
    let structured = section_map::is_structured(db);
    let mapped = section_map::has_mappings(projects_dir, machine_name);
    let moved = section_map::tree_signature(&previous) != section_map::tree_signature(db);
    let to_derive = structured && !mapped;
    let to_redo = moved && (structured || mapped);
    let map = if to_derive || to_redo {
        match section_map::rebuild(projects_dir, machine_name) {
            Ok(report) => Some(report),
            Err(e) => {
                eprintln!("section map: {e}");
                None
            }
        }
    } else {
        None
    };

    Commit::Saved {
        problems,
        saved: true,
        map,
    }
}

#[cfg(test)]
mod tests;
