//! Arguments and answers for the tools that edit a book's structure tree.
//!
//! The work itself is in [`crate::routes::projects::structure_edit`], which the
//! Codex's own buttons also go through: an agent and the operator reorganising
//! the same book have to mean the same thing by *add flows*, or the book ends
//! up with two conventions in it.
//!
//! Every tool here writes `sections/sectiondata.json` and nothing else. None of
//! them touches a page, so none of them can disturb markup; what they can do is
//! move an address, which is why a `path_id` rename and an overwrite of a code
//! the operator wrote both need `reassign`.

use serde::Serialize;

// rmcp re-exports schemars, so the derives resolve without a direct dependency.
use rmcp::schemars;

use crate::routes::projects::section_map::MapReport;
use crate::routes::projects::structure_edit::EditReport;
use crate::routes::projects::structure_validate::StructureProblem;

// ── ARGUMENTS ────────────────────────────────────────────────────────────────

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ListSectionsArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// Limit the listing to one subtree, by its `path_full`. Left out, the
    /// whole book is listed.
    pub under: Option<String>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ChangeSectionPropertiesArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// One entry per section, each with its own values. Pass everything you have
    /// worked out in one call -- forty chapters with forty titles -- so the book
    /// is written once. A section named twice, or one the book does not hold,
    /// refuses the whole call.
    pub sections: Vec<SectionPropertiesEdit>,
    /// Overwrite values that are already set. One flag for the whole call: the
    /// user corrects by hand what a sweep could not place, and a run that
    /// overwrote would undo that silently. Set it only because their wording
    /// asked you to -- "fix the chapters that have no code" is the default,
    /// "renumber all the chapters" is the opt-in. Split the call when some
    /// entries need it and others must not have it.
    #[serde(default)]
    pub reassign: bool,
}

/// SectionPropertiesEdit names one section and what it is to be given.
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct SectionPropertiesEdit {
    /// Which section, by its `path_full` from `list_sections` -- `ch4.main.sec2`.
    /// Not its coded path: codes move when a book is renumbered, and an edit has
    /// to land on the section you meant even midway through that. Read as the
    /// book stood before this call, so it cannot be an address another entry
    /// here creates.
    pub path_full: String,
    /// The bare code this section contributes to a coded path: `IV`, never
    /// `Chapter IV`. Codes are joined with dots, so a level word here would
    /// compose into `Chapter IV.4.1`. Must be unique among its siblings.
    pub number_code: Option<String>,
    /// The whole headline as the book prints it: `Chapter IV - The Mongol
    /// Invasion`.
    pub title: Option<String>,
    /// The name alone, with the designation stripped: `The Mongol Invasion`.
    /// Leave it out for a section the book numbers without naming.
    pub pure_title: Option<String>,
    /// The printed designation: `Chapter IV`. Normally composed from the
    /// level's title_word and the code, so set it only where the book breaks
    /// its own pattern -- `Part One`, `Appendix A`.
    pub title_prefix: Option<String>,
    /// A new `path_id` for this section. This moves its machine address and
    /// every descendant's, so it needs `reassign` even on a section whose
    /// path_id nobody chose on purpose.
    pub path_id: Option<String>,
    /// How this section's children are organised: `sections` for a sequence,
    /// `flows` for parallel tracks. Switching to flows is not a relabelling --
    /// it creates the book's default track and moves the existing children down
    /// into it, exactly as `add_flows` would.
    pub subsection_type: Option<String>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct NumberSectionsArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// Which level to number: `part`, `chapter`, `section`, `subsection`,
    /// `subsubsection`, `subsubsubsection` or `subsubsubsubsection`. One level
    /// per call, because the style is per level.
    pub level: String,
    /// Limit the sweep to one subtree, by `path_full`. Left out, it sweeps the
    /// book.
    pub under: Option<String>,
    /// Overwrite codes that are already set. Off by default; see
    /// `change_section_properties`.
    #[serde(default)]
    pub reassign: bool,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct AddFlowsArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// The sections to reorganise, by `path_full`. Pass the whole set in one
    /// call -- all ten chapters at once -- so the book is written once and ends
    /// up with one shape.
    pub sections: Vec<String>,
    /// Which tracks to add, by name. The names come from the project's flow
    /// vocabulary and nowhere else; `get_project` lists them. The book's
    /// default track has to be among them, since it is where the existing
    /// sections move.
    pub flow_names: Vec<String>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct RemoveFlowsArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// The sections to take the tracks off, by `path_full`.
    pub sections: Vec<String>,
    /// Which tracks to remove, by name.
    pub flow_names: Vec<String>,
    /// Remove a track that still holds sections, discarding them. Off by
    /// default, and there is no undo: without it such a track is left alone and
    /// reported. Ask the user before setting it.
    #[serde(default)]
    pub discard_contents: bool,
}

// ── ANSWERS ──────────────────────────────────────────────────────────────────

/// One section, as the listing reports it.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SectionEntry {
    /// The machine path: what identifies this section, and what every tool here
    /// takes.
    pub path_full: String,
    /// The human path, composed from the codes. Safe to read back to the user
    /// and safe to accept from them, but it is not the identity: renumbering
    /// moves it.
    pub path_coded: String,
    /// 0 at the top of the book.
    pub depth: usize,
    pub kind: String,
    /// True for a parallel track rather than a numbered section. Derived from
    /// the parent, never stored.
    pub is_flow: bool,
    /// True for the parent's default flow: the one that contributes no segment to
    /// the coded path and that the breadcrumb leaves out.
    pub is_default_flow: bool,
    pub number_code: Option<String>,
    pub title: String,
    pub pure_title: Option<String>,
    pub title_prefix: Option<String>,
    /// How this section's own children are organised: `sections` or `flows`.
    pub subsection_type: String,
    /// The child this section names as its default flow, when its children are
    /// flows.
    pub subsection_default_flow: Option<String>,
    /// The page and block this section is anchored to, when it is anchored at
    /// all. A flow is not.
    pub headline: Option<SectionHeadlineEntry>,
    pub is_orphaned: bool,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SectionHeadlineEntry {
    pub page: String,
    pub block_id: String,
}

/// Something the tree breaks, and where.
///
/// A separate shape from the domain's `StructureProblem` for the reason the
/// rest of `dto` is separate: deriving schemars on the domain type would pull
/// the derive through every model it touches, and would make a tool's contract
/// change silently whenever one of them gained a field.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ProblemEntry {
    /// The section at fault, by `path_full`.
    pub path_full: String,
    /// Which invariant: `missing_code`, `duplicate_sibling_code`,
    /// `no_default_flow`, `unknown_default_flow`, `default_flow_has_code`,
    /// `stale_default_flow`, `duplicate_coded_path`,
    /// `duplicate_sibling_path_id`.
    pub kind: String,
    /// What is wrong, written for the user. Read it to them rather than
    /// paraphrasing the kind.
    pub message: String,
    /// Whether this one stops the tree being saved at all. A missing code does
    /// not -- it is the state every book arrives in, and refusing the save
    /// would mean a long book could not be worked through a section at a time.
    /// The rest do: each makes some address resolve to the wrong section or to
    /// two.
    pub blocks_save: bool,
}

impl From<&StructureProblem> for ProblemEntry {
    fn from(problem: &StructureProblem) -> Self {
        ProblemEntry {
            path_full: problem.path_full.clone(),
            kind: serde_json::to_value(problem.kind)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default(),
            message: problem.message.clone(),
            blocks_save: problem.kind.blocks_save(),
        }
    }
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SectionList {
    pub machine_name: String,
    pub sections: Vec<SectionEntry>,
    /// What the tree currently breaks, if anything. Worth reading before
    /// editing: a sweep's job is to settle what these name.
    pub problems: Vec<ProblemEntry>,
    /// The flow names this book allows, and which of them is the default flow --
    /// the only names `add_flows` accepts.
    pub flow_names: Vec<String>,
    pub default_flow_name: Option<String>,
}

/// What keeping the section mappings in step with an edit came to.
///
/// A DTO of its own rather than `section_map::MapReport` itself: the report is a
/// routes-level type, and the agent is shown the figures that mean something
/// when read back to a user. The pages read are not among them -- that is the
/// pass's own cost, not a thing the book now carries.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct MapSummary {
    /// Section mappings rewritten.
    pub mappings_written: usize,
    /// Section mappings deleted: a section that has gone, been orphaned, or
    /// lost every block it had.
    pub mappings_removed: usize,
    /// Compiled output deleted, for the same reasons. Not recoverable.
    pub compilations_removed: usize,
    /// Compiled output carried over to a section's new name.
    pub compilations_renamed: usize,
    /// Pages whose hOCR was relabelled because a `path_full` beneath them
    /// changed.
    pub pages_rewritten: usize,
    /// Blocks belonging to no section: front matter, or a track no flow claims.
    pub blocks_unassigned: usize,
}

impl From<MapReport> for MapSummary {
    fn from(report: MapReport) -> Self {
        MapSummary {
            mappings_written: report.mappings_written,
            mappings_removed: report.mappings_removed,
            compilations_removed: report.compilations_removed,
            compilations_renamed: report.compilations_renamed,
            pages_rewritten: report.pages_rewritten,
            blocks_unassigned: report.blocks_unassigned,
        }
    }
}

/// What an edit changed, and what it left alone.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct StructureEditResult {
    pub machine_name: String,
    /// One line per change.
    pub changed: Vec<String>,
    /// One line per field or track left as it was, with the value it kept. Read
    /// these back to the user rather than stepping over them: they are the work
    /// they had already done.
    pub skipped: Vec<String>,
    /// Whether the tree was written. False when nothing changed.
    pub saved: bool,
    /// What the tree still breaks after the edit.
    pub problems: Vec<ProblemEntry>,
    /// What keeping the section mappings in step with this edit came to:
    /// mappings rewritten, compiled output pruned or carried over, pages whose
    /// hOCR was relabelled. Absent in a book nothing has been compiled from,
    /// where there is nothing to keep in step. See the `structure` guide.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map: Option<MapSummary>,
}

impl StructureEditResult {
    pub fn new(
        machine_name: &str,
        report: EditReport,
        saved: bool,
        problems: Vec<StructureProblem>,
        map: Option<MapReport>,
    ) -> Self {
        let problems = problems.iter().map(ProblemEntry::from).collect();
        StructureEditResult {
            machine_name: machine_name.to_string(),
            changed: report.changed,
            skipped: report.skipped,
            saved,
            problems,
            map: map.map(MapSummary::from),
        }
    }
}
