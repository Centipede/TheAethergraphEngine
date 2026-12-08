//! MCP (Model Context Protocol) server, so agents can drive AetherGraph.
//!
//! Mounted at `/mcp` on the main server (see [`crate::routes::build_router`]) using
//! rmcp's Streamable HTTP transport, which is a `tower::Service` and therefore nests
//! straight into the existing Axum router. That keeps it in one process, sharing
//! [`AppState`] with the REST handlers instead of duplicating storage logic.
//!
//! Adding a tool means adding one `#[tool]` fn to the `impl AetherGraphMcp` block below.
//!
//! Almost everything here is read-only. The exceptions are `set_focus`/`release_focus`,
//! which touch in-memory session state and never a book, and `mark_heading` and
//! `assign_layouts`, the two tools that edit a page. Both write through `hocr_edit`, the
//! same path the REST handlers use, so there is no second way for an edit to reach the
//! filesystem and nowhere else that could forget to reconcile the structure database.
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
pub mod headings;
pub mod pages;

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
use crate::routes::projects::models::{Page, PageDb, Project};
use crate::routes::projects::hocr_edit;
use crate::routes::projects::storage;
use crate::state::{AgentFocus, AppState};

/// How many pages either side of the requested one are examined when deciding whether a
/// block is a running header. Bounded so one call cannot walk a whole book.
const REPEAT_WINDOW: usize = 3;

/// Default padding, in scan pixels, around a cropped element.
const DEFAULT_PADDING: u32 = 24;

// ── TOOL PARAMETERS ──────────────────────────────────────────────────────────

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
    /// `remove_words` take. Off by default, and expensive: a page holds a few dozen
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
    /// What the word should say. Empty is refused; `remove_words` is how a word goes
    /// away.
    pub text: String,
    /// How sure of this reading you are, 0 to 100, which becomes the word's confidence.
    /// Send 100 when the scan plainly says it, and a lower figure when you are reading a
    /// damaged or ambiguous word and want the doubt on the record for whoever checks the
    /// page later. Left out, the word keeps Tesseract's figure, which measures how sure
    /// it was of the text you have just replaced and so says nothing about the new one.
    pub wconf: Option<i32>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct RemoveWordsArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// Which page the words are on: the scan stem or the printed page number.
    pub page: String,
    /// The words to remove, by id, from `get_page` with `include_words`. Only word ids
    /// are accepted: this tool cannot delete a line, a block or a carea.
    pub word_ids: Vec<String>,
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
pub struct FocusArgs {
    /// The project's `machine_name`.
    pub machine_name: String,
    /// Either the scan stem (`prolog-5`) or the printed page number (`vi`).
    pub page: String,
    /// Which folio mode to show: `assist`, `crop`, `hint`, `recognise`, `edit` or
    /// `bridge`. Use `edit` for working on blocks and their types.
    pub mode: String,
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

    /// The page scan with the project's crop, processing settings and hints applied, so
    /// the agent sees the same image the user is looking at.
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
            &page.hints,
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
        let (out, changed) = edit(&mut parsed)?;

        if changed {
            parsed.page_id = page_ref.stem.clone();
            hocr_edit::persist(&parsed, &self.state.projects_dir, machine_name, &page_ref.stem)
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

    fn folio_url(machine_name: &str, mode: &str, stem: &str) -> String {
        format!("/projects/{machine_name}/folios/{mode}/{stem}")
    }
}

#[tool_router]
impl AetherGraphMcp {
    pub fn new(state: AppState) -> Self {
        Self { state }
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
                       original scan pixels."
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
                       crop, processing settings and hints applied, so it matches what \
                       the user sees. The image may be downscaled; never measure \
                       coordinates off it, take them from get_page instead."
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
                       decide whether they are the same level."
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
                       contents. Give it the entry's title and the page the entry cites, \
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
        description = "Assign careas on one page to the project's layouts. A layout is a \
                       named area that recurs through the book -- a column, a margin, a \
                       page-wide band -- named by the user, who describes each one in \
                       prose that get_project returns. Match a carea's bbox against those \
                       descriptions, judging position against the page's crop rectangle \
                       rather than the whole scan, and pass every carea you have decided \
                       about in one call. \
                       One entry is one group: `carea_ids` plus the layout they belong \
                       to. With `merge` true the group is merged into a single carea \
                       which then carries the layout -- that is how to consolidate a \
                       column the recogniser cut into several careas. Without `merge`, \
                       each carea in the group simply gets the layout. The evidence for \
                       merging is in `get_page`: `carea_clusters` groups the page's \
                       careas by the horizontal space they share, keeps page-wide bands \
                       apart from the columns, gives each vertical gap in multiples of \
                       the page's body leading, and says whether a group is contiguous. \
                       Careas about a line apart whose left and right edges line up are \
                       one column; careas several lines apart, or edges that do not line \
                       up, are separate areas. Only merge when the user has asked for \
                       careas to be consolidated, and say which ones you are about to \
                       merge first: a merge is undone only by restoring the whole page \
                       from its OCR output. A group that is not contiguous in document \
                       order cannot be merged, and this tool then refuses the WHOLE call \
                       and names the careas in the way. A merge keeps only the first \
                       carea's id, flow and layout, so it also refuses a group whose \
                       careas carry a different layout, or different flows, unless you \
                       pass reassign true. CAREAS THAT ALREADY HAVE A LAYOUT ARE LEFT \
                       ALONE unless you pass reassign true, which you should only do if \
                       the user has asked for existing assignments to be changed: they \
                       assign layouts by hand too, and this tool must not quietly undo \
                       that. The result lists the careas still without a layout; the page \
                       is only finished when that list is empty. Do not guess at a carea \
                       no layout describes -- that usually means the scan is at fault, \
                       with one box holding both a margin and a column, so stop, show the \
                       user the page with set_focus in edit mode, and ask them to rework \
                       it. This tool writes the page's edited hOCR, so has_edits \
                       reads true for that page from then on."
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
        description = "Correct what one or more words on a page say. This changes a book: \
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
                       where nobody can see it; remove_words is how a word goes away. \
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
                        format!(
                            "{e} Word ids come from get_page with include_words, and they \
                             are renumbered by any merge or rescan."
                        )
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
        description = "Remove one or more words from a page. This changes a book: it \
                       writes the page's edited hOCR, so has_edits reads true for that \
                       page from then on, and the only way back is restoring the page \
                       from its OCR output, which loses every other edit on it. Use this \
                       for words the recogniser invented out of specks, stains or page \
                       furniture -- not for words it misread, which change_word_texts \
                       corrects in place. Removing the last word of a line removes the \
                       line too, and that cascades up to the block and the carea, so \
                       emptying a block is a way to delete it by accident: say which \
                       words you mean to remove and why before you call. Only word ids \
                       are accepted, from get_page with include_words."
    )]
    async fn remove_words(
        &self,
        Parameters(args): Parameters<RemoveWordsArgs>,
    ) -> Result<Json<dto::RemoveWordsResult>, McpError> {
        if args.word_ids.is_empty() {
            return Err(McpError::invalid_params(
                "No word ids given. Pass the ids of the words to remove.".to_string(),
                None,
            ));
        }

        let (page_ref, (removed, mut warnings), changed) =
            self.edit_page(&args.machine_name, &args.page, |parsed| {
                let out = hocr_edit::remove_words(parsed, &args.word_ids).map_err(|e| {
                    McpError::invalid_params(
                        format!(
                            "{e} Word ids come from get_page with include_words. To delete \
                             anything larger than a word, the user does it in the Folios \
                             editor."
                        ),
                        None,
                    )
                })?;
                let changed = !out.0.is_empty();
                Ok((out, changed))
            })?;

        if !changed {
            warnings.push("Nothing was removed, so the page was not written.".to_string());
        }

        Ok(Json(dto::RemoveWordsResult {
            machine_name: args.machine_name.clone(),
            stem: page_ref.stem.clone(),
            name: page_ref.name.clone(),
            removed,
            changed,
            warnings,
            folio_url: Self::folio_url(&args.machine_name, "edit", &page_ref.stem),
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
            .with_instructions(
                "AetherGraph ingests, transcribes and indexes scanned books and \
                 documents, preserving their physical layout and structural hierarchy. \
                 Work is organised into projects, one per book or document.\n\n\
                 Three things to know before working on a book.\n\n\
                 1. Every project is identified by its machine_name; use that value, not \
                 the display name and not the abbrev, whenever a tool or an API route \
                 asks which project to act on.\n\n\
                 2. A page has two names and they usually differ. The scan stem (such as \
                 prolog-5) is the identifier the tools take. The printed page name (such \
                 as vi, or 11) is what the reader sees and what the user will say. Front \
                 matter is often numbered in Roman numerals, and scan numbering can be \
                 offset from printed numbering, so never assume page 11 is side-011. Call \
                 list_pages to get the mapping, and tell the user the printed name while \
                 passing the stem to tools.\n\n\
                 3. All coordinates are original scan pixels. Images returned by \
                 get_page_image and get_block_image may be downscaled and state their \
                 scale; take geometry from get_page, never by measuring an image.\n\n\
                 4. A page number in a table of contents is approximate. The heading it \
                 names often sits on the following page, and sometimes at the foot of the \
                 one before. Search a small window around it rather than concluding the \
                 heading is missing.\n\n\
                 When working through pages, call set_focus first for each page so the \
                 user's screen follows along, and release_focus when you finish.\n\n\
                 Marking up a book from its table of contents goes like this. Read the \
                 contents pages with get_page_image rather than get_page: they are \
                 usually multi-column and OCR interleaves the columns. Before starting, \
                 ask the user how this book sets its headings, and turn what they say \
                 into parameters rather than keeping it in your head -- 'chapters appear \
                 as \"Chapter 4:\" above the title' means max_lines 3 and ignore_leading \
                 [\"Chapter\"]. Say back which parameters you chose, so the user can \
                 correct you before a whole book is marked. Then call list_pages once and \
                 keep the printed-name to stem mapping. Work through the entries in book \
                 order: set_focus on the page, call find_heading_candidates with every \
                 entry that cites it, and mark_heading the ones that come back unique. \
                 Look at anything ambiguous with get_block_image before marking it. \
                 Keep a list of the entries you could not place, with the reason for \
                 each, and give the user that list at the end: an honest miss list is \
                 worth more than a guess, because a wrong heading is harder to find \
                 later than a missing one.\n\n\
                 Assigning layouts to a range of pages goes like this. A layout is a \
                 named area that recurs through the book -- a column, a margin, a \
                 page-wide band. The names are the user's own system, decided by looking \
                 through the physical book, and get_project returns each one with the \
                 user's prose description of where it sits. That description is what you \
                 match careas against. If a layout has no description, or one too vague \
                 to tell its area from another's, ask the user to write it in the \
                 project Overview before you start; do not infer an area from a name.\n\n\
                 Judge a carea's position against the page's crop rectangle, which \
                 get_page returns as `crop`, and not against page_bbox: the crop is the \
                 printed page, while page_bbox includes the scanning edges. Printed page \
                 names very typically run even for left-hand pages and odd for \
                 right-hand ones, so a description that treats the two sides \
                 differently can be applied from the printed name -- but it is a \
                 convention, not a guarantee, so say which way you are reading it and \
                 let the user correct you.\n\n\
                 Before starting, settle one thing with the user and say it back: \
                 whether careas that already have a layout may be changed. 'Find the \
                 careas without layouts and assign them one' means leaving them alone, \
                 which is what assign_layouts does by default. Only a request as \
                 explicit as 'assign layouts to all careas, including the ones that \
                 already have one' warrants reassign true. The user assigns layouts by \
                 hand as well, and overwriting their work quietly is worse than doing \
                 too little.\n\n\
                 Then, for each page in order: set_focus on it, get_page, decide which \
                 layout each carea belongs to, looking at anything ambiguous with \
                 get_block_image first, and call assign_layouts once with every carea \
                 you have decided about. The result lists the careas still without a \
                 layout; the page is done only when that list is empty.\n\n\
                 Consolidating careas. The recogniser routinely cuts one column into \
                 several careas, and get_page shows it: carea_clusters groups the \
                 careas by the horizontal space they share, holds page-wide bands apart \
                 from the columns so that one band crossing the page cannot chain every \
                 column together, gives each vertical gap in multiples of the page's \
                 body leading, and says whether a group is contiguous in document \
                 order. Careas about a line apart with their edges aligned are one \
                 column; careas several lines apart are separate areas. Say which \
                 careas you mean to merge and why before you merge them: a merge keeps \
                 only the first carea's id, flow and layout, and the only way back is \
                 restoring the page from its OCR output. Then pass the group as one \
                 assign_layouts entry with merge true. Only a contiguous group can be \
                 merged -- where one is not, a heading or a band is usually sitting in \
                 the middle of the column, and the honest answer is two careas both \
                 carrying that layout rather than a reordered page.\n\n\
                 Correcting OCR text. Call get_page with include_words to get the \
                 word ids, and read the low-confidence words against the scan with \
                 get_block_image before touching any of them. Then send the page's \
                 corrections in one change_word_texts call, each with a wconf saying \
                 how sure of that reading you are: 100 where the scan is plain, lower \
                 where the word is damaged, so that the figure a later reader sorts by \
                 still means something. Retype what the page \
                 actually says, and nothing else: a word you corrected into what the \
                 sentence ought to say reads perfectly and is wrong forever, because \
                 nobody downstream has any reason to doubt it. Where the scan is \
                 genuinely unreadable, leave the word as it is and tell the user which \
                 one it was -- a visible OCR error is a thing they can fix, a confident \
                 guess is not. remove_words is for words the recogniser made out of \
                 specks and stains, not for words it misread.\n\n\
                                  Stop at the first page you cannot finish. Scans are imperfect, and the \
                 usual reason a carea fits no layout is that the box itself is wrong -- \
                 one carea holding both a margin and a column, or text from two columns \
                 at once. No layout describes that, and a guess would be worse than \
                 stopping. Do not skip the page and carry on either. Call set_focus on \
                 it in edit mode so the user is looking straight at the problem, name \
                 the carea and say what is wrong with it, and ask them to rework it by \
                 hand -- sometimes that means deleting the page and rescanning it under \
                 controlled conditions. Wait for them, then resume from that page. \
                 Working this way the two of you can ping-pong through a book."
                    .to_string(),
            )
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
