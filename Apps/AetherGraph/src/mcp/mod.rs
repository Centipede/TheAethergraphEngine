//! MCP (Model Context Protocol) server, so agents can drive AetherGraph.
//!
//! Mounted at `/mcp` on the main server (see [`crate::routes::build_router`]) using
//! rmcp's Streamable HTTP transport, which is a `tower::Service` and therefore nests
//! straight into the existing Axum router. That keeps it in one process, sharing
//! [`AppState`] with the REST handlers instead of duplicating storage logic.
//!
//! Adding a tool means adding one `#[tool]` fn to the `impl AetherGraphMcp` block below.
//!
//! Prose that tells an agent how to carry out a multi-page job does NOT go here and
//! does not go in the server instructions: it goes in [`guide`], as a topic file, and
//! reaches the agent through the `guide` tool when it is relevant. The instructions are
//! a system prompt and at least one client truncates them, so every paragraph added
//! there pushes the tail out of sight. A tool description keeps what one call needs --
//! its arguments, what it refuses, what cannot be undone -- and points at the topic for
//! the procedure around it.
//!
//! Most of this is read-only. The exceptions are `set_focus`/`release_focus`, which touch
//! in-memory session state and never a book, and the tools that edit a page:
//! `mark_heading`, `assign_layouts`, `assign_flows`, `change_word_texts`, `remove_items`
//! and `shuffle`. Every one of them writes through `hocr_edit`, the same path the REST
//! handlers use, so there is no second way for an edit to reach the filesystem and nowhere
//! else that could forget to reconcile the structure database.
//!
//! A tool that writes leaves anything the user has already decided alone by default.
//! They correct by hand what an agent could not place, and a run whose default overwrote
//! that would undo their work silently; a wrong value is much harder to find later than
//! a missing one. `assign_layouts` therefore skips careas that already carry a layout
//! unless explicitly told not to.
//!
//! Merging careas, which `assign_layouts` also does, is held to a stricter version of the
//! same rule. A merge keeps only the first carea's id, flow and layout and drops the
//! rest in silence, and there is no undoing it short of restoring the whole page from its
//! OCR output. So a merge that would discard a layout or a flow somebody chose is refused
//! outright rather than skipped, and a group of careas that is not consecutive in
//! document order fails the entire call: a page left half-way through one decision is
//! worse than a page the agent has not touched.

pub mod dto;
pub mod features;
pub mod guide;
pub mod headings;
pub mod hints;
pub mod pages;
pub mod structure;

use base64::Engine as _;
use rmcp::{
    ErrorData as McpError, ServerHandler,
    handler::server::wrapper::{Json, Parameters},
    model::*,
    schemars, tool, tool_handler, tool_router,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};

use crate::hocr_parser::{self, HocrBlockKind, HocrPage, HocrPath, ParserConfig};
use crate::routes::projects::models::{
    Actor, Audience, Page, PageDb, Project, SectionKind, StructureDb, SubsectionType, WorkItem,
    WorkItemKind, WorkScope, WorkStatus, WorkTarget,
};
use crate::routes::projects::structure_commit::{self, Commit};
use crate::routes::projects::{structure_edit, structure_paths, structure_validate};
use crate::routes::projects::hocr_edit;
use crate::routes::projects::hocr_edit::shuffle;
use crate::routes::projects::pages_ops;
use crate::routes::projects::section_map;
use crate::routes::projects::storage;
use crate::routes::projects::worknotes::{self, NewWorkItem, WorkError, WorkItemPatch};
use crate::state::{AgentFocus, AppState};

/// How many pages either side of the requested one are examined when deciding whether a
/// block is a running header. Bounded so one call cannot walk a whole book.
const REPEAT_WINDOW: usize = 3;

/// Default padding, in scan pixels, around a cropped element.
const DEFAULT_PADDING: u32 = 24;

// ── TOOL PARAMETERS ──────────────────────────────────────────────────────────

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct GuideArgs {
    /// Which topics to read, by name. Asking for several at once is fine, and cheaper
    /// than one call each. An unknown name refuses the call and lists the real ones.
    pub topics: Vec<String>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ProjectArgs {
    /// The project's `machine_name`, as returned by `list_projects`.
    pub machine_name: String,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct PageArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// Which page: either the scan stem (`prolog-5`) or the page number as printed in
    /// the book (`vi`). These are different things and often do not correspond — call
    /// `list_pages` if unsure.
    pub page: String,
    /// Also return each block's individual lines, with their ids and text. Off by
    /// default because it roughly triples the size of the answer. Turn it on when a
    /// heading shares a block with body text and you need to see where one ends and the
    /// other begins.
    pub include_lines: Option<bool>,
    /// Also return each line's individual words, with their ids, text and confidence.
    /// This is the only way to learn the word ids that `change_word_texts` and
    /// `remove_items` take. Off by default, and expensive: a page holds a few dozen
    /// blocks but several hundred words, so ask for it on the page you are correcting
    /// and not while surveying a book. Implies `include_lines`, since words are reported
    /// inside their lines.
    pub include_words: Option<bool>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ChangeWordTextsArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// Which page the words are on: the scan stem (`prolog-5`) or the printed page
    /// number (`vi`).
    pub page: String,
    /// The words to retype. Send every correction you have for a page in one call: the
    /// page is written once, whether you fix one word or forty.
    pub words: Vec<WordTextEntry>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct WordTextEntry {
    /// The word's id, e.g. `word_1_12`, from `get_page` with `include_words`.
    pub word_id: String,
    /// What the word should say. Empty is refused; `remove_items` with kind `word` is
    /// how a word goes away.
    pub text: String,
    /// How sure of this reading you are, 0 to 100, which becomes the word's confidence.
    /// Send 100 when the scan plainly says it, and a lower figure when you are reading a
    /// damaged or ambiguous word and want the doubt on the record for whoever checks the
    /// page later. Left out, the word keeps Tesseract's figure, which measures how sure
    /// it was of the text you have just replaced and so says nothing about the new one.
    pub wconf: Option<i32>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct RemoveItemsArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// Which page the elements are on: the scan stem or the printed page number.
    pub page: String,
    /// Which tier the ids name: `word`, `line`, `block` or `carea`. Every id in the call
    /// must be of this tier. The ids do say their own tier, so this is not there to be
    /// looked up -- it is there for you to state what you mean to remove, so that an id
    /// gone stale since you read the page is refused instead of taking out a whole column
    /// you never meant to touch.
    pub kind: String,
    /// The elements to remove, by id, from `get_page` -- block and carea ids come back by
    /// default, line ids with `include_lines`, word ids with `include_words`. Send a
    /// page's removals in one call: the page is written once either way.
    pub item_ids: Vec<String>,
}

/// One entry of an arrangement: a container as it is to end up.
///
/// A bare id is a container left exactly as it is, named only to say where in the order
/// it sits; an object is one being rebuilt. The two forms are what keep a full listing
/// cheap to write, which is the form that also reorders.
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum ArrangementEntry {
    /// An id on its own: this container keeps what it holds and everything assigned to
    /// it, and only its place in the order is being stated.
    Untouched(String),
    /// A container being rebuilt, or minted.
    Rebuilt(RebuiltContainer),
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct RebuiltContainer {
    /// An existing container whose id this entry keeps, along with everything assigned to
    /// it -- a block's heading level and language, a carea's flow and layout. Leave it
    /// out and a new container is minted with an id of the page's own numbering; do not
    /// invent one, because every id on a page is the handle the structure database and
    /// the user's browser hold it by.
    pub id: Option<String>,
    /// What this container is to hold, in order, by id. Every one of them keeps its text,
    /// its confidence and its box: a shuffle puts content in new frames and changes
    /// nothing inside it. An empty list empties the container, which dissolves it. Left
    /// out altogether, an existing container is left alone -- the same as writing its id
    /// on its own.
    #[serde(alias = "careas", alias = "blocks", alias = "lines", alias = "words")]
    pub children: Option<Vec<String>>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ShuffleArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// Which page to rearrange: the scan stem or the printed page number.
    pub page: String,
    /// Which tier of container the arrangement rebuilds, named for the frames and not for
    /// what moves: `carea` fills careas with blocks, `block` fills blocks with lines,
    /// `line` fills lines with words, and `page` puts the careas themselves in a new
    /// order. There is no word tier, because a word holds nothing.
    pub kind: String,
    /// The containers as they are to end up, in reading order: a bare id for each one
    /// you are leaving alone, an object for each one you are filling.
    /// `guide(["shuffling"])` has how to write one.
    pub arrangement: Vec<ArrangementEntry>,
    /// Keep a container the arrangement empties, instead of dissolving it. It stays on
    /// the page holding nothing, with the box and the attributes it had. Pass this when
    /// an empty frame in the right place is the point -- a region to be rescanned, or one
    /// of the blocks Tesseract emits with a good box and no lines in it, which a shuffle
    /// would otherwise drop the moment it was moved on its own. Defaults to false, which
    /// is what you want every other time: an emptied container is nearly always one the
    /// page is finished with.
    pub keep_empty: Option<bool>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct PageImageArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// Either the scan stem (`prolog-5`) or the printed page number (`vi`).
    pub page: String,
    /// Longest edge of the returned image, in pixels. Defaults to 1400 and is capped at
    /// 2000. Raise it for a dense multi-column page that will not read at the default;
    /// lower it to save tokens. It never changes the coordinates reported by `get_page`.
    pub scale: Option<u32>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct BlockImageArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// Either the scan stem (`prolog-5`) or the printed page number (`vi`).
    pub page: String,
    /// Ids of the elements to crop. A carea, block, line or word id all work. Carea and
    /// block ids come from `get_page`; line ids come from `find_heading_candidates`, or
    /// from `get_page` with `include_lines`. Passing several returns several crops in
    /// one result, which is how to compare the typography of, say, a known chapter
    /// heading against a candidate.
    pub ids: Vec<String>,
    /// Extra margin around each element, in scan pixels. Defaults to 24.
    pub padding: Option<u32>,
    /// Longest edge of each returned crop, in pixels. Defaults to 1400, capped at 2000.
    pub scale: Option<u32>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct HeadingSearchArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// The page the table of contents points at. A stem (`side-011`) or a printed page
    /// name (`11`) both work; a table of contents cites printed names.
    pub page: String,
    /// The table-of-contents entries to look for, as titles. Pass every entry that cites
    /// this page in one call rather than calling once per entry. A trailing page number
    /// is stripped automatically, so `"Scenen 11"` and `"Scenen"` behave the same.
    pub targets: Vec<String>,
    /// How many pages either side of `page` to search as well. Defaults to 1, capped at
    /// 2. A heading often sits on the page after the one its entry cites, so leaving
    /// this at 1 saves a round trip; each candidate says which page it was found on.
    pub page_radius: Option<u32>,
    /// Longest run of consecutive lines treated as one heading. Defaults to 2, capped at
    /// 4. Raise it when the user has said this book sets a heading over several lines.
    pub max_lines: Option<usize>,
    /// Words that may appear in front of the title in the book but not in the table of
    /// contents, such as `["Chapter"]` or `["Kapitel"]`. A matching word, plus a number
    /// after it, is ignored when scoring, and the candidate reports what was ignored.
    /// This is how a spoken instruction like "in the book a chapter is "Chapter 4:" then
    /// the title" becomes something the search can use.
    pub ignore_leading: Option<Vec<String>>,
    /// Lowest score worth returning, from 0.0 to 1.0. Defaults to 0.55. Lower it when
    /// the book words a heading differently from its table of contents entry.
    pub min_score: Option<f64>,
    /// How many candidates to return per target. Defaults to 5.
    pub max_candidates: Option<usize>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct MarkHeadingArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// The page the heading is on, by stem or printed name. Use the page the candidate
    /// was found on, which is not always the page you searched.
    pub page: String,
    /// The block or blocks that make up the heading, in document order, exactly as
    /// `find_heading_candidates` reported them. Several blocks are merged into the first
    /// one, and must be consecutive on the page.
    pub block_ids: Vec<String>,
    /// Which level this heading is: `part`, `chapter`, `section`, `subsection`,
    /// `subsubsection`, `subsubsubsection` or `subsubsubsubsection`. Take it from the
    /// entry's level in the table of contents. `paragraph` is also accepted, to undo a
    /// heading that was marked by mistake.
    pub kind: String,
    /// The text you expect this heading to have, usually the table-of-contents entry.
    /// When given, the mark is refused if the blocks do not actually say that — a guard
    /// against ids that went stale earlier in the loop.
    pub expect_text: Option<String>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct LayoutAssignment {
    /// The careas this entry is about, by id, as `get_page` reported them
    /// (`block_1_1`). With `merge` left off this is simply the careas that share a
    /// layout, each assigned on its own. With `merge` true it is ONE group that becomes
    /// ONE carea.
    pub carea_ids: Vec<String>,
    /// The name of one of the project's layouts, spelled exactly as `get_project` gave
    /// it. The empty string means "no layout", which clears an assignment.
    pub layout: String,
    /// Merge these careas into a single carea, which then carries the layout. This is
    /// how to consolidate a column the recogniser cut into several careas.
    ///
    /// The careas must be consecutive in document order; `get_page`'s `carea_clusters`
    /// says whether they are. A merge cannot be undone except by restoring the whole
    /// page from its OCR output, so pass true only for careas that plainly belong
    /// together, and tell the user what you are about to merge before you do it.
    pub merge: Option<bool>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct AssignLayoutsArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// The page to assign, by stem or printed name.
    pub page: String,
    /// What the careas on the page belong to, one entry per group. Pass every carea you
    /// have decided about in one call: a page's layout is a single decision, and the
    /// result then tells you which careas you left undecided.
    pub assignments: Vec<LayoutAssignment>,
    /// Whether careas that already have a layout may be changed. Defaults to false,
    /// which leaves every such carea exactly as it is and reports it as skipped.
    ///
    /// Only pass true when the user has said so. "Find the careas without layouts and
    /// assign them one" is the default; "assign layouts to all careas, including the
    /// ones that already have one" is the only kind of request that warrants true. The
    /// user assigns layouts by hand as well, and a run that overwrites their work
    /// quietly is worse than one that does too little.
    pub reassign: Option<bool>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct FlowAssignment {
    /// The careas this entry is about, by id, as `get_page` reported them
    /// (`block_1_1`). With `merge` left off this is simply the careas that share a flow,
    /// each assigned on its own. With `merge` true it is ONE group that becomes ONE
    /// carea.
    pub carea_ids: Vec<String>,
    /// The name of one of the project's flows, spelled exactly as `get_project` gave it.
    /// The empty string means "no flow", which clears an assignment.
    pub flow: String,
    /// Merge these careas into a single carea, which then carries the flow. This is how
    /// to consolidate a run of careas the recogniser cut out of one stretch of a single
    /// stream, such as a footnote block broken into several boxes.
    ///
    /// The careas must be consecutive in document order; `get_page`'s `carea_clusters`
    /// says whether they are. A merge cannot be undone except by restoring the whole
    /// page from its OCR output, so pass true only for careas that plainly belong
    /// together, and tell the user what you are about to merge before you do it.
    pub merge: Option<bool>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct AssignFlowsArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// The page to assign, by stem or printed name.
    pub page: String,
    /// What the careas on the page belong to, one entry per group. Pass every carea you
    /// have decided about in one call: a page's flows are a single decision, and the
    /// result then tells you which careas you left undecided.
    pub assignments: Vec<FlowAssignment>,
    /// Whether careas that already have a flow may be changed. Defaults to false, which
    /// leaves every such carea exactly as it is and reports it as skipped.
    ///
    /// Only pass true when the user has said so. "Find the careas without flows and
    /// assign them one" is the default; "assign flows to all careas, including the ones
    /// that already have one" is the only kind of request that warrants true. The user
    /// assigns flows by hand as well, and a run that overwrites their work quietly is
    /// worse than one that does too little.
    pub reassign: Option<bool>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct FocusArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// Either the scan stem (`prolog-5`) or the printed page number (`vi`).
    pub page: String,
    /// Which folio mode to show: `assist`, `crop`, `hint`, `recognise`, `edit` or
    /// `bridge`. Use `edit` for working on blocks and their types.
    pub mode: String,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ListWorkItemsArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// Which items to list: `open` (the default), `done`, or `all`. Open items
    /// are the queue; done ones are the record of what has been dealt with.
    pub status: Option<String>,
    /// Only items at this level: `book`, `page` or `section`.
    pub scope: Option<String>,
    /// Only items on this page, by stem (`side-011`) or printed name (`11`).
    pub page: Option<String>,
    /// Only items of this kind: `message`, `note`, `rescan`, `fix_hocr` or
    /// `interpret_word`.
    pub kind: Option<String>,
    /// Only items waiting on somebody in particular: `agent` is the work the
    /// user has left for you, `human` what is waiting on them, `anyone` what
    /// either may pick up. Left out, every item matches whoever it is for.
    pub audience: Option<String>,
    /// How many items to return. Defaults to 50, capped at 200. The result
    /// always says how many matched, so a truncated list is visible.
    pub limit: Option<usize>,
}

/// One work item to file.
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct NewWorkItemArgs {
    /// What kind of item this is:
    ///
    /// - `message`: something you want the user to read and acknowledge.
    /// - `note`: a note for whoever comes back to this page, yourself included.
    /// - `rescan`: this page, or these areas of it, is too poor to repair and
    ///   wants scanning again.
    /// - `fix_hocr`: the markup here is wrong, and the body says how.
    /// - `interpret_word`: you cannot read a word and are asking the user what
    ///   it says. Their answer comes back as a reply on the item.
    ///
    /// `rescan`, `fix_hocr` and `interpret_word` are about one page, so they
    /// need `page`. Only `message` and `note` make sense for a whole book.
    pub kind: String,
    /// One short line naming what has to be done, as it will appear in the
    /// user's list. Put the detail in `body`, not here.
    pub title: String,
    /// The detail: what is wrong, what you tried, what you want done. Write it
    /// for somebody who has not read your conversation with the user.
    pub body: Option<String>,
    /// `book`, `page` or `section`. Left out, it is `page` when you give a
    /// page and `book` otherwise, which is almost always what you meant.
    pub scope: Option<String>,
    /// Which page, by stem (`side-011`) or printed name (`11`). Required for
    /// `rescan`, `fix_hocr` and `interpret_word`.
    pub page: Option<String>,
    /// A section's `path_id`, for a section-scoped item.
    pub section: Option<String>,
    /// The careas, blocks, lines or words this item is about, from `get_page`.
    /// Required for `fix_hocr` and `interpret_word`. Optional for `rescan`,
    /// where naming no ids means the whole page and naming careas means just
    /// those areas.
    pub element_ids: Option<Vec<String>>,
    /// What the text says now, in your own transcription.
    ///
    /// Send this whenever you name element ids. Ids are renumbered by any
    /// merge, split or rescan, so by the time the user works the item its ids
    /// may point at nothing; the excerpt is then the only thing that says what
    /// the item was about. A `fix_hocr` item without one can become
    /// unusable.
    pub excerpt: Option<String>,
    /// Who this is waiting on: `human` (the default for anything you are
    /// handing over), `agent`, or `anyone`.
    pub audience: Option<String>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct AddWorkItemsArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// The items to file. Send every item from one sweep in a single call: a
    /// run over forty pages is one call, not forty. If any item is refused,
    /// none of them is filed, so a refusal is always safe to correct and retry.
    pub items: Vec<NewWorkItemArgs>,
    /// The name you go by, such as your model name. Shown to the user beside
    /// each item so they can tell who left it.
    pub agent_label: Option<String>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct CompleteWorkItemArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// The item's id, such as `wi-11`, from `list_work_items`.
    pub item_id: String,
    /// What you did, or why it needed nothing doing. Left as a reply on the
    /// item, which is how the user finds out what became of it. Worth sending
    /// on anything you are closing that somebody else wrote.
    pub note: Option<String>,
    /// Open it again instead of closing it. For an item closed too early.
    pub reopen: Option<bool>,
    /// The name you go by, shown beside your note.
    pub agent_label: Option<String>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ReplyWorkItemArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// The item's id, such as `wi-11`.
    pub item_id: String,
    /// What you have to say about it.
    pub text: String,
    /// The name you go by, shown beside your reply.
    pub agent_label: Option<String>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct UpdateWorkItemArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// The item's id, such as `wi-11`.
    pub item_id: String,
    /// A new title. Left out, the title is untouched.
    pub title: Option<String>,
    /// A new body. The empty string clears it; left out, it is untouched.
    pub body: Option<String>,
    /// A new excerpt. The empty string clears it; left out, it is untouched.
    pub excerpt: Option<String>,
    /// A new set of element ids, replacing the old set entirely. Left out, the
    /// ids are untouched. This is how to re-point an item whose ids went stale
    /// after a page was reworked.
    pub element_ids: Option<Vec<String>>,
    /// Who the item is now waiting on: `human`, `agent` or `anyone`.
    pub audience: Option<String>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct DeleteWorkItemArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// The item's id, such as `wi-11`.
    pub item_id: String,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct NewHintArgs {
    /// The page to mark, by stem (`prolog-5`) or printed name (`vi`). Each entry
    /// names its own page, so one call can hint a whole run of pages.
    pub page: String,
    /// Which kind of hint: `dropcap`, `image`, `callout`, `garbage` or `box`.
    pub kind: String,
    /// The region as `[left, top, right, bottom]` in ORIGINAL SCAN PIXELS -- the
    /// same space every box in `get_page` is given in, so a rectangle read off a
    /// carea, block or line can be passed here unchanged.
    ///
    /// Judged against the scan, not the crop: a rectangle in the scanning margin
    /// is accepted, because that is exactly where `garbage` lives. One running
    /// past the edge of the scan is refused.
    pub area: Vec<i32>,
    /// For a `dropcap`, the letter the initial stands for, read off the scan.
    /// Required there and refused on every other kind. The region is whited out
    /// before the recogniser sees it, so this is the only record of the
    /// character.
    pub letter: Option<String>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct AddHintsArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// The hints to add, one entry per region, across as many pages as you like.
    /// Send everything one sweep decided in a single call: the page database is
    /// written once for the whole batch and the structure sync runs once after
    /// it, so forty hints in forty calls is forty times the work.
    ///
    /// If any entry is refused, none is added.
    pub hints: Vec<NewHintArgs>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct HintRemovalArgs {
    /// The page to take hints off, by stem or printed name.
    pub page: String,
    /// Which hints to remove, by the `index` `get_page` reported, counted from 1.
    /// Name each one once.
    pub indices: Vec<usize>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct RemoveHintsArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// One entry per page, naming the hints to take off it. If any entry is
    /// refused, nothing is removed.
    pub removals: Vec<HintRemovalArgs>,
}

// ── HANDLER ──────────────────────────────────────────────────────────────────

/// The MCP server handler. One instance is built per session.
#[derive(Clone)]
pub struct AetherGraphMcp {
    state: AppState,
}

impl AetherGraphMcp {
    fn page_db(&self, machine_name: &str) -> PageDb {
        storage::load_page_db(&self.state.project_pagesdb_path(machine_name))
    }

    /// A project's structure tree.
    ///
    /// Fallible, like the REST handler's read: treating unparseable JSON as an
    /// empty tree would have an agent report a book with no structure and then
    /// cheerfully write one over the file that was merely unreadable.
    fn structure_db(&self, machine_name: &str) -> Result<StructureDb, McpError> {
        storage::try_load_structure_db(&self.state.project_structuredb_path(machine_name))
            .map_err(|e| McpError::internal_error(e, None))
    }

    /// Validate an edited tree and write it, or refuse it whole.
    ///
    /// Refusing rather than saving is the point: a tree whose addresses resolve
    /// to the wrong section is damage no later pass can see -- a duplicate
    /// coded path reads as a working citation and sends a reader to a coin
    /// toss. An *incomplete* tree is a different matter and goes through, with
    /// the missing codes reported; see
    /// `structure_validate::ProblemKind::blocks_save`.
    ///
    /// A report with no changes in it writes nothing. Rewriting the file to the
    /// bytes it already holds would be a lie in its mtime, and the answer says
    /// `saved: false` so the agent can tell the user it found nothing to do.
    fn save_structure(
        &self,
        machine_name: &str,
        db: StructureDb,
        project: &Project,
        report: structure_edit::EditReport,
    ) -> Result<Json<structure::StructureEditResult>, McpError> {
        // Through `structure_commit`, which is also what the Codex's endpoints
        // use: validating, writing and bringing the mappings into line with the
        // new tree has to mean the same thing whichever side asked for the
        // edit.
        match structure_commit::commit(
            &self.state.projects_dir,
            machine_name,
            project,
            &db,
            true,
            !report.changed.is_empty(),
        ) {
            Commit::Refused { problems } => Err(McpError::invalid_params(
                format!(
                    "That edit would leave the structure tree breaking an invariant, so \
                     nothing was written: {}",
                    Commit::blocking(&problems).join(" | ")
                ),
                None,
            )),
            Commit::Failed { error } => Err(McpError::internal_error(error, None)),
            Commit::Saved {
                problems,
                saved,
                map,
            } => Ok(Json(structure::StructureEditResult::new(
                machine_name,
                report,
                saved,
                problems,
                map,
            ))),
        }
    }

    fn project(&self, machine_name: &str) -> Result<Project, McpError> {
        storage::read_project(&self.state.projects_dir, machine_name).map_err(|_| {
            McpError::resource_not_found(
                format!(
                    "No project '{machine_name}'. Call list_projects for the available \
                     machine_names."
                ),
                None,
            )
        })
    }

    /// Resolve a stem-or-printed-name query against a project's pages.
    fn resolve(
        &self,
        machine_name: &str,
        query: &str,
    ) -> Result<(pages::PageRef, Page), McpError> {
        let db = self.page_db(machine_name);
        let page_ref = pages::resolve_page(&db.pages, query)
            .map_err(|e| McpError::invalid_params(e.message(), None))?;
        let page = db
            .pages
            .into_iter()
            .find(|p| p.scan == page_ref.scan)
            .ok_or_else(|| McpError::internal_error("page vanished during resolution", None))?;
        Ok((page_ref, page))
    }

    fn has_hocr(&self, machine_name: &str, stem: &str) -> bool {
        storage::hocr_active_path(&self.state.projects_dir, machine_name, stem).is_some()
    }

    /// Read and parse one page's hOCR, with block metrics filled in.
    ///
    /// Mirrors `handlers_api::get_hocr_json`: parse, then `calculate_all_metrics` through
    /// a `FileSystemPageProvider`, because metrics depend on neighbouring pages.
    fn parse_page(&self, machine_name: &str, stem: &str) -> Result<HocrPage, McpError> {
        let path = storage::hocr_active_path(&self.state.projects_dir, machine_name, stem)
            .ok_or_else(|| {
                McpError::resource_not_found(
                    format!(
                        "Page '{stem}' has no hOCR, so it has no blocks to inspect. It has \
                         not been OCR'd yet. You can still look at it with get_page_image."
                    ),
                    None,
                )
            })?;

        let html = std::fs::read_to_string(&path)
            .map_err(|e| McpError::internal_error(format!("cannot read hOCR: {e}"), None))?;

        let mut page = hocr_parser::parse(
            &html,
            ParserConfig {
                block_metrics: true,
                line_metrics: false,
            },
        )
        .ok_or_else(|| {
            McpError::internal_error(format!("hOCR for '{stem}' could not be parsed"), None)
        })?;

        if let Some(provider) = hocr_parser::FileSystemPageProvider::new(
            self.state.projects_dir(),
            machine_name,
        ) {
            page.calculate_all_metrics(&provider, stem);
        }

        Ok(page)
    }

    /// Up to `REPEAT_WINDOW` pages either side that have hOCR, for running-header
    /// detection. Parsed without metrics, since only text and geometry are needed.
    fn neighbour_pages(&self, machine_name: &str, stem: &str) -> Vec<HocrPage> {
        let db = self.page_db(machine_name);
        let stems: Vec<String> = db
            .pages
            .iter()
            .map(|p| pages::stem_of(&p.scan))
            .collect();

        let Some(idx) = stems.iter().position(|s| s == stem) else {
            return vec![];
        };

        let lo = idx.saturating_sub(REPEAT_WINDOW);
        let hi = (idx + REPEAT_WINDOW + 1).min(stems.len());

        stems[lo..hi]
            .iter()
            .filter(|s| s.as_str() != stem)
            .filter_map(|s| {
                let path =
                    storage::hocr_active_path(&self.state.projects_dir, machine_name, s)?;
                let html = std::fs::read_to_string(&path).ok()?;
                hocr_parser::parse(&html, ParserConfig::default())
            })
            .collect()
    }

    /// The page scan with the project's crop and processing settings applied.
    ///
    /// Hints are deliberately NOT applied. They are applied for the recogniser, and
    /// for the user's own view, because whiting out a dropcap or a picture is what
    /// keeps it out of the text. An agent needs the opposite: the region's absence
    /// from `get_page` is precisely what it cannot work out on its own, and a white
    /// rectangle where the book has a picture is a puzzle rather than information.
    /// So the agent is shown the page as it is printed, and told in `get_page`
    /// which regions the recogniser never saw.
    fn processed_scan(&self, machine_name: &str, page: &Page) -> Result<Vec<u8>, McpError> {
        let project = self.project(machine_name)?;
        let path = self
            .state
            .projects_dir
            .join(machine_name)
            .join("pages")
            .join("scans")
            .join(&page.scan);

        let bytes = std::fs::read(&path).map_err(|e| {
            McpError::internal_error(format!("cannot read scan '{}': {e}", page.scan), None)
        })?;

        crate::image_utils::apply_image_pipeline(
            &bytes,
            Some(page.crop_edges),
            project.processing.as_ref(),
            &[],
        )
        .map_err(|e| McpError::internal_error(format!("image pipeline failed: {e}"), None))
    }

    /// Point the user's view at a page.
    ///
    /// Shared by `set_focus` and by the write tools, which move the view themselves so
    /// the user is looking at the page at the moment it changes.
    fn focus_on(&self, machine_name: &str, stem: &str, mode: &str) -> Result<(), McpError> {
        let mut guard = self
            .state
            .agent_focus
            .write()
            .map_err(|_| McpError::internal_error("focus lock poisoned", None))?;

        let seq = guard.as_ref().map(|f| f.seq.wrapping_add(1)).unwrap_or(1);
        *guard = Some(AgentFocus {
            machine_name: machine_name.to_string(),
            stem: stem.to_string(),
            mode: mode.to_string(),
            seq,
            updated_at: std::time::SystemTime::now(),
        });
        Ok(())
    }

    /// Resolve a page, move the user's view to it, parse it, edit it, and write the
    /// result -- the shape every write tool shares.
    ///
    /// The write happens once, after `edit` returns, so every `?` inside the closure
    /// leaves the page exactly as it was on disk. The closure says whether anything
    /// actually changed, and a page nobody changed is not rewritten: a no-op write would
    /// flip `has_edits` and tell the user they had edited a page they had only looked at.
    fn edit_page<T>(
        &self,
        machine_name: &str,
        page: &str,
        edit: impl FnOnce(&mut HocrPage) -> Result<(T, bool), McpError>,
    ) -> Result<(pages::PageRef, T, bool), McpError> {
        let (page_ref, _) = self.resolve(machine_name, page)?;

        // The view moves first, so the user is looking at the page at the moment it
        // changes. A view that will not move is no reason to refuse the edit.
        let _ = self.focus_on(machine_name, &page_ref.stem, "edit");

        let mut parsed = self.parse_page(machine_name, &page_ref.stem)?;
        // What the page said before the closure touches it. The mapping's guard
        // wants exactly this, and the page is already parsed, so taking it here
        // is what keeps `persist` from opening the same file a second time --
        // the one avoidable parse in a write tool, and a run is ten or twenty
        // of them.
        let before = section_map::before_parsed(
            &self.state.projects_dir,
            machine_name,
            &page_ref.stem,
            &parsed,
        );
        let (out, changed) = edit(&mut parsed)?;

        if changed {
            parsed.page_id = page_ref.stem.clone();
            hocr_edit::persist_knowing(
                &parsed,
                &self.state.projects_dir,
                machine_name,
                &page_ref.stem,
                before,
            )
            .map_err(|e| McpError::internal_error(e, None))?;
        }

        Ok((page_ref, out, changed))
    }

    /// The page itself plus up to `radius` pages either side, in book order.
    ///
    /// A heading frequently sits on the page after the one its table-of-contents entry
    /// cites, so searching a small window costs one parse and saves a round trip.
    fn page_window(&self, machine_name: &str, stem: &str, radius: usize) -> Vec<pages::PageRef> {
        let db = self.page_db(machine_name);
        let refs: Vec<pages::PageRef> = db.pages.iter().map(pages::page_ref).collect();

        let Some(idx) = refs.iter().position(|r| r.stem == stem) else {
            return vec![];
        };

        let lo = idx.saturating_sub(radius);
        let hi = (idx + radius + 1).min(refs.len());

        // The named page first: it is the one the entry actually cites, so an equal
        // score there should win over a neighbour.
        let mut out = vec![refs[idx].clone()];
        out.extend(refs[lo..hi].iter().filter(|r| r.stem != stem).cloned());
        out
    }

    /// Printed page names by scan stem.
    ///
    /// A work item stores the stem, because that is what every tool and route
    /// takes; the printed name is what the user will say, so both go into the
    /// answer.
    fn page_names(&self, machine_name: &str) -> std::collections::HashMap<String, String> {
        self.page_db(machine_name)
            .pages
            .iter()
            .map(|p| (pages::stem_of(&p.scan), p.name.clone()))
            .collect()
    }

    fn work_view(
        &self,
        machine_name: &str,
        item: &WorkItem,
        names: &std::collections::HashMap<String, String>,
    ) -> dto::WorkItemView {
        let page_name = item
            .target
            .page
            .as_ref()
            .and_then(|stem| names.get(stem).cloned());
        dto::work_item_view(item, machine_name, page_name)
    }

    /// Turn one `add_work_items` entry into something storable.
    ///
    /// The page is resolved here rather than taken on trust, so a printed name
    /// becomes a stem and a page that does not exist is refused before
    /// anything is written -- an item filed against a mistyped page would never
    /// be seen by anybody.
    fn new_work_item(
        &self,
        machine_name: &str,
        entry: &NewWorkItemArgs,
    ) -> Result<NewWorkItem, McpError> {
        let kind = parse_work_kind(&entry.kind)?;

        let scope = match entry.scope.as_deref() {
            Some(name) => parse_work_scope(name)?,
            // What the caller plainly meant: an item naming a page is about
            // that page, and one naming nothing is about the book.
            None if entry.page.is_some() => WorkScope::Page,
            None if entry.section.is_some() => WorkScope::Section,
            None => WorkScope::Book,
        };

        let page = match &entry.page {
            Some(query) => Some(self.resolve(machine_name, query)?.0.stem),
            None => None,
        };

        Ok(NewWorkItem {
            kind,
            target: WorkTarget {
                scope,
                page,
                section: entry.section.clone(),
                element_ids: entry.element_ids.clone().unwrap_or_default(),
            },
            title: entry.title.clone(),
            body: entry.body.clone(),
            excerpt: entry.excerpt.clone(),
            audience: match entry.audience.as_deref() {
                Some(name) => Some(parse_work_audience(name)?),
                None => None,
            },
        })
    }

    fn work_counts(items: &[WorkItem]) -> (usize, usize) {
        let open: Vec<&WorkItem> = items
            .iter()
            .filter(|i| i.status == WorkStatus::Open)
            .collect();
        let for_agent = open
            .iter()
            .filter(|i| i.audience == Audience::Agent)
            .count();
        (open.len(), for_agent)
    }

    fn folio_url(machine_name: &str, mode: &str, stem: &str) -> String {
        format!("/projects/{machine_name}/folios/{mode}/{stem}")
    }

    /// Read the tier a caller named, or refuse with the four it could have said.
    fn item_kind(name: &str) -> Result<hocr_edit::ItemKind, McpError> {
        hocr_edit::ItemKind::parse(name).ok_or_else(|| {
            McpError::invalid_params(
                format!(
                    "'{name}' is not a tier of a page, and nothing was removed. They are: \
                     {}, outermost first. A carea is a column or a band, a block a \
                     paragraph-level element inside it, a line a row of words, and a word \
                     a single one.",
                    hocr_edit::ItemKind::ALL
                        .map(|k| k.as_str())
                        .join(", ")
                ),
                None,
            )
        })
    }

    /// Read the container tier a caller named, or refuse with the four it could have
    /// said.
    ///
    /// Separate from [`Self::item_kind`] because a shuffle names the frames and a removal
    /// names the content: `block` means blocks are being filled here and blocks are being
    /// taken away there, and the page is a tier of its own only in the first sense.
    fn container_kind(name: &str) -> Result<shuffle::ContainerKind, McpError> {
        shuffle::ContainerKind::parse(name).ok_or_else(|| {
            McpError::invalid_params(
                format!(
                    "'{name}' is not a tier of container, and nothing was moved. They are: \
                     {}, outermost first. Name the tier that holds what you are moving: \
                     carea to move blocks, block to move lines, line to move words, page \
                     to reorder the careas themselves. There is no word tier, because a \
                     word holds nothing.",
                    shuffle::ContainerKind::ALL
                        .map(|k| k.as_str())
                        .join(", ")
                ),
                None,
            )
        })
    }

    /// Which `get_page` call reports ids of this tier.
    ///
    /// Appended to a refusal about an id, because an agent that was given the wrong tier's
    /// ids needs to know which call hands out the right ones -- and because every id on a
    /// page is renumbered by a merge or a rescan, so a list read two writes ago is fiction.
    fn where_ids_come_from(kind: hocr_edit::ItemKind) -> &'static str {
        match kind {
            hocr_edit::ItemKind::Carea | hocr_edit::ItemKind::Block => {
                "Carea and block ids come from get_page, which reports them by default, \
                 and they are renumbered by any merge or rescan."
            }
            hocr_edit::ItemKind::Line => {
                "Line ids come from get_page with include_lines, and they are renumbered \
                 by any merge or rescan."
            }
            hocr_edit::ItemKind::Word => {
                "Word ids come from get_page with include_words, and they are renumbered \
                 by any merge or rescan."
            }
        }
    }
}

#[tool_router]
impl AetherGraphMcp {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }

    #[tool(description = guide::tool_description())]
    async fn guide(&self, Parameters(args): Parameters<GuideArgs>) -> Result<String, McpError> {
        guide::render(&args.topics).map_err(|message| McpError::invalid_params(message, None))
    }

    #[tool(
        description = "List the book projects available in this AetherGraph instance. \
                       Returns each project's machine_name, which is the identifier \
                       used by every other tool and by the REST API."
    )]
    async fn list_projects(&self) -> Result<Json<dto::ProjectList>, McpError> {
        Ok(Json(dto::summarise(storage::read_projects(&self.state))))
    }

    #[tool(
        description = "Get one project in detail: its metadata, the text flows and \
                       layouts it declares, how many pages it has and how many of those \
                       have been OCR'd."
    )]
    async fn get_project(
        &self,
        Parameters(args): Parameters<ProjectArgs>,
    ) -> Result<Json<dto::ProjectDetail>, McpError> {
        let project = self.project(&args.machine_name)?;
        let db = self.page_db(&args.machine_name);
        let with_hocr = db
            .pages
            .iter()
            .filter(|p| self.has_hocr(&args.machine_name, &pages::stem_of(&p.scan)))
            .count();
        Ok(Json(dto::detail(project, db.pages.len(), with_hocr)))
    }

    #[tool(
        description = "List a project's pages in book order. Use this to translate a \
                       page number printed in the book (such as 'vi' or '11') into the \
                       scan stem that the other tools take. The two rarely match: front \
                       matter is often numbered in Roman numerals, and scan numbering \
                       can be offset from printed numbering. Also shows which pages have \
                       been OCR'd."
    )]
    async fn list_pages(
        &self,
        Parameters(args): Parameters<ProjectArgs>,
    ) -> Result<Json<dto::PageList>, McpError> {
        // Confirms the project exists, so an unknown machine_name does not come back as
        // a confusingly empty page list.
        self.project(&args.machine_name)?;

        let db = self.page_db(&args.machine_name);
        let pages_out = db
            .pages
            .iter()
            .map(|p| {
                let stem = pages::stem_of(&p.scan);
                dto::PageSummary {
                    has_hocr: self.has_hocr(&args.machine_name, &stem),
                    has_edits: storage::has_edits(
                        &self.state.projects_dir,
                        &args.machine_name,
                        &p.scan,
                    ),
                    stem,
                    name: p.name.clone(),
                    scan: p.scan.clone(),
                }
            })
            .collect();

        Ok(Json(dto::PageList {
            machine_name: args.machine_name,
            pages: pages_out,
        }))
    }

    #[tool(
        description = "Read one page's structure: its content areas, the text blocks \
                       inside them, and measurements of how each block looks. Use this \
                       to find headings and work out a page's structure. \
                       Note two things. Reading order runs down each carea in turn, not \
                       across the page by vertical position, so a multi-column page must \
                       be read column by column. And no single size measurement is \
                       reliable: when the numbers are close, confirm against the scan \
                       with get_page_image or get_block_image. All coordinates are \
                       original scan pixels. The result also lists the regions the user \
                       hinted by hand, which the recogniser was never shown -- read \
                       those before concluding that something visible in the scan is \
                       missing from the page."
    )]
    async fn get_page(
        &self,
        Parameters(args): Parameters<PageArgs>,
    ) -> Result<Json<dto::PageView>, McpError> {
        let (page_ref, page) = self.resolve(&args.machine_name, &args.page)?;
        let parsed = self.parse_page(&args.machine_name, &page_ref.stem)?;
        let neighbours = self.neighbour_pages(&args.machine_name, &page_ref.stem);
        let has_edits = storage::has_edits(
            &self.state.projects_dir,
            &args.machine_name,
            &page.scan,
        );

        Ok(Json(dto::page_view(
            &args.machine_name,
            &page_ref,
            has_edits,
            &parsed,
            page.crop_edges,
            &page.hints,
            &neighbours,
            // Words are nested inside lines, so asking for words without lines would
            // report nothing at all. Take the request as meaning what it plainly means.
            args.include_lines.unwrap_or(false) || args.include_words.unwrap_or(false),
            args.include_words.unwrap_or(false),
        )))
    }

    #[tool(
        description = "Look at a whole page scan. Works whether or not the page has been \
                       OCR'd, so it is the way to read something OCR cannot handle, such \
                       as a multi-column table of contents. The image has the project's \
                       crop and processing settings applied, but NOT its hints: a \
                       dropcap, a picture or a hinted box is whited out for the \
                       recogniser and shown here as it is printed, which is why \
                       get_page reports no text for it. get_page lists those regions. \
                       The image may be downscaled; never measure coordinates off it, \
                       take them from get_page instead."
    )]
    async fn get_page_image(
        &self,
        Parameters(args): Parameters<PageImageArgs>,
    ) -> Result<CallToolResult, McpError> {
        let (page_ref, page) = self.resolve(&args.machine_name, &args.page)?;
        let processed = self.processed_scan(&args.machine_name, &page)?;
        let max_edge = args.scale.unwrap_or(pages::DEFAULT_SCALE);

        let (jpeg, ow, oh, w, h) = pages::to_jpeg(&processed, max_edge)
            .map_err(|e| McpError::internal_error(format!("cannot encode image: {e}"), None))?;

        let caption = format!(
            "{} page {} (stem {}), scan {}. Original {ow}x{oh} px, returned {w}x{h} px \
             (scale {:.3}). Coordinates from get_page are in the original {ow}x{oh} \
             pixel space, not this image's.",
            args.machine_name,
            page_ref.name,
            page_ref.stem,
            page_ref.scan,
            w as f32 / ow.max(1) as f32,
        );

        Ok(CallToolResult::success(vec![
            ContentBlock::text(caption),
            ContentBlock::image(
                base64::engine::general_purpose::STANDARD.encode(&jpeg),
                "image/jpeg",
            ),
        ]))
    }

    #[tool(
        description = "Look at specific parts of a page close up: pass the ids of \
                       careas, blocks, lines or words from get_page and get a cropped \
                       image of each. Passing several ids returns several crops in one \
                       result, which is the way to compare how two headings are set and \
                       decide whether they are the same level. As with get_page_image, \
                       the crops show the page as printed, hinted regions included, so \
                       a dropcap or a picture beside the text is visible here even \
                       though no block reports it."
    )]
    async fn get_block_image(
        &self,
        Parameters(args): Parameters<BlockImageArgs>,
    ) -> Result<CallToolResult, McpError> {
        if args.ids.is_empty() {
            return Err(McpError::invalid_params(
                "ids is empty: name at least one carea, block, line or word id from \
                 get_page."
                    .to_string(),
                None,
            ));
        }

        let (page_ref, page) = self.resolve(&args.machine_name, &args.page)?;
        let parsed = self.parse_page(&args.machine_name, &page_ref.stem)?;
        let processed = self.processed_scan(&args.machine_name, &page)?;

        let padding = args.padding.unwrap_or(DEFAULT_PADDING);
        let max_edge = args.scale.unwrap_or(pages::DEFAULT_SCALE);

        let mut blocks = Vec::new();
        for id in &args.ids {
            let Some(path) = hocr_parser::find_node(&parsed, id) else {
                return Err(McpError::invalid_params(
                    format!(
                        "No element '{id}' on page {} (stem {}). Ids come from get_page \
                         for this same page.",
                        page_ref.name, page_ref.stem
                    ),
                    None,
                ));
            };

            let (bbox, what) = describe_node(&parsed, path).ok_or_else(|| {
                McpError::internal_error(format!("cannot locate '{id}' after lookup"), None)
            })?;

            // Empty image-block and hint lists on purpose: this function blots those
            // regions white, which is right when re-OCRing a region and wrong here,
            // where the whole point is to see what is printed.
            let cropped = crate::image_utils::extract_and_process_carea_image(
                &processed,
                bbox,
                crate::routes::projects::models::CropEdges::default(),
                &[],
                &[],
                padding,
                None,
            )
            .map_err(|e| McpError::internal_error(format!("cannot crop '{id}': {e}"), None))?;

            let (jpeg, ow, oh, w, h) = pages::to_jpeg(&cropped, max_edge).map_err(|e| {
                McpError::internal_error(format!("cannot encode crop of '{id}': {e}"), None)
            })?;

            blocks.push(ContentBlock::text(format!(
                "{id} ({what}) on page {} (stem {}), bbox [{}, {}, {}, {}] in scan \
                 pixels. Crop {ow}x{oh} px, returned {w}x{h} px.",
                page_ref.name,
                page_ref.stem,
                bbox.left(),
                bbox.top(),
                bbox.right(),
                bbox.bottom(),
            )));
            blocks.push(ContentBlock::image(
                base64::engine::general_purpose::STANDARD.encode(&jpeg),
                "image/jpeg",
            ));
        }

        Ok(CallToolResult::success(blocks))
    }

    /// Write the page database after a hint batch, and report the pages it touched.
    ///
    /// `touched` pairs a position in `db.pages` with how many hints that page
    /// gained or lost. Shared by `add_hints` and `remove_hints` because the half
    /// that matters is identical: one save for the whole batch, and one pass of
    /// the post-change hooks after it.
    ///
    /// The view moves before the write, as it does for an hOCR edit, so the user
    /// is looking at the page at the moment it changes.
    fn finish_hint_batch(
        &self,
        machine_name: &str,
        previous: &PageDb,
        db: &PageDb,
        touched: &[(usize, usize)],
        warnings: Vec<String>,
    ) -> Result<Json<dto::HintsResult>, McpError> {
        if let Some(&(first, _)) = touched.first() {
            let stem = pages::stem_of(&db.pages[first].scan);
            let _ = self.focus_on(machine_name, &stem, "hint");
        }

        // One write for the batch, and `save_and_sync` is where the structure
        // database and the section mappings are brought back into line with it.
        // Nothing above this line has touched the disk, so a refusal costs
        // nothing.
        pages_ops::save_and_sync(&self.state.projects_dir, machine_name, previous, db)
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;

        let pages = touched
            .iter()
            .map(|&(position, changed)| {
                let page = &db.pages[position];
                let stem = pages::stem_of(&page.scan);
                dto::PageHintsView {
                    folio_url: Self::folio_url(machine_name, "hint", &stem),
                    stem,
                    name: page.name.clone(),
                    changed,
                    hints: dto::hint_views(&page.hints),
                }
            })
            .collect();

        Ok(Json(dto::HintsResult {
            machine_name: machine_name.to_string(),
            changed: touched.iter().map(|&(_, changed)| changed).sum(),
            pages,
            warnings,
        }))
    }

    /// Resolve a page query against a database already in hand.
    ///
    /// `resolve` reloads the page database, and a hint batch holds the one copy
    /// it is about to write: resolving through that copy is both cheaper and the
    /// only way the positions it returns stay valid.
    fn position_in(db: &PageDb, machine_name: &str, query: &str) -> Result<usize, McpError> {
        let page_ref = pages::resolve_page(&db.pages, query)
            .map_err(|e| McpError::invalid_params(e.message(), None))?;
        db.pages
            .iter()
            .position(|p| p.scan == page_ref.scan)
            .ok_or_else(|| {
                McpError::internal_error(
                    format!("page '{query}' of '{machine_name}' vanished during resolution"),
                    None,
                )
            })
    }

    #[tool(
        description = "Mark regions of pages for the recogniser to treat specially. READ \
                       guide([\"hints\"]) BEFORE THE FIRST CALL OF A RUN: it has when \
                       each kind is the right one, and what has to happen afterwards for \
                       a hint to take effect. \
                       The five kinds: `dropcap` a decorated initial, whose letter you \
                       pass; `image` a picture; `callout` a boxed note or pull quote not \
                       worth transcribing; `garbage` scanning dirt, a stamp or a stray \
                       mark; `box` a region to be recognised SEPARATELY, which is the fix \
                       for a page where the recogniser runs lines from a column straight \
                       through an info box. \
                       Areas are [left, top, right, bottom] in original scan pixels, the \
                       same space get_page reports every box in, so a rectangle you read \
                       off a carea or block needs no conversion. Judged against the scan, \
                       not the crop, so the scanning margin is fair game. \
                       Pass every hint one sweep decided in ONE call, across as many pages \
                       as you like: the page database is written once for the whole batch. \
                       A refused entry refuses the whole call and writes nothing, so it is \
                       always safe to correct and retry. \
                       A HINT CHANGES NOTHING ON ITS OWN. It is applied when the page is \
                       recognised, so a page that already has hOCR keeps exactly the hOCR \
                       it has until the user runs Recognise again -- which on an edited \
                       page discards every hand edit on it. File a `rescan` work item for \
                       each page you hint, in one add_work_items call, saying which hint \
                       you added and why; that is how the user knows to run it."
    )]
    async fn add_hints(
        &self,
        Parameters(args): Parameters<AddHintsArgs>,
    ) -> Result<Json<dto::HintsResult>, McpError> {
        if args.hints.is_empty() {
            return Err(McpError::invalid_params(
                "No hints given. Pass one entry per region, with the page it is on, its \
                 kind and its area in scan pixels."
                    .to_string(),
                None,
            ));
        }

        let previous = self.page_db(&args.machine_name);
        if previous.pages.is_empty() {
            return Err(McpError::resource_not_found(
                format!(
                    "Project '{}' has no pages, so there is nothing to hint. Call \
                     list_projects for the available machine_names.",
                    args.machine_name
                ),
                None,
            ));
        }
        let mut db = previous.clone();

        // Validate the whole batch before a single hint is appended: an entry
        // refused half-way through would otherwise leave the page database
        // holding part of a decision.
        let mut planned: Vec<(usize, crate::routes::projects::models::Hint)> = Vec::new();
        for (position, entry) in args.hints.iter().enumerate() {
            let at = Self::position_in(&db, &args.machine_name, &entry.page)
                .map_err(|e| Self::hint_entry_error(position, e))?;
            let hint_type = hints::parse_kind(&entry.kind, entry.letter.as_deref())
                .map_err(|e| Self::hint_entry_refusal(position, &e))?;
            let area = hints::parse_area(&entry.area, &db.pages[at])
                .map_err(|e| Self::hint_entry_refusal(position, &e))?;
            planned.push((
                at,
                crate::routes::projects::models::Hint { hint_type, area },
            ));
        }

        let mut touched: Vec<(usize, usize)> = Vec::new();
        for (at, hint) in planned {
            db.pages[at].hints.push(hint);
            match touched.iter_mut().find(|(position, _)| *position == at) {
                Some((_, changed)) => *changed += 1,
                None => touched.push((at, 1)),
            }
        }

        let warnings = self.hint_warnings(&args.machine_name, &db, &touched);
        self.finish_hint_batch(&args.machine_name, &previous, &db, &touched, warnings)
    }

    #[tool(
        description = "Take hints off pages, by the index get_page reported for each. \
                       One entry per page, every page in one call; a refused entry \
                       refuses the whole call and removes nothing. \
                       Indices are positions counted from 1, not identities: removing a \
                       hint renumbers the ones after it, and so does the user working on \
                       the Hint screen, so read get_page again rather than reusing a list \
                       from an earlier call. The answer gives each touched page's hints as \
                       they now stand, renumbered. \
                       Removing a hint, like adding one, takes effect only when the page \
                       is recognised again. Only remove hints the user has asked you to, \
                       or ones you added yourself in this run: the Hint screen is where \
                       they mark these by hand, and quietly undoing that is worse than \
                       leaving a hint you disagree with."
    )]
    async fn remove_hints(
        &self,
        Parameters(args): Parameters<RemoveHintsArgs>,
    ) -> Result<Json<dto::HintsResult>, McpError> {
        if args.removals.is_empty() {
            return Err(McpError::invalid_params(
                "No removals given. Pass one entry per page, naming the hints to take \
                 off it by their index."
                    .to_string(),
                None,
            ));
        }

        let previous = self.page_db(&args.machine_name);
        let mut db = previous.clone();

        let mut planned: Vec<(usize, Vec<usize>)> = Vec::new();
        for (position, entry) in args.removals.iter().enumerate() {
            let at = Self::position_in(&db, &args.machine_name, &entry.page)
                .map_err(|e| Self::hint_entry_error(position, e))?;
            if planned.iter().any(|(already, _)| *already == at) {
                return Err(McpError::invalid_params(
                    format!(
                        "Page '{}' appears in more than one entry, so it is unclear which \
                         hints you meant: indices are positions, and two entries about one \
                         page cannot both be counted from the same list. Put that page's \
                         indices in a single entry. Nothing was removed.",
                        entry.page
                    ),
                    None,
                ));
            }
            let positions = hints::removal_positions(db.pages[at].hints.len(), &entry.indices)
                .map_err(|e| Self::hint_entry_refusal(position, &e))?;
            planned.push((at, positions));
        }

        let mut touched: Vec<(usize, usize)> = Vec::new();
        for (at, positions) in planned {
            // Back to front, which is what `removal_positions` guarantees: a
            // removal shifts every hint after it.
            for index in &positions {
                db.pages[at].hints.remove(*index);
            }
            touched.push((at, positions.len()));
        }

        let warnings = self.hint_warnings(&args.machine_name, &db, &touched);
        self.finish_hint_batch(&args.machine_name, &previous, &db, &touched, warnings)
    }

    /// Say which entry of a batch was refused, in front of the refusal itself.
    ///
    /// A batch of forty hints that comes back "no page matches 'vii'" leaves the
    /// agent to work out which of the forty said it.
    fn hint_entry_refusal(position: usize, message: &str) -> McpError {
        McpError::invalid_params(
            format!("Entry {}: {message} Nothing was changed.", position + 1),
            None,
        )
    }

    /// The same, for a refusal that is already an [`McpError`].
    fn hint_entry_error(position: usize, error: McpError) -> McpError {
        McpError::invalid_params(
            format!(
                "Entry {}: {} Nothing was changed.",
                position + 1,
                error.message
            ),
            None,
        )
    }

    /// What the user has to be told about a hint batch.
    ///
    /// Only ever the one thing, and it is the thing the tool cannot do for them:
    /// a hint is read by the recogniser, so every page here is now carrying a
    /// mark that will not show in its hOCR until Recognise is run on it. A page
    /// with no hOCR yet will pick the hint up whenever it is first recognised
    /// and needs no telling.
    fn hint_warnings(
        &self,
        machine_name: &str,
        db: &PageDb,
        touched: &[(usize, usize)],
    ) -> Vec<String> {
        let recognised: Vec<String> = touched
            .iter()
            .map(|&(position, _)| pages::stem_of(&db.pages[position].scan))
            .filter(|stem| self.has_hocr(machine_name, stem))
            .collect();

        if recognised.is_empty() {
            return Vec::new();
        }

        vec![format!(
            "These pages have already been recognised, so their hOCR is unchanged and \
             will stay unchanged until Recognise is run on them again: {}. Recognising an \
             edited page discards the edits on it. File a rescan work item for each page \
             and tell the user, rather than leaving the hints to be found later.",
            recognised.join(", ")
        )]
    }

    #[tool(
        description = "Point the user's browser at a page, so they can watch along as \
                       you work. Call it before working on each page, so the view steps \
                       through the book with you. While focus is set, the interface shows \
                       the user that an agent is driving. This changes only what the user \
                       is looking at; it does not modify the book."
    )]
    async fn set_focus(
        &self,
        Parameters(args): Parameters<FocusArgs>,
    ) -> Result<Json<dto::FocusView>, McpError> {
        let mode = pages::validate_mode(&args.mode)
            .map_err(|e| McpError::invalid_params(e, None))?;
        let (page_ref, _) = self.resolve(&args.machine_name, &args.page)?;

        self.focus_on(&args.machine_name, &page_ref.stem, &mode)?;

        Ok(Json(dto::FocusView {
            url: Self::folio_url(&args.machine_name, &mode, &page_ref.stem),
            machine_name: args.machine_name,
            stem: page_ref.stem,
            name: page_ref.name,
            mode,
        }))
    }

    #[tool(
        description = "Find the lines on a page that form a heading named in a table of \
                       contents. READ guide([\"toc-markup\"]) BEFORE THE FIRST CALL OF \
                       A RUN: marking a book up from its contents has an order to it, and \
                       parameters to agree with the user first. \
                       Give it the entry's title and the page the entry cites, \
                       and it returns ranked runs of consecutive lines that could be that \
                       heading, each with the block ids to pass to mark_heading. \
                       It matches lines, not blocks, because whether OCR made a heading \
                       its own paragraph is an accident of the scan. Pass every entry \
                       that cites one page in a single call. It ranks but never chooses: \
                       when the verdict is 'ambiguous', compare the candidates with \
                       get_block_image before marking anything, since heading level is \
                       usually carried by the typeface rather than by size."
    )]
    async fn find_heading_candidates(
        &self,
        Parameters(args): Parameters<HeadingSearchArgs>,
    ) -> Result<Json<dto::HeadingSearch>, McpError> {
        if args.targets.is_empty() {
            return Err(McpError::invalid_params(
                "No targets given. Pass the table-of-contents entries you are looking \
                 for, e.g. targets: [\"Scenen\", \"Geografi\"].",
                None,
            ));
        }

        let (page_ref, _) = self.resolve(&args.machine_name, &args.page)?;
        let radius = args.page_radius.unwrap_or(1).min(2) as usize;
        let window = self.page_window(&args.machine_name, &page_ref.stem, radius);

        // Parse each page in the window once, not once per target.
        let mut parsed_pages: Vec<(pages::PageRef, HocrPage, std::collections::HashSet<String>)> =
            Vec::new();
        for pref in &window {
            if !self.has_hocr(&args.machine_name, &pref.stem) {
                continue;
            }
            let parsed = self.parse_page(&args.machine_name, &pref.stem)?;
            let neighbours = self.neighbour_pages(&args.machine_name, &pref.stem);
            let repeats = features::repeating_block_ids(&parsed, &neighbours);
            parsed_pages.push((pref.clone(), parsed, repeats));
        }

        if parsed_pages.is_empty() {
            return Err(McpError::resource_not_found(
                format!(
                    "Neither page '{}' nor the pages around it have been OCR'd, so there \
                     are no lines to search. Look at the scan with get_page_image \
                     instead.",
                    page_ref.stem
                ),
                None,
            ));
        }

        let opts = headings::MatchOpts {
            max_lines: args.max_lines.unwrap_or(2),
            ignore_leading: args.ignore_leading.clone().unwrap_or_default(),
            min_score: args.min_score.unwrap_or(0.55),
            max_candidates: args.max_candidates.unwrap_or(5),
        };

        let results = args
            .targets
            .iter()
            .map(|target| {
                let mut found: Vec<(usize, headings::Candidate)> = Vec::new();
                for (i, (_, parsed, _)) in parsed_pages.iter().enumerate() {
                    for cand in headings::scan_page(parsed, target, &opts) {
                        found.push((i, cand));
                    }
                }

                // The window was built with the cited page first, so a stable sort keeps
                // it ahead of a neighbour that scores the same.
                found.sort_by(|a, b| {
                    b.1.score
                        .partial_cmp(&a.1.score)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                found.truncate(opts.max_candidates);

                let only: Vec<headings::Candidate> =
                    found.iter().map(|(_, c)| c.clone()).collect();
                let (verdict, advice) = headings::verdict(&only);

                dto::TargetMatches {
                    target: target.clone(),
                    normalised_target: headings::strip_trailing_folio(&headings::normalise(
                        target,
                    )),
                    verdict: verdict.to_string(),
                    advice,
                    candidates: found
                        .iter()
                        .map(|(i, c)| {
                            let (pref, _, repeats) = &parsed_pages[*i];
                            dto::heading_candidate(c, pref, repeats)
                        })
                        .collect(),
                }
            })
            .collect();

        Ok(Json(dto::HeadingSearch {
            machine_name: args.machine_name,
            searched: parsed_pages.iter().map(|(p, _, _)| p.stem.clone()).collect(),
            results,
        }))
    }

    #[tool(
        description = "Mark one or more blocks as a heading of a given level, merging \
                       them into a single block first when you pass more than one. \
                       This is the only tool that changes a book. It writes the page's \
                       edited hOCR, so has_edits reads true for that page from then on. \
                       The heading is recorded in the structure database \
                       automatically; turning it into a numbered section is the user's \
                       job in the interface. To undo one mark, call again with kind \
                       'paragraph'; to undo everything on a page, the user can restore it \
                       from the original in the Folios editor. Blocks must be consecutive \
                       on the page. This tool retypes WHOLE blocks: when \
                       find_heading_candidates says a run is 'split_needed', the heading \
                       shares its block with body text, and marking that block would \
                       turn the body text into a heading too. Do not mark those; report \
                       them as unmatched instead. Passing expect_text is the way to make \
                       sure of what you are about to mark."
    )]
    async fn mark_heading(
        &self,
        Parameters(args): Parameters<MarkHeadingArgs>,
    ) -> Result<Json<dto::MarkHeadingResult>, McpError> {
        let kind = HocrBlockKind::from_json_name(&args.kind).ok_or_else(|| {
            McpError::invalid_params(
                format!(
                    "'{}' is not a block kind. Heading levels are part, chapter, \
                     section, subsection, subsubsection, subsubsubsection and \
                     subsubsubsubsection. Use paragraph to undo a heading.",
                    args.kind
                ),
                None,
            )
        })?;

        if !kind.is_headline() && kind != HocrBlockKind::Paragraph {
            return Err(McpError::invalid_params(
                format!(
                    "'{}' is not a heading level. This tool marks headings; use the \
                     Folios editor for image, table and list blocks.",
                    args.kind
                ),
                None,
            ));
        }

        let (page_ref, page) = self.resolve(&args.machine_name, &args.page)?;

        // Move the user's view first, so they are looking at the page as it changes.
        // A view that will not move is no reason to refuse the edit.
        let _ = self.focus_on(&args.machine_name, &page_ref.stem, "edit");

        let mut parsed = self.parse_page(&args.machine_name, &page_ref.stem)?;

        let blocks = hocr_edit::resolve_blocks(&parsed, &args.block_ids)
            .map_err(|e| McpError::invalid_params(e, None))?;

        // Nothing to do is worth saying plainly rather than writing the file again.
        if blocks.len() == 1 {
            let (c, b) = blocks[0];
            let block = &parsed.careas[c].blocks[b];
            if block.kind == kind {
                let text = features::block_text(block);
                return Ok(Json(dto::MarkHeadingResult {
                    machine_name: args.machine_name.clone(),
                    stem: page_ref.stem.clone(),
                    name: page_ref.name.clone(),
                    block_id: block.id.clone(),
                    kind: kind.json_name().to_string(),
                    text,
                    merged_from: vec![],
                    changed: false,
                    headline_recorded: kind.is_headline(),
                    warnings: vec![format!(
                        "{} was already marked as {}; nothing was written.",
                        block.id, args.kind
                    )],
                    folio_url: Self::folio_url(&args.machine_name, "edit", &page_ref.stem),
                }));
            }
        }

        let block_id = hocr_edit::merge_and_retype(&mut parsed, &args.block_ids, kind.clone())
            .map_err(|e| {
                McpError::invalid_params(
                    format!(
                        "{e} Blocks must be consecutive in reading order, which runs down \
                         each carea in turn. find_heading_candidates reports runs that \
                         already satisfy this."
                    ),
                    None,
                )
            })?;

        let (c, b) = hocr_edit::resolve_blocks(&parsed, std::slice::from_ref(&block_id))
            .map_err(|e| McpError::internal_error(e, None))?[0];
        let text = features::block_text(&parsed.careas[c].blocks[b]);

        // Check what was actually marked before it is written, not after.
        if let Some(expected) = &args.expect_text {
            let score = headings::similarity(
                &headings::normalise(&text),
                &headings::strip_trailing_folio(&headings::normalise(expected)),
            );
            if score < 0.9 {
                return Err(McpError::invalid_params(
                    format!(
                        "Nothing was changed. The blocks {:?} say \"{text}\", but you \
                         expected \"{expected}\". Those ids may be stale: block ids \
                         change when blocks are merged. Search the page again.",
                        args.block_ids
                    ),
                    None,
                ));
            }
        }

        parsed.page_id = page_ref.stem.clone();
        hocr_edit::persist(
            &parsed,
            &self.state.projects_dir,
            &args.machine_name,
            &page_ref.stem,
        )
        .map_err(|e| McpError::internal_error(e, None))?;

        let mut warnings = Vec::new();
        // structure_sync keys headlines on the printed page name, so a page without one
        // takes the mark but leaves no trace in the structure database.
        let named = !page.name.trim().is_empty();
        if !named {
            warnings.push(format!(
                "Page '{}' has no printed page name, so this heading could not be \
                 recorded in the structure database. Tell the user: the mark is on the \
                 page, but the book's structure will not show it until the page is named.",
                page_ref.stem
            ));
        }

        let merged_from: Vec<String> = args
            .block_ids
            .iter()
            .filter(|id| *id != &block_id)
            .cloned()
            .collect();

        Ok(Json(dto::MarkHeadingResult {
            machine_name: args.machine_name.clone(),
            stem: page_ref.stem.clone(),
            name: page_ref.name.clone(),
            block_id,
            kind: kind.json_name().to_string(),
            text,
            merged_from,
            changed: true,
            headline_recorded: named && kind.is_headline(),
            warnings,
            folio_url: Self::folio_url(&args.machine_name, "edit", &page_ref.stem),
        }))
    }

    #[tool(
        description = "Assign careas on one page to the project's layouts. READ \
                       guide([\"layouts\"]) BEFORE THE FIRST CALL OF A RUN: it has the \
                       procedure, what to settle with the user first, and how to judge a \
                       carea against a layout's description. \
                       A layout is a named area that recurs through the book -- a column, \
                       a margin, a page-wide band -- named by the user, who describes each \
                       one in prose that get_project returns. Pass every carea you have \
                       decided about on the page in one call. \
                       One entry is one group: `carea_ids` plus the layout they belong \
                       to. Without `merge`, each carea in the group simply gets the \
                       layout. With `merge` true the group is merged into a single carea \
                       which then carries it -- a merge keeps only the first carea's id, \
                       flow and layout and is undone only by restoring the whole page from \
                       its OCR output, so read guide([\"careas\"]) before passing it. \
                       CAREAS THAT ALREADY HAVE A LAYOUT ARE LEFT ALONE unless you pass \
                       reassign true, which you should only do if the user has asked for \
                       existing assignments to be changed: they assign layouts by hand \
                       too, and this tool must not quietly undo that. \
                       Refusals leave the page untouched, so they are always safe to \
                       correct and retry. A group that is not contiguous in document order \
                       cannot be merged and refuses the WHOLE call, naming the careas in \
                       the way; so does a merge of careas carrying a different layout, or \
                       different flows, unless reassign is true. \
                       The result lists the careas still without a layout; the page is \
                       only finished when that list is empty. Do not guess at a carea no \
                       layout describes -- see guide([\"stopping\"]). This tool writes \
                       the page's edited hOCR, so has_edits reads true for that page from \
                       then on."
    )]
    async fn assign_layouts(
        &self,
        Parameters(args): Parameters<AssignLayoutsArgs>,
    ) -> Result<Json<dto::AssignLayoutsResult>, McpError> {
        // Nothing below writes to disk until the single `persist` at the end, so every
        // `?` on the way there leaves the page exactly as it was. That is what makes a
        // refused call cost nothing; do not move the write inside a loop.
        if args.assignments.is_empty() {
            return Err(McpError::invalid_params(
                "No assignments given. Pass one entry per group of careas you have \
                 decided about."
                    .to_string(),
                None,
            ));
        }

        let project = self.project(&args.machine_name)?;
        if project.layouts.is_empty() {
            return Err(McpError::invalid_params(
                format!(
                    "Project '{}' declares no layouts, so there is nothing to assign \
                     careas to. Layouts are the user's own naming system for the \
                     recurring areas of their book; ask them to set them up in the \
                     project Overview, with a description of each, before assigning any.",
                    args.machine_name
                ),
                None,
            ));
        }
        let known: Vec<&str> = project.layouts.iter().map(|l| l.name.as_str()).collect();

        // Validate everything that needs no page first, cheapest and most likely wrong
        // first, so a single bad entry cannot leave half a page assigned.
        let mut seen: Vec<&str> = Vec::new();
        for (position, a) in args.assignments.iter().enumerate() {
            if a.carea_ids.is_empty() {
                return Err(McpError::invalid_params(
                    format!(
                        "Assignment {} names no careas. Each entry is one group: give at \
                         least one carea_id. Nothing was changed.",
                        position + 1
                    ),
                    None,
                ));
            }
            let wanted = a.layout.trim();
            if !wanted.is_empty() && !known.contains(&wanted) {
                return Err(McpError::invalid_params(
                    format!(
                        "'{}' is not a layout in this project, and nothing was changed. \
                         The layouts are: {}. The names are the user's own and cannot be \
                         invented; if none of them describes this carea, say so rather \
                         than inventing one.",
                        a.layout,
                        known.join(", ")
                    ),
                    None,
                ));
            }
            for id in &a.carea_ids {
                if seen.contains(&id.as_str()) {
                    return Err(McpError::invalid_params(
                        format!(
                            "Carea '{id}' appears twice in assignments, so it is unclear \
                             which layout you meant. Nothing was changed."
                        ),
                        None,
                    ));
                }
                seen.push(id.as_str());
            }
        }

        let (page_ref, _page) = self.resolve(&args.machine_name, &args.page)?;

        // Move the user's view first, so they watch the page change. Assist is the mode
        // built for layout work across pages. A view that will not move is no reason to
        // refuse the edit.
        let _ = self.focus_on(&args.machine_name, &page_ref.stem, "assist");

        let mut parsed = self.parse_page(&args.machine_name, &page_ref.stem)?;
        let reassign = args.reassign.unwrap_or(false);

        // Every id has to resolve before anything moves, since one stale id in the last
        // entry would otherwise be found only after the earlier ones had been merged.
        for a in &args.assignments {
            for id in &a.carea_ids {
                hocr_edit::resolve_carea(&parsed, id).map_err(|e| {
                    McpError::invalid_params(
                        format!(
                            "{e} Nothing was changed. Carea ids come from get_page for \
                             this page; they change when careas are merged or split."
                        ),
                        None,
                    )
                })?;
            }
        }

        // Then check every merge, all against the original page. That is sound even
        // though a merge shifts what follows it: the groups are disjoint, so if a member
        // of one group sat between two members of another, that other group was already
        // broken and is refused here too.
        for a in &args.assignments {
            if !merges(a) {
                continue;
            }
            hocr_edit::check_careas_consecutive(&parsed, &a.carea_ids)
                .map_err(|e| McpError::invalid_params(format!("{e} Nothing was changed."), None))?;

            // A merge keeps only the first carea's id, flow and layout and drops the
            // rest without a word, so refuse before it happens when that would lose
            // something somebody chose. The user assigns layouts by hand too.
            let wanted = layout_of(a);
            for id in &a.carea_ids {
                let index = hocr_edit::resolve_carea(&parsed, id)
                    .map_err(|e| McpError::internal_error(e, None))?;
                let current = non_empty(parsed.careas[index].layout.clone());
                if let Some(kept) = current {
                    if Some(&kept) != wanted.as_ref() && !reassign {
                        return Err(McpError::invalid_params(
                            format!(
                                "Carea '{id}' already has the layout '{kept}', and \
                                 merging it into this group would discard that. Nothing \
                                 was changed. Somebody chose it, quite possibly the user \
                                 by hand -- ask before calling again with reassign true, \
                                 or leave this carea out of the group."
                            ),
                            None,
                        ));
                    }
                }
            }

            let mut flows: Vec<String> = Vec::new();
            for id in &a.carea_ids {
                let index = hocr_edit::resolve_carea(&parsed, id)
                    .map_err(|e| McpError::internal_error(e, None))?;
                if let Some(flow) = non_empty(parsed.careas[index].flow.clone()) {
                    if !flows.contains(&flow) {
                        flows.push(flow);
                    }
                }
            }
            if flows.len() > 1 && !reassign {
                return Err(McpError::invalid_params(
                    format!(
                        "The careas {:?} belong to different flows ({}), and a merge \
                         would keep only the first. Nothing was changed. Careas in \
                         different reading streams are usually not one area; if they \
                         really are, call again with reassign true and set the flow \
                         afterwards.",
                        a.carea_ids,
                        flows.join(", ")
                    ),
                    None,
                ));
            }
        }

        let mut assigned: Vec<dto::AssignedLayout> = Vec::new();
        let mut skipped: Vec<dto::SkippedLayout> = Vec::new();
        let mut merged: Vec<dto::MergedCareas> = Vec::new();
        let mut lost_unknowns: Vec<String> = Vec::new();

        for a in &args.assignments {
            let wanted = layout_of(a);

            if merges(a) {
                // What the merge is about to discard, read before it happens.
                let mut before: Vec<(String, Option<String>, Option<String>, usize)> =
                    Vec::with_capacity(a.carea_ids.len());
                for id in &a.carea_ids {
                    let index = hocr_edit::resolve_carea(&parsed, id)
                        .map_err(|e| McpError::internal_error(e, None))?;
                    let carea = &parsed.careas[index];
                    before.push((
                        carea.id.clone(),
                        non_empty(carea.layout.clone()),
                        non_empty(carea.flow.clone()),
                        carea.unknowns.len(),
                    ));
                }

                let survivor =
                    hocr_edit::merge_and_relayout(&mut parsed, &a.carea_ids, wanted.clone())
                        .map_err(|e| McpError::invalid_params(e, None))?;

                let gone: Vec<&(String, Option<String>, Option<String>, usize)> =
                    before.iter().filter(|(id, ..)| *id != survivor).collect();

                lost_unknowns.extend(
                    gone.iter()
                        .filter(|(_, _, _, unknowns)| *unknowns > 0)
                        .map(|(id, ..)| id.clone()),
                );

                merged.push(dto::MergedCareas {
                    carea_id: survivor,
                    merged_from: gone.iter().map(|(id, ..)| id.clone()).collect(),
                    layout: wanted.clone(),
                    dropped_layouts: gone
                        .iter()
                        .filter_map(|(_, layout, _, _)| layout.clone())
                        .filter(|layout| Some(layout) != wanted.as_ref())
                        .collect(),
                    dropped_flows: gone
                        .iter()
                        .filter_map(|(_, _, flow, _)| flow.clone())
                        .collect(),
                });
                continue;
            }

            for id in &a.carea_ids {
                // Resolved here rather than up front because an earlier group's merge
                // has shifted every index after it. Ids are stable; indices are not.
                let index = hocr_edit::resolve_carea(&parsed, id)
                    .map_err(|e| McpError::internal_error(e, None))?;
                let current = non_empty(parsed.careas[index].layout.clone());

                // Asking for the layout a carea already has is a no-op either way, so it
                // is neither a change nor a conflict worth reporting. A re-run over a
                // page that is already right should look quiet, not contested.
                if current == wanted {
                    continue;
                }

                if let Some(kept) = &current {
                    if !reassign {
                        skipped.push(dto::SkippedLayout {
                            carea_id: id.clone(),
                            kept: kept.clone(),
                            requested: wanted.clone(),
                        });
                        continue;
                    }
                }

                parsed.change_carea_layout(index, wanted.clone());
                assigned.push(dto::AssignedLayout {
                    carea_id: id.clone(),
                    layout: wanted.clone(),
                });
            }
        }

        let unassigned_carea_ids: Vec<String> = parsed
            .careas
            .iter()
            .filter(|c| c.layout.as_ref().map_or(true, |l| l.trim().is_empty()))
            .map(|c| c.id.clone())
            .collect();

        let mut warnings = Vec::new();
        if !merged.is_empty() {
            warnings.push(format!(
                "{} group(s) of careas were merged into one. The ids of the careas that \
                 are gone are now stale; call get_page again before acting on this page \
                 further.",
                merged.len()
            ));
        }
        let dropped_flows: Vec<String> = merged
            .iter()
            .flat_map(|m| m.dropped_flows.iter().cloned())
            .collect();
        if !dropped_flows.is_empty() {
            warnings.push(format!(
                "The merge discarded the flow(s) {} from careas that no longer exist. \
                 Tell the user, and check the surviving carea's flow.",
                dropped_flows.join(", ")
            ));
        }
        if !lost_unknowns.is_empty() {
            warnings.push(format!(
                "Carea(s) {} carried hOCR markup this editor does not understand, and it \
                 was lost in the merge.",
                lost_unknowns.join(", ")
            ));
        }
        if !skipped.is_empty() {
            warnings.push(format!(
                "{} carea(s) already had a layout and were left as they are. Somebody \
                 chose those, quite possibly the user by hand. Ask before calling again \
                 with reassign true.",
                skipped.len()
            ));
        }
        if !unassigned_carea_ids.is_empty() {
            warnings.push(format!(
                "Page '{}' still has carea(s) with no layout: {}. The page is not \
                 finished. If no layout describes one of them, the scan is usually at \
                 fault -- stop here, show the user this page in edit mode, and ask them \
                 to rework it rather than guessing.",
                page_ref.name,
                unassigned_carea_ids.join(", ")
            ));
        }

        let changed = !assigned.is_empty() || !merged.is_empty();
        if !changed {
            warnings.push(
                "Nothing needed changing, so the page was not written.".to_string(),
            );
        } else {
            parsed.page_id = page_ref.stem.clone();
            hocr_edit::persist(
                &parsed,
                &self.state.projects_dir,
                &args.machine_name,
                &page_ref.stem,
            )
            .map_err(|e| McpError::internal_error(e, None))?;
        }

        Ok(Json(dto::AssignLayoutsResult {
            machine_name: args.machine_name.clone(),
            stem: page_ref.stem.clone(),
            name: page_ref.name.clone(),
            assigned,
            merged,
            skipped,
            unassigned_carea_ids,
            changed,
            warnings,
            folio_url: Self::folio_url(&args.machine_name, "assist", &page_ref.stem),
        }))
    }

    #[tool(
        description = "Assign the project's named flows to the careas of ONE page. READ \
                       guide([\"flows\"]) BEFORE THE FIRST CALL OF A RUN: it has the \
                       procedure, what to settle with the user first, and why this pass \
                       reads different evidence from the layout pass. \
                       A flow is a reading stream through the book -- body text, \
                       footnotes, callouts, captions -- named by the user, who describes \
                       each one in prose that get_project returns. Unlike a layout, a flow \
                       is not decided from where a carea sits but from what the text in it \
                       IS. Pass every carea you have decided about on the page in one \
                       call. \
                       One entry is one group: `carea_ids` plus the flow they belong to. \
                       Without `merge`, each carea in the group simply gets the flow. With \
                       `merge` true the group is merged into a single carea which then \
                       carries it -- but a shared column is not on its own a reason to \
                       merge for a flow, since two careas in one column can be body text \
                       and a footnote. A merge keeps only the first carea's id, flow and \
                       layout and is undone only by restoring the whole page from its OCR \
                       output, so read guide([\"careas\"]) before passing it. \
                       CAREAS THAT ALREADY HAVE A FLOW ARE LEFT ALONE unless you pass \
                       reassign true, which you should only do if the user has asked for \
                       existing assignments to be changed: they assign flows by hand too, \
                       and this tool must not quietly undo that. \
                       Refusals leave the page untouched, so they are always safe to \
                       correct and retry. A group that is not contiguous in document order \
                       cannot be merged and refuses the WHOLE call, naming the careas in \
                       the way; so does a merge of careas carrying a different flow, or \
                       different layouts, unless reassign is true. \
                       The result lists the careas still without a flow; the page is only \
                       finished when that list is empty. Do not guess at a carea no flow \
                       describes -- see guide([\"stopping\"]). This tool writes the \
                       page's edited hOCR, so has_edits reads true for that page from then \
                       on."
    )]
    async fn assign_flows(
        &self,
        Parameters(args): Parameters<AssignFlowsArgs>,
    ) -> Result<Json<dto::AssignFlowsResult>, McpError> {
        // Nothing below writes to disk until the single `persist` at the end, so every
        // `?` on the way there leaves the page exactly as it was. That is what makes a
        // refused call cost nothing; do not move the write inside a loop.
        if args.assignments.is_empty() {
            return Err(McpError::invalid_params(
                "No assignments given. Pass one entry per group of careas you have \
                 decided about."
                    .to_string(),
                None,
            ));
        }

        let project = self.project(&args.machine_name)?;
        if project.flows.is_empty() {
            return Err(McpError::invalid_params(
                format!(
                    "Project '{}' declares no flows, so there is nothing to assign \
                     careas to. Flows are the user's own naming system for the reading \
                     streams of their book; ask them to set them up in the project \
                     Overview, with a description of each, before assigning any.",
                    args.machine_name
                ),
                None,
            ));
        }
        let known: Vec<&str> = project.flows.iter().map(|f| f.name.as_str()).collect();

        // Validate everything that needs no page first, cheapest and most likely wrong
        // first, so a single bad entry cannot leave half a page assigned.
        let mut seen: Vec<&str> = Vec::new();
        for (position, a) in args.assignments.iter().enumerate() {
            if a.carea_ids.is_empty() {
                return Err(McpError::invalid_params(
                    format!(
                        "Assignment {} names no careas. Each entry is one group: give at \
                         least one carea_id. Nothing was changed.",
                        position + 1
                    ),
                    None,
                ));
            }
            let wanted = a.flow.trim();
            if !wanted.is_empty() && !known.contains(&wanted) {
                return Err(McpError::invalid_params(
                    format!(
                        "'{}' is not a flow in this project, and nothing was changed. \
                         The flows are: {}. The names are the user's own and cannot be \
                         invented; if none of them describes this carea, say so rather \
                         than inventing one.",
                        a.flow,
                        known.join(", ")
                    ),
                    None,
                ));
            }
            for id in &a.carea_ids {
                if seen.contains(&id.as_str()) {
                    return Err(McpError::invalid_params(
                        format!(
                            "Carea '{id}' appears twice in assignments, so it is unclear \
                             which flow you meant. Nothing was changed."
                        ),
                        None,
                    ));
                }
                seen.push(id.as_str());
            }
        }

        let (page_ref, _page) = self.resolve(&args.machine_name, &args.page)?;

        // Move the user's view first, so they watch the page change. Assist is the mode
        // built for flow work across pages. A view that will not move is no reason to
        // refuse the edit.
        let _ = self.focus_on(&args.machine_name, &page_ref.stem, "assist");

        let mut parsed = self.parse_page(&args.machine_name, &page_ref.stem)?;
        let reassign = args.reassign.unwrap_or(false);

        // Every id has to resolve before anything moves, since one stale id in the last
        // entry would otherwise be found only after the earlier ones had been merged.
        for a in &args.assignments {
            for id in &a.carea_ids {
                hocr_edit::resolve_carea(&parsed, id).map_err(|e| {
                    McpError::invalid_params(
                        format!(
                            "{e} Nothing was changed. Carea ids come from get_page for \
                             this page; they change when careas are merged or split."
                        ),
                        None,
                    )
                })?;
            }
        }

        // Then check every merge, all against the original page. That is sound even
        // though a merge shifts what follows it: the groups are disjoint, so if a member
        // of one group sat between two members of another, that other group was already
        // broken and is refused here too.
        for a in &args.assignments {
            if !flow_merges(a) {
                continue;
            }
            hocr_edit::check_careas_consecutive(&parsed, &a.carea_ids)
                .map_err(|e| McpError::invalid_params(format!("{e} Nothing was changed."), None))?;

            // A merge keeps only the first carea's id, flow and layout and drops the
            // rest without a word, so refuse before it happens when that would lose
            // something somebody chose. The user assigns flows by hand too.
            let wanted = flow_of(a);
            for id in &a.carea_ids {
                let index = hocr_edit::resolve_carea(&parsed, id)
                    .map_err(|e| McpError::internal_error(e, None))?;
                let current = non_empty(parsed.careas[index].flow.clone());
                if let Some(kept) = current {
                    if Some(&kept) != wanted.as_ref() && !reassign {
                        return Err(McpError::invalid_params(
                            format!(
                                "Carea '{id}' already has the flow '{kept}', and merging \
                                 it into this group would discard that. Nothing was \
                                 changed. Somebody chose it, quite possibly the user by \
                                 hand -- ask before calling again with reassign true, or \
                                 leave this carea out of the group."
                            ),
                            None,
                        ));
                    }
                }
            }

            let mut layouts: Vec<String> = Vec::new();
            for id in &a.carea_ids {
                let index = hocr_edit::resolve_carea(&parsed, id)
                    .map_err(|e| McpError::internal_error(e, None))?;
                if let Some(layout) = non_empty(parsed.careas[index].layout.clone()) {
                    if !layouts.contains(&layout) {
                        layouts.push(layout);
                    }
                }
            }
            if layouts.len() > 1 && !reassign {
                return Err(McpError::invalid_params(
                    format!(
                        "The careas {:?} belong to different layouts ({}), and a merge \
                         would keep only the first. Nothing was changed. Careas in \
                         different areas of the page are usually not one stretch of one \
                         stream; if they really are, call again with reassign true and \
                         set the layout afterwards.",
                        a.carea_ids,
                        layouts.join(", ")
                    ),
                    None,
                ));
            }
        }

        let mut assigned: Vec<dto::AssignedFlow> = Vec::new();
        let mut skipped: Vec<dto::SkippedFlow> = Vec::new();
        let mut merged: Vec<dto::MergedCareasForFlow> = Vec::new();
        let mut lost_unknowns: Vec<String> = Vec::new();

        for a in &args.assignments {
            let wanted = flow_of(a);

            if flow_merges(a) {
                // What the merge is about to discard, read before it happens.
                let mut before: Vec<(String, Option<String>, Option<String>, usize)> =
                    Vec::with_capacity(a.carea_ids.len());
                for id in &a.carea_ids {
                    let index = hocr_edit::resolve_carea(&parsed, id)
                        .map_err(|e| McpError::internal_error(e, None))?;
                    let carea = &parsed.careas[index];
                    before.push((
                        carea.id.clone(),
                        non_empty(carea.flow.clone()),
                        non_empty(carea.layout.clone()),
                        carea.unknowns.len(),
                    ));
                }

                let survivor = hocr_edit::merge_and_reflow(&mut parsed, &a.carea_ids, wanted.clone())
                    .map_err(|e| McpError::invalid_params(e, None))?;

                let gone: Vec<&(String, Option<String>, Option<String>, usize)> =
                    before.iter().filter(|(id, ..)| *id != survivor).collect();

                lost_unknowns.extend(
                    gone.iter()
                        .filter(|(_, _, _, unknowns)| *unknowns > 0)
                        .map(|(id, ..)| id.clone()),
                );

                merged.push(dto::MergedCareasForFlow {
                    carea_id: survivor,
                    merged_from: gone.iter().map(|(id, ..)| id.clone()).collect(),
                    flow: wanted.clone(),
                    dropped_flows: gone
                        .iter()
                        .filter_map(|(_, flow, _, _)| flow.clone())
                        .filter(|flow| Some(flow) != wanted.as_ref())
                        .collect(),
                    dropped_layouts: gone
                        .iter()
                        .filter_map(|(_, _, layout, _)| layout.clone())
                        .collect(),
                });
                continue;
            }

            for id in &a.carea_ids {
                // Resolved here rather than up front because an earlier group's merge
                // has shifted every index after it. Ids are stable; indices are not.
                let index = hocr_edit::resolve_carea(&parsed, id)
                    .map_err(|e| McpError::internal_error(e, None))?;
                let current = non_empty(parsed.careas[index].flow.clone());

                // Asking for the flow a carea already has is a no-op either way, so it
                // is neither a change nor a conflict worth reporting. A re-run over a
                // page that is already right should look quiet, not contested.
                if current == wanted {
                    continue;
                }

                if let Some(kept) = &current {
                    if !reassign {
                        skipped.push(dto::SkippedFlow {
                            carea_id: id.clone(),
                            kept: kept.clone(),
                            requested: wanted.clone(),
                        });
                        continue;
                    }
                }

                parsed.change_carea_flow(index, wanted.clone());
                assigned.push(dto::AssignedFlow {
                    carea_id: id.clone(),
                    flow: wanted.clone(),
                });
            }
        }

        let unassigned_carea_ids: Vec<String> = parsed
            .careas
            .iter()
            .filter(|c| c.flow.as_ref().map_or(true, |f| f.trim().is_empty()))
            .map(|c| c.id.clone())
            .collect();

        let mut warnings = Vec::new();
        if !merged.is_empty() {
            warnings.push(format!(
                "{} group(s) of careas were merged into one. The ids of the careas that \
                 are gone are now stale; call get_page again before acting on this page \
                 further.",
                merged.len()
            ));
        }
        let dropped_layouts: Vec<String> = merged
            .iter()
            .flat_map(|m| m.dropped_layouts.iter().cloned())
            .collect();
        if !dropped_layouts.is_empty() {
            warnings.push(format!(
                "The merge discarded the layout(s) {} from careas that no longer exist. \
                 Tell the user, and check the surviving carea's layout.",
                dropped_layouts.join(", ")
            ));
        }
        if !lost_unknowns.is_empty() {
            warnings.push(format!(
                "Carea(s) {} carried hOCR markup this editor does not understand, and it \
                 was lost in the merge.",
                lost_unknowns.join(", ")
            ));
        }
        if !skipped.is_empty() {
            warnings.push(format!(
                "{} carea(s) already had a flow and were left as they are. Somebody \
                 chose those, quite possibly the user by hand. Ask before calling again \
                 with reassign true.",
                skipped.len()
            ));
        }
        if !unassigned_carea_ids.is_empty() {
            warnings.push(format!(
                "Page '{}' still has carea(s) with no flow: {}. The page is not \
                 finished. If no flow describes one of them, either the user has not \
                 described that stream yet or the scan is at fault -- stop here, show \
                 the user this page in edit mode, and ask them rather than guessing.",
                page_ref.name,
                unassigned_carea_ids.join(", ")
            ));
        }

        let changed = !assigned.is_empty() || !merged.is_empty();
        if !changed {
            warnings.push("Nothing needed changing, so the page was not written.".to_string());
        } else {
            parsed.page_id = page_ref.stem.clone();
            hocr_edit::persist(
                &parsed,
                &self.state.projects_dir,
                &args.machine_name,
                &page_ref.stem,
            )
            .map_err(|e| McpError::internal_error(e, None))?;
        }

        Ok(Json(dto::AssignFlowsResult {
            machine_name: args.machine_name.clone(),
            stem: page_ref.stem.clone(),
            name: page_ref.name.clone(),
            assigned,
            merged,
            skipped,
            unassigned_carea_ids,
            changed,
            warnings,
            folio_url: Self::folio_url(&args.machine_name, "assist", &page_ref.stem),
        }))
    }

    #[tool(
        description = "Correct what one or more words on a page say. Read \
                       guide([\"ocr-correction\"]) before the first call of a run. \
                       This changes a book: \
                       it writes the page's edited hOCR, so has_edits reads true for that \
                       page from then on. The word keeps its box and its language, so \
                       this is the tool for a word the recogniser misread, not for one it \
                       split in two or put in the wrong place. Each word also takes a \
                       wconf, 0 to 100: your own confidence in the reading you are \
                       sending, so send 100 for a word the scan plainly says and less \
                       where you are reading a damaged one and want the doubt recorded. \
                       Omitting it leaves Tesseract's figure, which measures the text you \
                       have just replaced. Word ids come from get_page with \
                       include_words, \
                       and they go stale: merging or rescanning words renumbers them, so \
                       read the page again after any write rather than reusing a list. \
                       Empty text is refused, because a blanked word stays in the page \
                       where nobody can see it; remove_items with kind 'word' is how a \
                       word goes away. \
                       Send a page's corrections in one call. If any word in the call is \
                       refused, none of them is changed, so a refusal is always safe to \
                       correct and retry. Retype only what the scan actually says, \
                       checked against get_block_image -- not what the sentence ought to \
                       say. A plausible word that is not the printed one is worse than a \
                       visible OCR error, because nothing downstream will ever flag it."
    )]
    async fn change_word_texts(
        &self,
        Parameters(args): Parameters<ChangeWordTextsArgs>,
    ) -> Result<Json<dto::ChangeWordTextsResult>, McpError> {
        if args.words.is_empty() {
            return Err(McpError::invalid_params(
                "No words given. Pass each word's id and the text it should have."
                    .to_string(),
                None,
            ));
        }

        let changes: Vec<hocr_edit::WordTextChange> = args
            .words
            .iter()
            .map(|w| hocr_edit::WordTextChange {
                word_id: w.word_id.clone(),
                text: w.text.clone(),
                wconf: w.wconf,
            })
            .collect();

        let (page_ref, words, changed) =
            self.edit_page(&args.machine_name, &args.page, |parsed| {
                let applied = hocr_edit::change_word_texts(parsed, &changes).map_err(|e| {
                    // Where the id came from is the right advice only when the id is what
                    // was wrong. Appended to a refusal about empty text or a confidence
                    // outside 0 to 100 it would send the caller back to get_page over a
                    // figure it can simply correct. The two phrases are resolve_word's
                    // own wordings, which is why matching on them is safe here.
                    let about_an_id = e.contains("is not a word") || e.contains("No element");
                    let message = if about_an_id {
                        format!("{e} {}", Self::where_ids_come_from(hocr_edit::ItemKind::Word))
                    } else {
                        e
                    };
                    McpError::invalid_params(message, None)
                })?;
                let changed = applied.iter().any(|a| a.changed);
                Ok((applied, changed))
            })?;

        let mut warnings = Vec::new();
        if !changed {
            warnings.push(
                "Every word already said what you asked for, at the confidence you \
                 gave, so the page was not written."
                    .to_string(),
            );
        }

        Ok(Json(dto::ChangeWordTextsResult {
            machine_name: args.machine_name.clone(),
            stem: page_ref.stem.clone(),
            name: page_ref.name.clone(),
            words: words
                .into_iter()
                .map(|a| dto::ChangedWord {
                    word_id: a.word_id,
                    text: a.text,
                    previous_text: a.previous_text,
                    wconf: a.wconf,
                    previous_wconf: a.previous_wconf,
                    changed: a.changed,
                })
                .collect(),
            changed,
            warnings,
            folio_url: Self::folio_url(&args.machine_name, "edit", &page_ref.stem),
        }))
    }

    #[tool(
        description = "Remove elements from a page: words, lines, blocks or careas. This \
                       changes a book: it writes the page's edited hOCR, so has_edits \
                       reads true for that page from then on, and there is no undo -- the \
                       only way back is restoring the page from its OCR output, which \
                       loses every other edit on it. Say which tier you mean in kind, and \
                       pass ids of that tier only: an id of another tier, or one that is \
                       not on the page, refuses the whole call and removes nothing, so a \
                       refusal is always safe to correct and retry. Removing the last \
                       child of an element removes that element too, and it cascades -- a \
                       line's last word takes the line, that block's last line takes the \
                       block, that carea's last block takes the carea. Emptying something \
                       is therefore a way to delete it by accident; the answer reports \
                       under 'cascaded' whatever went that you did not name, and every id \
                       you read before the call is stale after it. What each tier is for: \
                       words for text the recogniser invented out of specks, stains or \
                       page furniture, never for a word it merely misread, which \
                       change_word_texts corrects in place; lines for a whole row of such; \
                       blocks for a paragraph-level element that is not text at all, a \
                       rule or a margin number or a scanning artefact; careas for a column \
                       or band that is not part of the book's text. A carea holds the most \
                       and is the least recoverable, so say which careas you mean and why \
                       before you call. Ids come from get_page: block and carea ids by \
                       default, line ids with include_lines, word ids with include_words."
    )]
    async fn remove_items(
        &self,
        Parameters(args): Parameters<RemoveItemsArgs>,
    ) -> Result<Json<dto::RemoveItemsResult>, McpError> {
        let kind = Self::item_kind(&args.kind)?;

        if args.item_ids.is_empty() {
            return Err(McpError::invalid_params(
                format!(
                    "No {} ids given. Pass the ids of the {} to remove.",
                    kind.as_str(),
                    kind.plural()
                ),
                None,
            ));
        }

        let (page_ref, removal, changed) =
            self.edit_page(&args.machine_name, &args.page, |parsed| {
                let out =
                    hocr_edit::remove_items(parsed, kind, &args.item_ids).map_err(|e| {
                        McpError::invalid_params(
                            format!("{e} {}", Self::where_ids_come_from(kind)),
                            None,
                        )
                    })?;
                let changed = !out.removed.is_empty();
                Ok((out, changed))
            })?;

        let mut warnings = removal.warnings;
        if !changed {
            warnings.push("Nothing was removed, so the page was not written.".to_string());
        }

        Ok(Json(dto::RemoveItemsResult {
            machine_name: args.machine_name.clone(),
            stem: page_ref.stem.clone(),
            name: page_ref.name.clone(),
            kind: kind.as_str().to_string(),
            removed: removal.removed,
            cascaded: removal.cascaded,
            changed,
            warnings,
            folio_url: Self::folio_url(&args.machine_name, "edit", &page_ref.stem),
        }))
    }

    #[tool(
        description = "Rearrange one page's containers by declaring what they are to \
                       hold, rather than nudging one element at a time: 'par_1_7 holds \
                       line_1_3, line_1_4 and line_1_22' both fills par_1_7 and takes \
                       apart whatever line_1_22 was in. Content is put in new frames and \
                       never altered -- every word keeps its text, its confidence and its \
                       box -- so this neither deletes (remove_items) nor retypes \
                       (change_word_texts). Say in kind which tier holds the content you \
                       are moving: carea to move blocks between careas, block to move \
                       lines between blocks, line to move words between lines, page to put \
                       the careas themselves in a new order. The arrangement lists that \
                       tier's containers in reading order: a bare id is one left exactly \
                       as it is, an object is one being rebuilt, an object with no id is a \
                       new one whose id the page mints. Once an arrangement moves anything \
                       out of a container, it must say where every one of that \
                       container's other contents goes -- a shuffle is a permutation, and \
                       an unaccounted element refuses the whole call and writes nothing, \
                       so a refusal is always safe to correct and retry. An emptied \
                       container is dissolved unless you pass keep_empty, which leaves it \
                       on the page as a frame -- its box with nothing in it -- for a \
                       region you mean to have rescanned; that and the reading order are \
                       the only things a shuffle destroys, and there is no undo. READ \
                       guide([\"shuffling\"]) BEFORE THE FIRST CALL OF A RUN: it has what \
                       to settle with the user first, and what a dissolved container takes \
                       with it. Ids come from get_page: block and carea ids by default, line ids with \
                       include_lines, word ids with include_words."
    )]
    async fn shuffle(
        &self,
        Parameters(args): Parameters<ShuffleArgs>,
    ) -> Result<Json<dto::ShuffleResult>, McpError> {
        let kind = Self::container_kind(&args.kind)?;
        let entries: Vec<shuffle::Entry> = args
            .arrangement
            .iter()
            .map(|entry| match entry {
                ArrangementEntry::Untouched(id) => shuffle::Entry {
                    id: Some(id.clone()),
                    children: None,
                },
                ArrangementEntry::Rebuilt(c) => shuffle::Entry {
                    id: c.id.clone(),
                    children: c.children.clone(),
                },
            })
            .collect();

        let keep_empty = args.keep_empty.unwrap_or(false);
        let (page_ref, out, _) = self.edit_page(&args.machine_name, &args.page, |parsed| {
            let out = shuffle::shuffle(parsed, kind, &entries, keep_empty).map_err(|e| {
                McpError::invalid_params(
                    format!("{e} {}", Self::where_ids_come_from(kind.child_kind())),
                    None,
                )
            })?;
            let changed = out.changed;
            Ok((out, changed))
        })?;

        let mut warnings = out.warnings;
        if !out.changed {
            warnings.push(
                "This arrangement is how the page already read, so nothing moved and the \
                 page was not written."
                    .to_string(),
            );
        }

        Ok(Json(dto::ShuffleResult {
            machine_name: args.machine_name.clone(),
            stem: page_ref.stem.clone(),
            name: page_ref.name.clone(),
            kind: out.kind.as_str().to_string(),
            containers: out
                .containers
                .into_iter()
                .map(|c| dto::ShuffledContainer {
                    id: c.id,
                    children: c.children,
                    bbox: c.bbox,
                    minted: c.minted,
                })
                .collect(),
            dissolved: out.dissolved,
            minted: out.minted,
            moved: out.moved,
            changed: out.changed,
            warnings,
            folio_url: Self::folio_url(&args.machine_name, "edit", &page_ref.stem),
        }))
    }

    #[tool(
        description = "List a project's work items: the queue the user and you \
                       share, which guide([\"work-items\"]) describes in full. \
                       An item is something to be done on a book, a page \
                       or a section -- a message, a note, a page to rescan, \
                       markup to fix, a word neither of you can read. Call this \
                       at the start of a session to see what is outstanding, and \
                       with audience 'agent' to find what the user has left for \
                       you. Defaults to open items only; pass status 'all' for \
                       the record of what has been dealt with. Each item reports \
                       both the page's scan stem and its printed name: say the \
                       printed name to the user, pass the stem to tools."
    )]
    async fn list_work_items(
        &self,
        Parameters(args): Parameters<ListWorkItemsArgs>,
    ) -> Result<Json<dto::WorkItemList>, McpError> {
        self.project(&args.machine_name)?;

        let status = match args.status.as_deref() {
            None => Some(WorkStatus::Open),
            Some(s) if s.trim() == "all" => None,
            Some(s) => Some(parse_work_status(s)?),
        };
        let scope = match args.scope.as_deref() {
            Some(s) => Some(parse_work_scope(s)?),
            None => None,
        };
        let kind = match args.kind.as_deref() {
            Some(k) => Some(parse_work_kind(k)?),
            None => None,
        };
        let audience = match args.audience.as_deref() {
            Some(a) => Some(parse_work_audience(a)?),
            None => None,
        };
        // Resolved, so filtering by the printed name the user said works.
        let page = match &args.page {
            Some(query) => Some(self.resolve(&args.machine_name, query)?.0.stem),
            None => None,
        };

        let db = worknotes::read(&self.state, &args.machine_name).map_err(work_error)?;
        let (open_total, open_for_agent) = Self::work_counts(&db.items);

        let matching: Vec<&WorkItem> = db
            .items
            .iter()
            .filter(|item| status.map_or(true, |s| item.status == s))
            .filter(|item| scope.map_or(true, |s| item.target.scope == s))
            .filter(|item| kind.map_or(true, |k| item.kind == k))
            .filter(|item| audience.map_or(true, |a| item.audience == a))
            .filter(|item| {
                page.as_ref()
                    .map_or(true, |stem| item.target.page.as_deref() == Some(stem.as_str()))
            })
            .collect();

        let limit = args.limit.unwrap_or(50).min(200).max(1);
        let names = self.page_names(&args.machine_name);
        let items: Vec<dto::WorkItemView> = matching
            .iter()
            .take(limit)
            .map(|item| self.work_view(&args.machine_name, item, &names))
            .collect();

        let mut warnings = Vec::new();
        if matching.len() > items.len() {
            warnings.push(format!(
                "{} items matched and the first {} are here. Narrow the filter, by page \
                 or kind, rather than raising the limit to read a whole book's queue at \
                 once.",
                matching.len(),
                items.len()
            ));
        }

        Ok(Json(dto::WorkItemList {
            machine_name: args.machine_name,
            matched: matching.len(),
            items,
            open_total,
            open_for_agent,
            warnings,
        }))
    }

    #[tool(
        description = "File work items for the user: the way to hand back what \
                       you cannot or should not do yourself. Read \
                       guide([\"work-items\"]) for what makes an item usable to \
                       somebody who has not read your conversation. \
                       This is how a sweep ends. 'Find all pages where the paragraphs look \
                       discontinuous and mark them for me' is this tool, once, \
                       with every page in the one call. \
                       Leave an item rather than guessing. A carea no layout \
                       describes, a word the scan will not yield, a page whose \
                       boxes are plainly wrong: these are the user's to decide, \
                       and an item is how they find the page again without \
                       reading back through your conversation. Say in the body \
                       what you tried and what you think is wrong, written for \
                       somebody who has not been talking to you. \
                       Send an excerpt with anything that names element ids: ids \
                       are renumbered by any merge, split or rescan, so by the \
                       time the user gets to the item its ids may point at \
                       nothing, and the excerpt is then all that says what the \
                       item was about. \
                       This writes no page and changes no book -- it adds to a \
                       list. Tell the user how many items you filed and where to \
                       find them; items nobody is told about are items nobody \
                       works."
    )]
    async fn add_work_items(
        &self,
        Parameters(args): Parameters<AddWorkItemsArgs>,
    ) -> Result<Json<dto::AddWorkItemsResult>, McpError> {
        self.project(&args.machine_name)?;

        if args.items.is_empty() {
            return Err(McpError::invalid_params(
                "No items given. Pass at least one; pass every item from this run in the \
                 same call."
                    .to_string(),
                None,
            ));
        }

        // Every page is resolved, and every kind and scope parsed, before the
        // file is touched at all: a bad entry in a long batch must cost nothing.
        let batched = args.items.len() > 1;
        let mut proposed = Vec::with_capacity(args.items.len());
        for (position, entry) in args.items.iter().enumerate() {
            proposed.push(self.new_work_item(&args.machine_name, entry).map_err(|e| {
                if !batched {
                    return e;
                }
                McpError::invalid_params(
                    format!(
                        "Item {} of this call was refused, so NOTHING was filed: {}",
                        position + 1,
                        e.message
                    ),
                    None,
                )
            })?);
        }

        let author = Actor::agent(args.agent_label.clone());
        let (created, open_total) =
            worknotes::with_worknotes(&self.state, &args.machine_name, |db| {
                let created = worknotes::add(db, proposed, author)?;
                let (open_total, _) = Self::work_counts(&db.items);
                Ok(((created, open_total), true))
            })
            .map_err(work_error)?;

        let names = self.page_names(&args.machine_name);
        let mut warnings = Vec::new();

        let without_excerpt: Vec<&str> = created
            .iter()
            .filter(|item| !item.target.element_ids.is_empty() && item.excerpt.is_none())
            .map(|item| item.id.as_str())
            .collect();
        if !without_excerpt.is_empty() {
            warnings.push(format!(
                "Item(s) {} name element ids but carry no excerpt. hOCR ids are renumbered \
                 by any merge, split or rescan, so these may point at nothing by the time \
                 the user reads them. Add the text with update_work_item.",
                without_excerpt.join(", ")
            ));
        }

        let unnamed_pages: Vec<&str> = created
            .iter()
            .filter(|item| {
                item.target
                    .page
                    .as_ref()
                    .map_or(false, |stem| {
                        names.get(stem).map_or(true, |name| name.trim().is_empty())
                    })
            })
            .map(|item| item.id.as_str())
            .collect();
        if !unnamed_pages.is_empty() {
            warnings.push(format!(
                "Item(s) {} are on pages with no printed page name, so you can only refer \
                 to those pages by their scan stem when you tell the user about them.",
                unnamed_pages.join(", ")
            ));
        }

        Ok(Json(dto::AddWorkItemsResult {
            created: created
                .iter()
                .map(|item| self.work_view(&args.machine_name, item, &names))
                .collect(),
            open_total,
            warnings,
            work_url: format!("/projects/{}/work", args.machine_name),
            machine_name: args.machine_name,
        }))
    }

    #[tool(
        description = "Close a work item, or with reopen true open it again. \
                       Close an item when the thing it asked for has actually \
                       been done -- not when you have decided it does not \
                       matter. Send a note saying what you did: the item is the \
                       only place the user will look for that, and an item that \
                       went from open to done with nothing said is indis\
                       tinguishable from one that was dismissed. \
                       You may close an item the user wrote; that is the point \
                       of the queue. It records that you were the one who closed \
                       it, so they can see what happened, but say so in your \
                       reply to them as well."
    )]
    async fn complete_work_item(
        &self,
        Parameters(args): Parameters<CompleteWorkItemArgs>,
    ) -> Result<Json<dto::WorkItemResult>, McpError> {
        self.project(&args.machine_name)?;

        let reopen = args.reopen.unwrap_or(false);
        let status = if reopen { WorkStatus::Open } else { WorkStatus::Done };
        let actor = Actor::agent(args.agent_label.clone());
        let note = args.note.clone();

        let item = worknotes::with_worknotes(&self.state, &args.machine_name, |db| {
            let mut item = worknotes::set_status(db, &args.item_id, status, actor.clone())?;
            if let Some(text) = note.as_deref() {
                if !text.trim().is_empty() {
                    item = worknotes::append_reply(db, &args.item_id, actor.clone(), text)?;
                }
            }
            Ok((item, true))
        })
        .map_err(work_error)?;

        let mut warnings = Vec::new();
        if item.author.by == crate::routes::projects::models::Worker::Human && note.is_none() {
            warnings.push(format!(
                "{} was written by the user and you closed it without a note, so they \
                 have no way of knowing what you did. Add one with reply_to_work_item.",
                item.id
            ));
        }
        if !reopen && item.kind == WorkItemKind::InterpretWord && item.replies.is_empty() {
            warnings.push(format!(
                "{} asked the user to read a word and was closed with no answer on it. If \
                 the word is still unread, reopen the item rather than leaving the page \
                 with a reading nobody confirmed.",
                item.id
            ));
        }

        let names = self.page_names(&args.machine_name);
        Ok(Json(dto::WorkItemResult {
            item: self.work_view(&args.machine_name, &item, &names),
            warnings,
            machine_name: args.machine_name,
        }))
    }

    #[tool(
        description = "Say something on an existing work item. This is how you \
                       answer the user without touching what they wrote, and how \
                       you add to an item of your own after the fact. It is also \
                       where you read their answer to an interpret_word \
                       question: call list_work_items and look at that item's \
                       replies."
    )]
    async fn reply_to_work_item(
        &self,
        Parameters(args): Parameters<ReplyWorkItemArgs>,
    ) -> Result<Json<dto::WorkItemResult>, McpError> {
        self.project(&args.machine_name)?;

        let actor = Actor::agent(args.agent_label.clone());
        let item = worknotes::with_worknotes(&self.state, &args.machine_name, |db| {
            let item = worknotes::append_reply(db, &args.item_id, actor, &args.text)?;
            Ok((item, true))
        })
        .map_err(work_error)?;

        let names = self.page_names(&args.machine_name);
        Ok(Json(dto::WorkItemResult {
            item: self.work_view(&args.machine_name, &item, &names),
            warnings: vec![],
            machine_name: args.machine_name,
        }))
    }

    #[tool(
        description = "Change a work item's wording, its element ids or who it \
                       is waiting on. Only the fields you pass are touched. \
                       Use it to re-point an item whose ids went stale after a \
                       page was reworked, or to add the excerpt you should have \
                       sent with it. \
                       AN ITEM THE USER WROTE IS THEIRS. Reply to it rather than \
                       rewriting it, unless they have asked you to change it: a \
                       note of theirs that now says something else, in their own \
                       list, is worse than a wrong note, because they will read \
                       it as their own. Before changing any item you did not \
                       write, say which item it is and what you are about to \
                       change it to, and let the user answer."
    )]
    async fn update_work_item(
        &self,
        Parameters(args): Parameters<UpdateWorkItemArgs>,
    ) -> Result<Json<dto::WorkItemResult>, McpError> {
        self.project(&args.machine_name)?;

        if args.title.is_none()
            && args.body.is_none()
            && args.excerpt.is_none()
            && args.element_ids.is_none()
            && args.audience.is_none()
        {
            return Err(McpError::invalid_params(
                "Nothing to change: pass at least one of title, body, excerpt, \
                 element_ids or audience."
                    .to_string(),
                None,
            ));
        }

        let audience = match args.audience.as_deref() {
            Some(name) => Some(parse_work_audience(name)?),
            None => None,
        };

        let item = worknotes::with_worknotes(&self.state, &args.machine_name, |db| {
            // The ids replace the old set, so the target has to be built from
            // the item as it stands: a patch that named ids alone would
            // otherwise lose the page.
            let current = db
                .items
                .iter()
                .find(|i| i.id == args.item_id)
                .ok_or_else(|| {
                    WorkError::NotFound(format!(
                        "No work item '{}' in this project. list_work_items gives the ones \
                         that exist.",
                        args.item_id
                    ))
                })?;

            let target = args.element_ids.clone().map(|ids| WorkTarget {
                element_ids: ids,
                ..current.target.clone()
            });

            let item = worknotes::patch(
                db,
                &args.item_id,
                WorkItemPatch {
                    title: args.title.clone(),
                    body: args.body.clone(),
                    excerpt: args.excerpt.clone(),
                    target,
                    audience,
                    status: None,
                },
                Actor::agent(None),
            )?;
            Ok((item, true))
        })
        .map_err(work_error)?;

        let mut warnings = Vec::new();
        if item.author.by == crate::routes::projects::models::Worker::Human {
            warnings.push(format!(
                "{} was written by the user, and you have just rewritten it. Tell them \
                 exactly what you changed.",
                item.id
            ));
        }

        let names = self.page_names(&args.machine_name);
        Ok(Json(dto::WorkItemResult {
            item: self.work_view(&args.machine_name, &item, &names),
            warnings,
            machine_name: args.machine_name,
        }))
    }

    #[tool(
        description = "Delete a work item. \
                       This is the one action here that leaves nothing behind: \
                       there is no history on work items and no undo, so a \
                       deleted item exists only in this tool's answer, which \
                       returns it in full. If you delete the wrong one, file it \
                       again from those fields immediately, before anything \
                       else; it will come back with a new id. \
                       Name the item and say what it says before you delete it, \
                       and delete an item the user wrote only when they have \
                       asked you to. Closing an item is almost always what is \
                       wanted instead: a done item is the record that the work \
                       happened, and deleting it erases that. Tidying a queue \
                       is the user's job, not yours."
    )]
    async fn delete_work_item(
        &self,
        Parameters(args): Parameters<DeleteWorkItemArgs>,
    ) -> Result<Json<dto::DeletedWorkItemResult>, McpError> {
        self.project(&args.machine_name)?;

        let item = worknotes::with_worknotes(&self.state, &args.machine_name, |db| {
            let item = worknotes::remove(db, &args.item_id)?;
            Ok((item, true))
        })
        .map_err(work_error)?;

        let mut warnings = vec![format!(
            "{} is gone and nothing else holds a copy of it. The fields in this answer are \
             the only way back.",
            item.id
        )];
        if item.author.by == crate::routes::projects::models::Worker::Human {
            warnings.push(
                "The user wrote this item. Tell them it is gone and what it said."
                    .to_string(),
            );
        }
        if item.status == WorkStatus::Open {
            warnings.push(
                "It was still open, so whatever it asked for has not been recorded as \
                 done anywhere."
                    .to_string(),
            );
        }

        let names = self.page_names(&args.machine_name);
        Ok(Json(dto::DeletedWorkItemResult {
            deleted: self.work_view(&args.machine_name, &item, &names),
            warnings,
            machine_name: args.machine_name,
        }))
    }

    #[tool(
        description = "Stop steering the user's browser and clear the 'agent is driving' \
                       indicator. Call this when you have finished a run of page work."
    )]
    async fn release_focus(&self) -> Result<String, McpError> {
        let mut guard = self
            .state
            .agent_focus
            .write()
            .map_err(|_| McpError::internal_error("focus lock poisoned", None))?;
        *guard = None;
        Ok("Focus released; the user is back in control of the view.".to_string())
    }

    // ── STRUCTURE ────────────────────────────────────────────────────────────

    #[tool(
        description = "List a book's structure tree: every section and flow, in reading \
                       order, with both of its addresses. path_full ('ch4.main.sec2') is \
                       the machine path and identifies a section -- every structure tool \
                       takes it. path_coded ('4.2') is the human path, composed from the \
                       codes: safe to read back to the user and to accept from them, but \
                       not an identity, since renumbering a book moves it. The answer also \
                       reports what the tree currently breaks, under 'problems', and the \
                       flow names this book allows. Read it before any structure edit: a \
                       sweep's job is to settle what those problems name. \
                       guide([\"structure\"]) describes the tree and the passes over it."
    )]
    async fn list_sections(
        &self,
        Parameters(args): Parameters<structure::ListSectionsArgs>,
    ) -> Result<Json<structure::SectionList>, McpError> {
        let project = self.project(&args.machine_name)?;
        let db = self.structure_db(&args.machine_name)?;

        let under = args.under.as_deref();
        if let Some(path) = under {
            if structure_paths::find(&db, path).is_none() {
                return Err(McpError::invalid_params(
                    format!("No section at '{path}'. Call list_sections with no 'under' to see the tree."),
                    None,
                ));
            }
        }

        let sections = structure_paths::walk(&db, &project)
            .into_iter()
            .filter(|row| match under {
                None => true,
                Some(path) => {
                    row.path_full == path || row.path_full.starts_with(&format!("{path}."))
                }
            })
            .map(|row| structure::SectionEntry {
                path_full: row.path_full,
                path_coded: row.path_coded,
                depth: row.depth,
                kind: row.section.kind.as_str().to_string(),
                is_flow: row.is_flow,
                is_default_flow: row.is_default_flow,
                number_code: row.section.number_code.clone(),
                title: row.section.title.clone(),
                pure_title: row.section.pure_title.clone(),
                title_prefix: row.section.title_prefix.clone(),
                subsection_type: match row.section.subsection_type {
                    SubsectionType::Flows => "flows".to_string(),
                    SubsectionType::Sections => "sections".to_string(),
                },
                subsection_default_flow: row.section.subsection_default_flow.clone(),
                headline: row
                    .section
                    .headline
                    .as_ref()
                    .map(|h| structure::SectionHeadlineEntry {
                        page: h.page.clone(),
                        block_id: h.block_id.clone(),
                    }),
                is_orphaned: row.section.is_orphaned,
            })
            .collect();

        Ok(Json(structure::SectionList {
            machine_name: args.machine_name.clone(),
            sections,
            problems: structure_validate::validate(&db, &project)
                .iter()
                .map(structure::ProblemEntry::from)
                .collect(),
            flow_names: project.flows.iter().map(|f| f.name.clone()).collect(),
            default_flow_name: project.default_flow_name().map(str::to_string),
        }))
    }

    #[tool(
        description = "Write sections' names and codes: one entry per section, each with \
                       its own values, all in one call. Takes path_full from \
                       list_sections, not a coded path; a section named twice, or one the \
                       book does not hold, refuses the whole call. number_code is the bare \
                       code the section contributes -- 'IV', never 'Chapter IV', since \
                       codes are joined with dots. Fields you leave out are not touched, \
                       and a field that already has a value is left alone and reported \
                       under 'skipped' unless you pass reassign: the user corrects by hand \
                       what a sweep could not place, so say back which reading of their \
                       wording you chose before running a range. Renaming path_id moves \
                       that section's machine address and every descendant's, so it always \
                       needs reassign; the coded paths are untouched by it. Setting \
                       subsection_type to 'flows' is not a relabelling -- it creates the \
                       book's default track and moves the existing children down into it, \
                       which changes their path_full and no coded path. For codes across a \
                       whole level use number_sections instead of listing every section \
                       here. The guide topic 'structure' covers how to work a book over \
                       several calls."
    )]
    async fn change_section_properties(
        &self,
        Parameters(args): Parameters<structure::ChangeSectionPropertiesArgs>,
    ) -> Result<Json<structure::StructureEditResult>, McpError> {
        let project = self.project(&args.machine_name)?;
        let mut db = self.structure_db(&args.machine_name)?;

        let mut edits = Vec::with_capacity(args.sections.len());
        for entry in &args.sections {
            edits.push(structure_edit::SectionEdit {
                path_full: entry.path_full.clone(),
                props: structure_edit::SectionProperties {
                    path_id: entry.path_id.clone(),
                    number_code: entry.number_code.clone(),
                    title: entry.title.clone(),
                    pure_title: entry.pure_title.clone(),
                    title_prefix: entry.title_prefix.clone(),
                },
                subsection_type: parse_subsection_type(entry.subsection_type.as_deref())?,
            });
        }

        // The batch, the deepest-first order and the stale-path handling a
        // rename forces all live in `change_many`, which the Codex's properties
        // pane also goes through: this tool and that screen cannot drift apart
        // over what a rename does.
        let report = structure_edit::change_many(&mut db, &project, &edits, args.reassign)
            .map_err(|e| McpError::invalid_params(e, None))?;

        self.save_structure(&args.machine_name, db, &project, report)
    }

    #[tool(
        description = "Fill in the number_code of every section at one level, from that \
                       level's code style -- arabic, roman or alphabetic, as the project \
                       configures it per level, which is what lets 'IV.4.1' run roman at \
                       chapter level and arabic below. One level per call. A section's code \
                       is its position among its siblings, counting every sibling, so a \
                       book whose chapters and appendices sit side by side numbers them \
                       straight through. Codes already set are left alone and reported \
                       unless you pass reassign. Flows are never numbered here: a flow's \
                       code stands for a track rather than a position, and add_flows gives \
                       it one from its name. Pass 'under' to sweep one chapter rather than \
                       the book."
    )]
    async fn number_sections(
        &self,
        Parameters(args): Parameters<structure::NumberSectionsArgs>,
    ) -> Result<Json<structure::StructureEditResult>, McpError> {
        let project = self.project(&args.machine_name)?;
        let mut db = self.structure_db(&args.machine_name)?;

        let level = SectionKind::parse(&args.level).ok_or_else(|| {
            McpError::invalid_params(
                format!(
                    "'{}' is not a level. The levels are: {}.",
                    args.level,
                    SectionKind::ALL
                        .iter()
                        .map(|k| k.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                None,
            )
        })?;

        let report = structure_edit::number_level(
            &mut db,
            &project,
            level,
            args.under.as_deref(),
            args.reassign,
        )
        .map_err(|e| McpError::invalid_params(e, None))?;

        self.save_structure(&args.machine_name, db, &project, report)
    }

    #[tool(
        description = "Reorganise sections to hold parallel tracks -- a body flow beside \
                       footnotes, infoboxes, further reading. For each section named: its \
                       children become flows, the book's default track is created and \
                       named as the default, and whatever sections it already held move \
                       down into that track. That move rewrites path_full for every \
                       descendant and changes no coded path, because the default track is \
                       transparent -- which is why it is safe to run on a book that is \
                       already cited. Flow names come from the project's own vocabulary \
                       and nowhere else, so that a flow means the same thing in every \
                       chapter; get_project lists them, and a name the project does not \
                       list refuses the whole call rather than reorganising half a book \
                       under two conventions. The book's default track must be among the \
                       names, since it is where the existing sections go. Pass every \
                       section in one call. remove_flows undoes it. \
                       guide([\"structure\"]) covers when to reach for this."
    )]
    async fn add_flows(
        &self,
        Parameters(args): Parameters<structure::AddFlowsArgs>,
    ) -> Result<Json<structure::StructureEditResult>, McpError> {
        let project = self.project(&args.machine_name)?;
        let mut db = self.structure_db(&args.machine_name)?;

        let report =
            structure_edit::add_flows(&mut db, &project, &args.sections, &args.flow_names)
                .map_err(|e| McpError::invalid_params(e, None))?;

        self.save_structure(&args.machine_name, db, &project, report)
    }

    #[tool(
        description = "Take parallel tracks off sections again: the inverse of add_flows. \
                       Removing a section's default track lifts its sections back up and \
                       leaves the parent holding sections, moving no coded path. A track \
                       that still holds sections is left alone and reported, because \
                       removing it takes them with it and there is no undo -- ask the user \
                       before passing discard_contents. The default track is also kept \
                       while other tracks remain, since a parent organised into flows must \
                       have a default flow: remove the parallel ones first."
    )]
    async fn remove_flows(
        &self,
        Parameters(args): Parameters<structure::RemoveFlowsArgs>,
    ) -> Result<Json<structure::StructureEditResult>, McpError> {
        let project = self.project(&args.machine_name)?;
        let mut db = self.structure_db(&args.machine_name)?;

        let report = structure_edit::remove_flows(
            &mut db,
            &args.sections,
            &args.flow_names,
            args.discard_contents,
        )
        .map_err(|e| McpError::invalid_params(e, None))?;

        self.save_structure(&args.machine_name, db, &project, report)
    }
}

// ── WORK-ITEM ARGUMENT PARSING ───────────────────────────────────────────────
//
// The work-item tools take these as plain strings rather than as schemars
// enums, so that a mistyped value comes back as a message naming the accepted
// values instead of a deserialisation failure from inside rmcp.

fn parse_work_kind(name: &str) -> Result<WorkItemKind, McpError> {
    WorkItemKind::from_json_name(name).ok_or_else(|| {
        McpError::invalid_params(
            format!(
                "'{name}' is not a work-item kind. They are: {}. Use `message` for \
                 something to be read, `note` for a reminder, `rescan` for a page that \
                 wants scanning again, `fix_hocr` for markup to put right, and \
                 `interpret_word` to ask what a word says.",
                WorkItemKind::ALL
                    .iter()
                    .map(|k| k.json_name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            None,
        )
    })
}

fn parse_work_scope(name: &str) -> Result<WorkScope, McpError> {
    WorkScope::from_json_name(name).ok_or_else(|| {
        McpError::invalid_params(
            format!(
                "'{name}' is not a scope. They are: {}.",
                WorkScope::ALL
                    .iter()
                    .map(|s| s.json_name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            None,
        )
    })
}

fn parse_work_status(name: &str) -> Result<WorkStatus, McpError> {
    WorkStatus::from_json_name(name).ok_or_else(|| {
        McpError::invalid_params(
            format!("'{name}' is not a status. Pass open, done, or all."),
            None,
        )
    })
}

fn parse_work_audience(name: &str) -> Result<Audience, McpError> {
    Audience::from_json_name(name).ok_or_else(|| {
        McpError::invalid_params(
            format!(
                "'{name}' is not an audience. They are: {}.",
                Audience::ALL
                    .iter()
                    .map(|a| a.json_name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            None,
        )
    })
}

/// Map a work-item failure onto the MCP error that says the same thing.
///
/// The three cases are kept apart so a missing item reads as a missing
/// resource and a bad argument as a bad argument; the messages themselves are
/// written in `worknotes.rs` for whoever hits them.
fn work_error(e: WorkError) -> McpError {
    match e {
        WorkError::NotFound(m) => McpError::resource_not_found(m, None),
        WorkError::Invalid(m) => McpError::invalid_params(m, None),
        WorkError::Io(m) => McpError::internal_error(m, None),
    }
}

/// The `subsection_type` an entry asks for, by its word.
///
/// Absent is `None`: an entry that says nothing about how its children are
/// organised leaves them as they are, rather than asserting the default.
fn parse_subsection_type(word: Option<&str>) -> Result<Option<SubsectionType>, McpError> {
    match word {
        None => Ok(None),
        Some("flows") => Ok(Some(SubsectionType::Flows)),
        Some("sections") => Ok(Some(SubsectionType::Sections)),
        Some(other) => Err(McpError::invalid_params(
            format!(
                "subsection_type '{other}' is not a value. It is 'sections' for a \
                 sequence or 'flows' for parallel tracks."
            ),
            None,
        )),
    }
}

/// Does this entry ask for its careas to become one?
///
/// A group of one has nothing to merge, so `merge` on it falls through to a plain
/// assignment -- the same courtesy `merge_and_retype` extends to a single block.
fn merges(assignment: &LayoutAssignment) -> bool {
    assignment.merge.unwrap_or(false) && assignment.carea_ids.len() > 1
}

/// The layout an entry asks for, where the empty string means "no layout".
fn layout_of(assignment: &LayoutAssignment) -> Option<String> {
    non_empty(Some(assignment.layout.clone()))
}

/// Whether a flow entry is a merge: asked for, and with something to merge.
fn flow_merges(assignment: &FlowAssignment) -> bool {
    assignment.merge.unwrap_or(false) && assignment.carea_ids.len() > 1
}

/// The flow an entry asks for, where the empty string means "no flow".
fn flow_of(assignment: &FlowAssignment) -> Option<String> {
    non_empty(Some(assignment.flow.clone()))
}

/// A value, unless it is absent or nothing but whitespace.
///
/// Both sides of every layout comparison go through this, so a stored name with a stray
/// space around it still counts as the layout it obviously is.
fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// The bbox of whatever an id resolved to, plus a word for what it is.
fn describe_node(
    page: &HocrPage,
    path: HocrPath,
) -> Option<(crate::hocr_parser::HocrBbox, &'static str)> {
    match path {
        HocrPath::Page => Some((page.bbox, "page")),
        HocrPath::Carea { carea } => Some((page.careas.get(carea)?.bbox, "carea")),
        HocrPath::Block { carea, block } => {
            Some((page.careas.get(carea)?.blocks.get(block)?.bbox, "block"))
        }
        HocrPath::Line { carea, block, line } => Some((
            page.careas.get(carea)?.blocks.get(block)?.lines.get(line)?.bbox,
            "line",
        )),
        HocrPath::Word {
            carea,
            block,
            line,
            word,
        } => Some((
            page.careas
                .get(carea)?
                .blocks
                .get(block)?
                .lines
                .get(line)?
                .words
                .get(word)?
                .bbox,
            "word",
        )),
    }
}

#[tool_handler]
impl ServerHandler for AetherGraphMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            // Not `Implementation::from_build_env()`: that expands `env!("CARGO_CRATE_NAME")`
            // inside rmcp itself, so it reports the server as "rmcp" 3.11.0 rather than us.
            .with_server_info(
                Implementation::new("aethergraph", env!("CARGO_PKG_VERSION"))
                    .with_title("AetherGraph"),
            )
            // Protocol version is left at rmcp's default. A server answering `initialize`
            // can never name 2026-07-28, since that revision replaced the handshake with
            // per-request `_meta`; rmcp negotiates 2025-11-25 there and handles the newer
            // stateless path on its own when a client asks for it.
            // Orientation only. The whole of it is `guides/orientation.md`, and every
            // procedure lives in a `guide` topic instead -- see [`guide`] for the
            // measurement that forced that split. `guide(["instructions"])` returns
            // this same text, for a client that delivered it cut short.
            .with_instructions(guide::ORIENTATION.to_string())
    }
}

/// Build the Streamable HTTP service to nest at `/mcp`.
///
/// The default config restricts `Host` headers to loopback, which is rmcp's built-in
/// protection against DNS rebinding attacks on locally running servers. Keep it.
pub fn service(state: AppState) -> StreamableHttpService<AetherGraphMcp, LocalSessionManager> {
    StreamableHttpService::new(
        move || Ok(AetherGraphMcp::new(state.clone())),
        LocalSessionManager::default().into(),
        StreamableHttpServerConfig::default(),
    )
}

#[cfg(test)]
mod tests;
