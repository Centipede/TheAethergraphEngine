//! The structure invariants, checked in one place.
//!
//! Five of them, all cheap to enforce and to sweep over MCP:
//!
//! 1. Every section carries a `number_code`.
//! 2. A `number_code` is unique among its siblings.
//! 3. A parent organised into flows names one of them in
//!    `subsection_default_flow`.
//! 4. The default flow carries no code; every other flow carries one.
//! 5. No two sections compose the same `path_coded`.
//!
//! Together they make `path_coded` total and unambiguous: every section has
//! one, and no two sections share one. That is what lifts a coded path from a
//! label you print to a thing a reader can type. It does not make it an
//! identifier -- renumbering a book moves codes while `path_full` stays put.
//!
//! The fifth does not follow from the second, which is why it is checked
//! separately and on the *composed* path rather than on the codes going in.
//! Sibling-uniqueness is checked against a section's own siblings, but omitting
//! a tier collapses sections that were never siblings onto the same coded path:
//! a book that restarts its chapter numbering inside each part has perfectly
//! unique codes at every tier, and dropping the part tier still maps two
//! different chapters onto `1`.
//!
//! Because these are prevented rather than reported, an earlier draft's warning
//! about two sibling flows resolving to the same coded path has nothing to warn
//! about: with the default obligatory and codes required, that structure cannot
//! be saved at all. Which is why `put_project_structure` refuses a tree whose
//! addresses would resolve wrongly, instead of writing it and leaving the next
//! reader to discover the damage. The one fault it reports without refusing is
//! a missing code -- see [`ProblemKind::blocks_save`], which is where that line
//! is drawn and why.

use std::collections::HashMap;

use serde::Serialize;

use crate::routes::projects::models::{Project, Section, StructureDb, SubsectionType};
use crate::routes::projects::structure_paths::{self, SectionRow};

/// What is wrong, and where.
///
/// `path_full` locates the offending section; `message` is written for the
/// operator, since it is what the Codex shows and what an MCP tool hands an
/// agent to read back to the user.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct StructureProblem {
    pub path_full: String,
    pub kind: ProblemKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProblemKind {
    /// A section with no `number_code`, where one is required.
    MissingCode,
    /// Two siblings carrying the same `number_code`.
    DuplicateSiblingCode,
    /// Children organised as flows, with no default named.
    NoDefaultFlow,
    /// `subsection_default_flow` names a child that is not there.
    UnknownDefaultFlow,
    /// A default flow carrying a `number_code`, which would stop it being
    /// transparent.
    DefaultFlowHasCode,
    /// `subsection_default_flow` left behind on a parent organised into
    /// sections.
    StaleDefaultFlow,
    /// Two sections composing the same `path_coded`.
    DuplicateCodedPath,
    /// Two siblings sharing a `path_id`, which makes `path_full` ambiguous and
    /// every lookup by it a coin toss.
    DuplicateSiblingPathId,
}

impl ProblemKind {
    /// Whether this problem stops the tree being saved at all.
    ///
    /// All eight are faults and all eight are reported, but only seven of them
    /// make the tree *wrong*. A missing code makes it **incomplete**, which is
    /// the state every book arrives in: nothing carried a `number_code` before
    /// this field existed, so refusing a save until every section has one would
    /// mean a two-hundred-section book could not be worked through a section at
    /// a time -- the operator would have to fix all two hundred before the
    /// first save, with the Codex refusing to record any of the work. So the
    /// missing code is reported and shown, and the save goes through.
    ///
    /// The other seven are different in kind. Each one makes some address
    /// resolve to the wrong section or to two sections, which is the damage no
    /// later pass can see: a duplicate coded path reads as a working citation
    /// and sends a reader to a coin toss. Those the handler refuses, which is
    /// also why the Codex's own tools are built never to produce one -- *Add
    /// flows* assigns the default flow itself rather than saving a parent that
    /// names none.
    pub fn blocks_save(self) -> bool {
        !matches!(self, ProblemKind::MissingCode)
    }
}

/// Whether a tree may be written, given everything [`validate`] found.
pub fn may_save(problems: &[StructureProblem]) -> bool {
    !problems.iter().any(|p| p.kind.blocks_save())
}

/// Check a whole tree. Empty means it may be saved.
///
/// Reports everything it finds rather than stopping at the first: a sweep that
/// numbered most of a book and missed four sections should say which four, not
/// make the operator fix and re-run four times.
pub fn validate(db: &StructureDb, project: &Project) -> Vec<StructureProblem> {
    let mut problems = Vec::new();

    check_level(&db.sections, None, "", &mut problems);

    // Every section the sibling-local pass has already faulted. A coded-path
    // collision that follows from one of those is a consequence, not a second
    // defect: two siblings sharing a code of course compose the same path, and
    // the operator should be sent to the cause rather than to both.
    let already_faulted: std::collections::HashSet<String> =
        problems.iter().map(|p| p.path_full.clone()).collect();

    // The fifth invariant, which is about the composed paths and so needs the
    // whole tree walked before it can be checked at all.
    let rows = structure_paths::walk(db, project);
    let mut by_coded: HashMap<&str, Vec<&SectionRow>> = HashMap::new();
    for row in &rows {
        // A node that added no segment of its own inherited its parent's path
        // whole, so it shares one by construction: that is what makes a default
        // flow transparent and an omitted tier omitted. Nothing to collide.
        if !row.contributes_code {
            continue;
        }
        by_coded.entry(row.path_coded.as_str()).or_default().push(row);
    }
    for (coded, sharers) in by_coded {
        if sharers.len() < 2 || coded.is_empty() {
            continue;
        }
        if sharers
            .iter()
            .any(|row| already_faulted.contains(&row.path_full))
        {
            continue;
        }
        let mut paths: Vec<&str> = sharers.iter().map(|r| r.path_full.as_str()).collect();
        paths.sort_unstable();
        for row in &sharers {
            problems.push(StructureProblem {
                path_full: row.path_full.clone(),
                kind: ProblemKind::DuplicateCodedPath,
                message: format!(
                    "composes the coded path '{coded}', which {} also composes. \
                     Codes are unique among siblings here, so the collision comes from a \
                     tier left out of the coded path: give the sections different codes, \
                     or put the omitted tier back.",
                    paths
                        .iter()
                        .filter(|p| **p != row.path_full)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            });
        }
    }

    problems.sort_by(|a, b| a.path_full.cmp(&b.path_full));
    problems
}

/// The four sibling-local invariants, for one set of children and recursively
/// for theirs.
fn check_level(
    sections: &[Section],
    parent: Option<&Section>,
    parent_path_full: &str,
    problems: &mut Vec<StructureProblem>,
) {
    let path_of = |section: &Section| -> String {
        if parent_path_full.is_empty() {
            section.path_id.clone()
        } else {
            format!("{parent_path_full}.{}", section.path_id)
        }
    };

    // Invariant 3 and 4's preconditions: what this parent declared about its
    // children, checked against the children that are actually there.
    if let Some(parent) = parent {
        let parent_path = parent_path_full.to_string();
        match parent.subsection_type {
            SubsectionType::Flows if !sections.is_empty() => {
                match parent.subsection_default_flow.as_deref() {
                    None => problems.push(StructureProblem {
                        path_full: parent_path,
                        kind: ProblemKind::NoDefaultFlow,
                        message: "is organised into flows but names no default flow. \
                                  Exactly one of its flows has to be the default container: it is \
                                  the one a bare coded path resolves to, and the one the \
                                  breadcrumb leaves out."
                            .to_string(),
                    }),
                    Some(name) if !sections.iter().any(|s| s.path_id == name) => {
                        problems.push(StructureProblem {
                            path_full: parent_path,
                            kind: ProblemKind::UnknownDefaultFlow,
                            message: format!(
                                "names '{name}' as its default flow, but has no such child."
                            ),
                        })
                    }
                    Some(_) => {}
                }
            }
            SubsectionType::Sections if parent.subsection_default_flow.is_some() => {
                problems.push(StructureProblem {
                    path_full: parent_path,
                    kind: ProblemKind::StaleDefaultFlow,
                    message: "is organised into sections but still names a default flow. \
                              Left behind by an earlier reorganisation; it makes no node \
                              transparent, but it will confuse the next reader."
                        .to_string(),
                });
            }
            _ => {}
        }
    }

    let children_are_flows = structure_paths::is_flow(parent);

    let mut seen_codes: HashMap<&str, &Section> = HashMap::new();
    let mut seen_path_ids: HashMap<&str, ()> = HashMap::new();

    for section in sections {
        let path_full = path_of(section);

        if seen_path_ids.insert(section.path_id.as_str(), ()).is_some() {
            problems.push(StructureProblem {
                path_full: path_full.clone(),
                kind: ProblemKind::DuplicateSiblingPathId,
                message: format!(
                    "shares the path_id '{}' with a sibling, which makes every lookup by \
                     path_full ambiguous.",
                    section.path_id
                ),
            });
        }

        let is_default = structure_paths::is_default_flow(parent, section);

        match section.number_code.as_deref().filter(|c| !c.is_empty()) {
            None if is_default => {
                // Invariant 4, satisfied: the one node in the tree exempt from
                // carrying a code.
            }
            None => problems.push(StructureProblem {
                path_full: path_full.clone(),
                kind: ProblemKind::MissingCode,
                message: if children_are_flows {
                    "is a flow with no number_code. Only the parent's default flow may go \
                     without one; every other track carries its own code, exactly as a \
                     section does."
                        .to_string()
                } else {
                    "has no number_code. Codes come from the level scheme rather than from \
                     typing, so this is a position a sweep could not settle -- not a case \
                     to fall back on the path_id for."
                        .to_string()
                },
            }),
            Some(code) if is_default => problems.push(StructureProblem {
                path_full: path_full.clone(),
                kind: ProblemKind::DefaultFlowHasCode,
                message: format!(
                    "is its parent's default flow but carries the code '{code}'. The default \
                     track is transparent, which means it contributes no segment at all; a \
                     code on it would put the flow back into every coded path beneath it."
                ),
            }),
            Some(code) => {
                if let Some(other) = seen_codes.insert(code, section) {
                    problems.push(StructureProblem {
                        path_full: path_full.clone(),
                        kind: ProblemKind::DuplicateSiblingCode,
                        message: format!(
                            "shares the code '{code}' with its sibling '{}'.",
                            other.path_id
                        ),
                    });
                }
            }
        }

        check_level(&section.subsections, Some(section), &path_full, problems);
    }
}

#[cfg(test)]
mod tests;
