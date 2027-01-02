//! The agent-facing shapes, and the mapping from domain types onto them.
//!
//! These are deliberately separate types from the domain models rather than deriving
//! `schemars::JsonSchema` on `Project`, `HocrPage` and friends. Doing that would pull
//! schemars derives through `FlowSchema`, `LayoutSchema`, `EditorPalette`,
//! `ColorSpecification`, `HocrBlockHints` and the whole `Evidence` machinery, none of
//! which an agent reading a page has any use for. It also keeps a tool's contract from
//! changing silently whenever a domain struct gains a field.
//!
//! Keep `///` comments in this file strictly agent-facing: the `#[tool]` macro compiles
//! them into the tool schemas, so anything written here is read by the agent as
//! documentation. Implementation rationale belongs in `//` comments like this one.

use std::collections::HashSet;

// rmcp re-exports schemars, so the derives resolve without a direct dependency.
use rmcp::schemars;

use crate::hocr_parser::horizontal_tb::{self, HorizontalTbCluster, HorizontalTbGap};
use crate::hocr_parser::{HocrBlockMetrics, HocrCarea, HocrPage};
use crate::mcp::features::{self, BlockFeatures, PageStats};
use crate::mcp::headings::{self, Candidate};
use crate::mcp::pages::PageRef;
use crate::routes::projects::models::{CropEdges, Hint, HintType, Project};

// ── PROJECTS ─────────────────────────────────────────────────────────────────

/// A book or document project in this AetherGraph instance.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct ProjectSummary {
    /// Stable identifier for the project. Use this value wherever a `machine_name` is
    /// wanted, including the `{machine_name}` segment of `/api/projects/{machine_name}`.
    /// It is also the project's directory name on disk.
    pub machine_name: String,
    /// Human-readable title of the book or document.
    pub name: String,
    /// Short display code for the project, if one is set. This is a label, not an
    /// identifier — never use it in place of `machine_name`.
    pub abbrev: Option<String>,
    /// Free-text description, if one is set.
    pub description: Option<String>,
    /// Full names of the authors, if any are recorded.
    pub authors: Vec<String>,
    /// Publication date as `YYYY-MM-DD`, if one is set.
    pub published: Option<String>,
    /// Tesseract language code used for OCR on this project, if one is set.
    pub ocr_language: Option<String>,
}

/// The projects available in this AetherGraph instance.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct ProjectList {
    /// Every project in this AetherGraph instance, sorted by `machine_name`.
    pub projects: Vec<ProjectSummary>,
}

/// A flow: a named reading stream through the book, such as body text, footnotes or
/// callouts. Every carea belongs to one, so that a footnote does not interrupt the
/// sentence it hangs off.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct FlowView {
    /// The flow's name, which is also its identity. Pass this exact string when
    /// assigning a carea to it; the names are the user's own and cannot be invented.
    pub name: String,
    /// The user's own prose description of which reading stream this is, written by them
    /// in the project Overview. This is what to match a carea's blocks and their text
    /// against -- a flow is decided from what the text is, not from where the box sits.
    /// `null` means they have not described it yet -- ask them to, rather than guessing
    /// from the name.
    pub description: Option<String>,
}

/// A layout: a named area of a page that recurs throughout the book, such as a column
/// or a margin. Every carea belongs to one.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct LayoutView {
    /// The layout's name, which is also its identity. Pass this exact string when
    /// assigning a carea to it; the names are the user's own and cannot be invented.
    pub name: String,
    /// The user's own prose description of where on the page this area sits, written by
    /// them in the project Overview. This is what to match a carea's bbox against.
    /// `null` means they have not described it yet — ask them to, rather than guessing
    /// from the name.
    pub description: Option<String>,
}

/// One project in detail, including the flows and layouts it declares.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct ProjectDetail {
    #[serde(flatten)]
    pub summary: ProjectSummary,
    /// The text flows defined for this project, with the user's description of each. A
    /// flow is an independent reading stream through the book: body text, footnotes and
    /// callouts are separate flows, so a footnote does not interrupt the sentence it
    /// hangs off.
    pub flows: Vec<FlowView>,
    /// The layouts defined for this project, with the user's description of each.
    pub layouts: Vec<LayoutView>,
    /// Total number of pages registered for this project.
    pub page_count: usize,
    /// How many of those pages have been OCR'd and so have hOCR to inspect. Pages
    /// without hOCR can still be looked at with `get_page_image`.
    pub pages_with_hocr: usize,
}

/// Format a date the same way the `optional_date` serde helper in
/// `routes::projects::models` does, so MCP and the REST API agree.
fn format_date(date: time::Date) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        date.month() as u8,
        date.day()
    )
}

/// Treat a blank string as absent.
///
/// Clearing a field in the UI leaves `description = ""` in `project.toml` rather than
/// removing the key, and "has no description" and "has an empty description" should not
/// look different to an agent.
fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|s| !s.trim().is_empty())
}

fn summarise_one(p: Project) -> ProjectSummary {
    ProjectSummary {
        machine_name: p.machine_name,
        name: p.name,
        abbrev: non_empty(p.abbrev),
        description: non_empty(p.description),
        authors: p.authors.into_iter().map(|a| a.full_name).collect(),
        published: p.published.map(format_date),
        ocr_language: non_empty(p.ocr_language),
    }
}

/// Map domain projects onto the agent-facing summaries.
///
/// Sorted by `machine_name` because `storage::read_projects` yields `fs::read_dir` order,
/// which is not stable across machines or runs; agents do better with deterministic
/// output.
pub fn summarise(projects: Vec<Project>) -> ProjectList {
    let mut projects: Vec<ProjectSummary> = projects.into_iter().map(summarise_one).collect();
    projects.sort_by(|a, b| a.machine_name.cmp(&b.machine_name));
    ProjectList { projects }
}

pub fn detail(project: Project, page_count: usize, pages_with_hocr: usize) -> ProjectDetail {
    let flows = project
        .flows
        .iter()
        .map(|f| FlowView {
            name: f.name.clone(),
            description: non_empty(f.description.clone()),
        })
        .collect();
    let layouts = project
        .layouts
        .iter()
        .map(|l| LayoutView {
            name: l.name.clone(),
            description: non_empty(l.description.clone()),
        })
        .collect();
    ProjectDetail {
        summary: summarise_one(project),
        flows,
        layouts,
        page_count,
        pages_with_hocr,
    }
}

// ── PAGES ────────────────────────────────────────────────────────────────────

/// One page of a project.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct PageSummary {
    /// The page's identifier, taken from its scan filename, e.g. `prolog-5`. This is
    /// what every other tool means by `page`, and what appears in folio URLs.
    pub stem: String,
    /// The page number as printed in the book, e.g. `vi` or `11`. A label, not a number:
    /// front matter is commonly numbered with Roman numerals. It does NOT generally
    /// match `stem` — page `vi` may be `prolog-5`, and page `11` may be `side-012`.
    pub name: String,
    /// Scan filename on disk.
    pub scan: String,
    /// Whether this page has been OCR'd. Without hOCR there are no blocks to inspect or
    /// retype, though `get_page_image` still works.
    pub has_hocr: bool,
    /// Whether this page has been edited away from the OCR output. It does not mean
    /// anything is unwritten: both versions are on disk, and this compares them.
    pub has_edits: bool,
}

/// The pages of one project, in reading order.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct PageList {
    pub machine_name: String,
    /// Pages in book order. Use this to translate a printed page number into a `stem`.
    pub pages: Vec<PageSummary>,
}

// ── PAGE CONTENT ─────────────────────────────────────────────────────────────

/// How a block looks on the page, as measurements.
///
/// Ratios are relative to this page's own median, so `1.0` means "ordinary for this
/// page". Values above about `1.4` on several size measures at once, especially combined
/// with a high `centered` or a large `gap_above`, indicate display type such as a
/// heading.
///
/// IMPORTANT: no single size measure here is reliable. On real scans Tesseract's
/// `x_size` varies by around 15% across lines set in the same font, and the derived
/// `rel_ascent` is no better. They separate large display type confidently, and they do
/// NOT reliably separate a subsection heading from body text. When the numbers are close,
/// confirm against the scan with `get_page_image` or `get_block_image`.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct FeaturesView {
    /// Median line height of this block ÷ the page median.
    pub rel_line_height: Option<f32>,
    /// Median ascender height (baseline to top of line) ÷ the page median.
    pub rel_ascent: Option<f32>,
    /// Median Tesseract `x_size` ÷ the page median. The noisiest of the three size
    /// measures; do not rank on it alone.
    pub rel_x_size: Option<f32>,
    /// Median baseline-to-baseline distance inside this block, in scan pixels.
    /// `null` for a single-line block, which most headings are.
    pub leading: Option<f32>,
    /// `leading` ÷ the page's body leading.
    pub rel_leading: Option<f32>,
    /// How centred the block is in its column: `1.0` dead centre, `0.0` flush to an edge.
    pub centered: Option<f32>,
    /// Left offset from the column's left edge, in scan pixels. A positive value on a
    /// body paragraph usually means a first-line indent.
    pub indent: i32,
    /// Vertical gap to the previous block in the same column, in units of body leading.
    /// `null` for the first block of a column. Headings usually have more space above
    /// them than body paragraphs do.
    pub gap_above: Option<f32>,
    /// True when the text contains letters and none are lower case, e.g.
    /// `"II - NOBODY HOME"`. A common heading convention.
    pub all_caps: bool,
    /// Mean OCR confidence (0-100) over the block's words. A low value means the text is
    /// unreliable, so do not read structure into it.
    pub mean_confidence: Option<f32>,
}

/// Paragraph-continuation measurements, present only once a page has been analysed in
/// Bridge mode. Absent for most pages; do not depend on it.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct MetricsView {
    pub x_indent: i32,
    pub x_dedent: i32,
    pub y_advance: Option<i32>,
    pub y_reverse: Option<i32>,
    /// Whether the block's last word ends in a hyphen, i.e. a word broken across a
    /// boundary.
    pub has_final_hyphen: bool,
}

/// A block of text: in hOCR terms a paragraph-level element, which is also the unit that
/// carries a structural type such as `chapter` or `section`.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct BlockView {
    /// Identifier of this block, e.g. `block_1_4`. Pass this where a tool wants an id.
    pub id: String,
    /// The block's structural type: `paragraph`, `part`, `chapter`, `section`,
    /// `subsection`, `subsubsection`, `subsubsubsection`, `subsubsubsubsection`,
    /// `image`, `table` or `list`.
    pub kind: String,
    /// Bounding box `[left, top, right, bottom]` in ORIGINAL scan pixels. These
    /// coordinates are never scaled, including when an image tool returns a downscaled
    /// picture. Take geometry from here, never measured off an image.
    pub bbox: [i32; 4],
    /// The block's OCR text, words joined by single spaces.
    pub text: String,
    pub line_count: usize,
    pub word_count: usize,
    pub features: FeaturesView,
    pub metrics: Option<MetricsView>,
    /// True when this same text appears at the same height on a nearby page, which
    /// almost always means a running header or footer rather than real content.
    pub repeats_across_pages: bool,
    /// The block's individual lines, present only when `include_lines` was asked for.
    /// Lines matter when a heading shares a block with body text and you need to see
    /// where one ends and the other begins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<LineView>>,
}

/// One line of text inside a block.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct LineView {
    /// Identifier of this line, e.g. `line_1_4`. `get_block_image` accepts it.
    pub id: String,
    /// Bounding box `[left, top, right, bottom]` in original scan pixels.
    pub bbox: [i32; 4],
    /// The line's OCR text, words joined by single spaces.
    pub text: String,
    /// Tesseract's estimate of this line's x-height, in scan pixels. Varies by around
    /// 15% between lines set in the SAME font, so it cannot rank heading levels on its
    /// own — compare the typefaces with `get_block_image` instead.
    pub x_size: Option<f32>,
    /// The line's individual words, present only when `include_words` was asked for.
    /// This is where the ids that `change_word_texts` and `remove_items` take come from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<Vec<WordView>>,
}

/// One word: hOCR's leaf element, and the unit a text correction acts on.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct WordView {
    /// Identifier of this word, e.g. `word_1_12`. `change_word_texts` and `remove_items`
    /// take these. They are not stable across edits: merging or rescanning words renumbers
    /// them, so read them again after any write rather than reusing a list.
    pub id: String,
    /// Bounding box `[left, top, right, bottom]` in original scan pixels.
    pub bbox: [i32; 4],
    /// The word's text, exactly as it stands in the page.
    pub text: String,
    /// Confidence in this word's text, 0 to 100. A low number is the best single hint
    /// that a word was misread, but it is only a hint: check the pixels with
    /// `get_block_image` before retyping anything. Usually it is Tesseract's own figure,
    /// but a word that has been corrected carries the confidence of whoever corrected
    /// it -- 100 from a person who retyped it in the interface -- so a high figure is
    /// not proof the recogniser was sure.
    pub wconf: i32,
    /// The decorative initial that opens a paragraph, when this word carries one. It is
    /// stored apart from `text` and a text correction leaves it alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dropcap: Option<String>,
}

/// A content area: hOCR's column-or-region grouping, one level above blocks. On a
/// multi-column page each column is normally its own carea.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct CareaView {
    /// Identifier of this carea, e.g. `block_1_1`.
    pub id: String,
    /// Which text flow this carea belongs to, if assigned. `null` means unassigned,
    /// which is normal for a page that has not been through Bridge mode yet.
    pub flow: Option<String>,
    /// Which layout this carea belongs to, if assigned.
    pub layout: Option<String>,
    /// Bounding box `[left, top, right, bottom]` in original scan pixels.
    pub bbox: [i32; 4],
    pub blocks: Vec<BlockView>,
}

/// The geometry between two careas that sit one above the other.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct CareaGapView {
    /// Vertical distance in scan pixels, from the bottom of the upper carea to the top
    /// of the lower one. Negative means the two overlap vertically, which usually means
    /// one of the boxes is wrong rather than that the text does.
    pub gap_px: i32,
    /// `gap_px` as a multiple of this page's `body_leading`. About one line means a
    /// single column the recogniser cut in two; several lines means two separate areas.
    /// `null` on a page with no measurable body leading — then judge `gap_px` yourself,
    /// remembering that `median_line_height` is a smaller figure than a leading.
    pub gap_leading: Option<f32>,
    /// How much horizontal space the two share, as a fraction of the narrower one: 1.0
    /// for one directly above the other, 0.0 for two side by side.
    pub x_overlap: f32,
    /// Difference in left edge, in scan pixels. Near zero is strong evidence of one
    /// column: columns are set to a measure, and separate areas rarely line up by
    /// accident.
    pub left_delta: i32,
    /// Difference in right edge, in scan pixels.
    pub right_delta: i32,
}

/// One group of careas that share horizontal space — in practice, one column of the
/// page, or the page-wide bands collected together.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct CareaClusterView {
    /// `bands`, or `cluster1`, `cluster2`, … Columns are listed left to right across the
    /// page; in a right-to-left book read that list backwards, as the order is a
    /// reporting choice and says nothing about reading order.
    pub label: String,
    /// The group on one line, as `cluster1: block_1_1 <1.2x> block_1_3`. The figure
    /// between two careas is the vertical gap between them in multiples of this page's
    /// body leading — `<86px>` where the page has none to measure against,
    /// `<overlap-0.2x>` where the two boxes overlap vertically. A convenience view of
    /// the fields below; read those when a judgement is close.
    pub summary: String,
    /// `column` for an ordinary column; `band` for careas spanning more than one column,
    /// such as a running head or a page-wide heading; `narrow` for a strip too thin to
    /// be a column, usually a folio number in the margin or a sliver of scanning edge.
    ///
    /// A single carea coming back as a `band` when nothing else does is usually a broken
    /// box — one carea that has grabbed a margin and a column at once — rather than
    /// something genuinely page-wide. That is a page to show the user, not to assign.
    pub kind: String,
    /// The careas in this group, top to bottom.
    pub carea_ids: Vec<String>,
    /// The group's own bounding box `[left, top, right, bottom]` in scan pixels.
    pub bbox: [i32; 4],
    /// Whether these careas form an unbroken run in document order. ONLY a contiguous
    /// group can be merged: `assign_layouts` with `merge` refuses the whole call
    /// otherwise, and says what is in the way.
    pub contiguous: bool,
    /// The careas that sit between this group's members in document order. Empty when
    /// `contiguous`. To merge the group anyway, either take these careas into it or ask
    /// the user to move them in the Folios editor first.
    pub between: Vec<String>,
    /// One entry per consecutive pair: `gaps[i]` lies between `carea_ids[i]` and
    /// `carea_ids[i + 1]`.
    pub gaps: Vec<CareaGapView>,
}

/// A region the user marked by hand before recognition.
///
/// These are the answer to "the scan plainly has a picture (or a decorated initial, or
/// a boxed note) and `get_page` reports nothing there". The recogniser was given this
/// page with every one of these regions whited out, so no block, line or word covers
/// them — not because the content is missing from the book, but because somebody
/// decided the recogniser would do more harm than good on it.
///
/// They ARE in the images: `get_page_image` and `get_block_image` show the page as
/// printed. To learn what is in one of these regions, look at it.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct HintView {
    /// Where this hint sits in the page's list, counted from 1. The number
    /// `remove_hints` takes.
    ///
    /// A position, not an identity: removing a hint renumbers every hint after
    /// it, and so does the user editing the page in the Hint screen meanwhile.
    /// Read the list again rather than reusing indices across calls.
    pub index: usize,
    /// What the user marked it as:
    ///
    /// * `dropcap` — a decorated initial opening a paragraph. Its letter is below, and
    ///   the word it belongs to carries it as `dropcap`, so this text is not lost.
    /// * `image` — a picture. It comes back on the page as an `image` block with no
    ///   text, which is all there is to say about it.
    /// * `callout` — a boxed note, pull quote or sidebar the user judged not worth
    ///   transcribing. Its text is genuinely absent from the page.
    /// * `garbage` — scanning dirt, a stray mark, a library stamp. Nothing to recover.
    /// * `box` — a region recognised SEPARATELY, as a page in its own right, and
    ///   already merged into the careas below. Nothing is missing here: this is the
    ///   user telling the recogniser not to run lines from the surrounding column
    ///   through it. Treat its careas as ordinary content. Nothing to do with an
    ///   hOCR block, which is a paragraph-level element of the page itself.
    pub kind: String,
    /// The region `[left, top, right, bottom]` in original scan pixels, the same space
    /// every other box in this view uses.
    pub area: [i32; 4],
    /// For a `dropcap`, the letter the user typed. Absent for every other kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub letter: Option<String>,
}

/// One page's structure, with visual measurements for every block.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct PageView {
    pub machine_name: String,
    /// The page identifier used by the tools, from the scan filename.
    pub stem: String,
    /// The page number as printed in the book. A label, not a number.
    pub name: String,
    pub scan: String,
    /// Whether this page has been edited away from the OCR output. It does not mean
    /// anything is unwritten: both versions are on disk, and this compares them.
    pub has_edits: bool,
    /// The page's own bounding box `[left, top, right, bottom]` in scan pixels. This is
    /// the whole scan, including anything outside the printed page, so judge positions
    /// against `crop` instead whenever there is one.
    pub page_bbox: [i32; 4],
    /// The user's crop rectangle `[left, top, right, bottom]` in scan pixels: the part
    /// of the scan that holds the printed page, with scanning edges and neighbouring
    /// page excluded. `null` when no crop is set, in which case `page_bbox` is the best
    /// frame available.
    ///
    /// Cropping does not move anything: the area outside it is whitened before OCR, so
    /// the scan keeps its full size and every coordinate here stays in scan pixels. That
    /// is why this matters — "in the left margin" or "the left-hand column" is a
    /// statement about the printed page, and measuring it against `page_bbox` on a scan
    /// with wide edges puts every box further right than it really is.
    pub crop: Option<[i32; 4]>,
    /// Median baseline-to-baseline distance of this page's body text, in scan pixels.
    /// The reference that `rel_leading` and `gap_above` are measured in.
    pub body_leading: Option<f32>,
    /// Median line height across the page, in scan pixels.
    pub median_line_height: Option<f32>,
    /// The page's careas grouped by the horizontal space they share — in practice, by
    /// column — with the vertical gap between each pair. This is what to read when
    /// careas obviously belong together and ought to be merged into one, which is common:
    /// the recogniser routinely cuts a single column into several careas. A group holding
    /// one carea is already whole.
    pub carea_clusters: Vec<CareaClusterView>,
    /// Content areas in document order. On a multi-column page, reading order runs down
    /// each carea in turn, NOT across the page — so do not order blocks by their `top`
    /// coordinate across different careas.
    pub careas: Vec<CareaView>,
    /// Regions the user marked by hand, which the recogniser was not shown. Read this
    /// before concluding that something visible in the scan is missing from the page:
    /// usually it is one of these.
    pub hints: Vec<HintView>,
}

/// One hint, numbered from 1 as the page lists it.
fn hint_view(index: usize, hint: &Hint) -> HintView {
    let (kind, letter) = match &hint.hint_type {
        HintType::DropCap { letter } => ("dropcap", Some(letter.clone())),
        HintType::Image => ("image", None),
        HintType::Callout => ("callout", None),
        HintType::Garbage => ("garbage", None),
        HintType::Box => ("box", None),
    };

    HintView {
        index,
        kind: kind.to_string(),
        area: hint.area.to_bbox().0,
        letter,
    }
}

/// Every hint on a page, in the order the page keeps them.
///
/// The one place the 1-based numbering is produced, so `get_page` and the hint
/// tools cannot drift apart on what hint 3 is.
pub fn hint_views(hints: &[Hint]) -> Vec<HintView> {
    hints
        .iter()
        .enumerate()
        .map(|(i, hint)| hint_view(i + 1, hint))
        .collect()
}

fn metrics_view(m: &HocrBlockMetrics) -> MetricsView {
    MetricsView {
        x_indent: m.x_indent,
        x_dedent: m.x_dedent,
        y_advance: m.y_advance,
        y_reverse: m.y_reverse,
        has_final_hyphen: m.has_final_hyphen,
    }
}

fn features_view(f: BlockFeatures) -> FeaturesView {
    FeaturesView {
        rel_line_height: f.rel_line_height,
        rel_ascent: f.rel_ascent,
        rel_x_size: f.rel_x_size,
        leading: f.leading,
        rel_leading: f.rel_leading,
        centered: f.centered,
        indent: f.indent,
        gap_above: f.gap_above,
        all_caps: f.all_caps,
        mean_confidence: f.mean_confidence,
    }
}

fn carea_view(
    carea: &HocrCarea,
    stats: &PageStats,
    repeats: &HashSet<String>,
    include_lines: bool,
    include_words: bool,
) -> CareaView {
    let blocks = carea
        .blocks
        .iter()
        .enumerate()
        .map(|(i, block)| BlockView {
            id: block.id.clone(),
            kind: block.kind.json_name().to_string(),
            bbox: block.bbox.0,
            text: features::block_text(block),
            line_count: block.lines.len(),
            word_count: block.lines.iter().map(|l| l.words.len()).sum(),
            features: features_view(
                features::block_features(carea, i, stats).unwrap_or_default(),
            ),
            metrics: block.metrics.as_ref().map(metrics_view),
            repeats_across_pages: repeats.contains(&block.id),
            lines: include_lines.then(|| {
                block
                    .lines
                    .iter()
                    .map(|l| LineView {
                        id: l.id.clone(),
                        bbox: l.bbox.0,
                        text: headings::line_text(l),
                        x_size: l.x_size,
                        words: include_words.then(|| {
                            l.words
                                .iter()
                                .map(|w| WordView {
                                    id: w.id.clone(),
                                    bbox: w.bbox.0,
                                    text: w.text.clone(),
                                    wconf: w.wconf,
                                    dropcap: w.dropcap.clone(),
                                })
                                .collect()
                        }),
                    })
                    .collect()
            }),
        })
        .collect();

    CareaView {
        id: carea.id.clone(),
        flow: carea.flow.clone(),
        layout: carea.layout.clone(),
        bbox: carea.bbox.0,
        blocks,
    }
}

/// Turn the crop insets into an absolute rectangle in the page's own coordinate space.
///
/// `CropEdges` measures inwards from each edge of the scan, which is awkward to compare
/// against a carea bbox, so hand the agent plain coordinates in the space the bboxes are
/// already in. The hOCR page bbox is the scan's own frame: cropping whitens rather than
/// trims, so the image Tesseract saw kept the scan's dimensions.
///
/// An uncropped page reports `None` rather than a rectangle equal to the whole scan, so
/// "the user has not cropped this" stays distinguishable from "the crop happens to be
/// the whole scan".
fn crop_rect(page_bbox: [i32; 4], crop: CropEdges) -> Option<[i32; 4]> {
    if crop.left == 0 && crop.top == 0 && crop.right == 0 && crop.bottom == 0 {
        return None;
    }
    let [left, top, right, bottom] = page_bbox;
    let rect = [
        left + crop.left as i32,
        top + crop.top as i32,
        right - crop.right as i32,
        bottom - crop.bottom as i32,
    ];
    // Insets that meet or cross leave no page to describe; say nothing rather than hand
    // back an inverted rectangle an agent would reason from.
    if rect[0] >= rect[2] || rect[1] >= rect[3] {
        return None;
    }
    Some(rect)
}

fn carea_gap_view(gap: &HorizontalTbGap) -> CareaGapView {
    CareaGapView {
        gap_px: gap.gap_px,
        gap_leading: gap.gap_leading,
        x_overlap: gap.x_overlap,
        left_delta: gap.left_delta,
        right_delta: gap.right_delta,
    }
}

fn carea_cluster_view(cluster: &HorizontalTbCluster) -> CareaClusterView {
    CareaClusterView {
        label: cluster.label.clone(),
        summary: cluster.summary.clone(),
        kind: cluster.kind.name().to_string(),
        carea_ids: cluster.ids.clone(),
        bbox: cluster.bbox.0,
        contiguous: cluster.contiguous,
        between: cluster.between.clone(),
        gaps: cluster.gaps.iter().map(carea_gap_view).collect(),
    }
}

/// Build the agent-facing view of a parsed page.
pub fn page_view(
    machine_name: &str,
    page_ref: &PageRef,
    has_edits: bool,
    page: &HocrPage,
    crop_edges: CropEdges,
    hints: &[Hint],
    neighbours: &[HocrPage],
    include_lines: bool,
    include_words: bool,
) -> PageView {
    let stats = features::page_stats(page);
    let repeats = features::repeating_block_ids(page, neighbours);

    let items = horizontal_tb::carea_items(page);
    let clusters = horizontal_tb::cluster(&items, stats.body_leading, &Default::default());

    PageView {
        machine_name: machine_name.to_string(),
        stem: page_ref.stem.clone(),
        name: page_ref.name.clone(),
        scan: page_ref.scan.clone(),
        has_edits,
        page_bbox: page.bbox.0,
        crop: crop_rect(page.bbox.0, crop_edges),
        body_leading: stats.body_leading,
        median_line_height: stats.median_line_height,
        carea_clusters: clusters.iter().map(carea_cluster_view).collect(),
        careas: page
            .careas
            .iter()
            .map(|c| carea_view(c, &stats, &repeats, include_lines, include_words))
            .collect(),
        // Every kind, garbage included. A complete account of what the user marked
        // is easier to reason from than a list with a hole in it, and an agent that
        // knows a mark is dirt knows not to go looking.
        hints: hint_views(hints),
    }
}

// ── FOCUS ────────────────────────────────────────────────────────────────────

/// Confirmation of where the user interface has been pointed.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct FocusView {
    pub machine_name: String,
    /// The page the UI was moved to, by stem.
    pub stem: String,
    /// The page number as printed in the book, for talking to the user about it.
    pub name: String,
    pub mode: String,
    /// The URL now showing in the user's browser.
    pub url: String,
}

// ── HEADINGS ─────────────────────────────────────────────────────────────────

/// One run of consecutive lines that might be the heading you asked for.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct HeadingCandidate {
    /// The page this run was found on, by stem. With `page_radius` above 0 this may be
    /// a neighbour of the page you asked for.
    pub stem: String,
    /// That page's number as printed in the book.
    pub name: String,
    /// The carea the run sits in. A run never spans two careas.
    pub carea_id: String,
    /// The block or blocks the run covers, in document order. These are the ids to pass
    /// to `mark_heading`.
    pub block_ids: Vec<String>,
    /// The individual lines the run is made of. Useful with `get_block_image` to look at
    /// exactly what matched.
    pub line_ids: Vec<String>,
    /// The run's text as it reads on the page.
    pub text: String,
    /// How well it matches, from 0.0 to 1.0. An edit-distance score, so OCR errors cost
    /// a little and a wholly different heading costs a lot.
    pub score: f64,
    /// What was ignored at the front of the run because `ignore_leading` matched it,
    /// e.g. `chapter 4`. `null` when nothing was ignored.
    pub prefix_ignored: Option<String>,
    /// What marking this run would take:
    /// `retype` — it is exactly one whole block, so `mark_heading` just retypes it;
    /// `merge_blocks` — several whole consecutive blocks, which `mark_heading` merges
    /// first;
    /// `split_needed` — only part of a block, because OCR glued the heading to the text
    /// around it. `mark_heading` refuses these: splitting a block is a hand operation in
    /// the Folios editor. Report the entry as unmatched and say why.
    pub action: String,
    /// When `action` is `split_needed`, the other lines in that block — the ones that
    /// are not part of the heading.
    pub sibling_line_ids: Vec<String>,
    /// Bounding box `[left, top, right, bottom]` of the whole run, in scan pixels.
    pub bbox: [i32; 4],
    /// True when this text also appears at the same height on a nearby page, which means
    /// it is a running header, not the heading you are looking for.
    pub repeats_across_pages: bool,
}

/// What was found for one table-of-contents entry.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct TargetMatches {
    /// The entry you asked about, unchanged.
    pub target: String,
    /// What it was reduced to for comparison. Worth reading when a match surprises you.
    pub normalised_target: String,
    /// `unique` — one clear winner, safe to mark;
    /// `ambiguous` — two or more runs score alike, so look before you mark;
    /// `none` — nothing on the pages searched resembles this entry.
    pub verdict: String,
    /// What to do about this result, in words.
    pub advice: String,
    /// Best candidates first.
    pub candidates: Vec<HeadingCandidate>,
}

/// The result of looking for several table-of-contents entries on one page.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct HeadingSearch {
    pub machine_name: String,
    /// Every page actually searched, by stem — the one you named plus any neighbours
    /// `page_radius` brought in.
    pub searched: Vec<String>,
    /// One entry per target, in the order you gave them.
    pub results: Vec<TargetMatches>,
}

// ── LAYOUTS ──────────────────────────────────────────────────────────────────

/// A carea that now carries a layout.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct AssignedLayout {
    pub carea_id: String,
    /// The layout it now has. `null` means the assignment was cleared.
    pub layout: Option<String>,
}

/// A carea that was left alone because it already had a layout.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct SkippedLayout {
    pub carea_id: String,
    /// The layout it kept. Nothing was written for this carea.
    pub kept: String,
    /// What you asked for, which was not applied. `null` if you asked to clear it.
    pub requested: Option<String>,
}

/// A group of careas that became one.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct MergedCareas {
    /// The carea that survives and now carries the layout: the first of the group in
    /// document order, which is not necessarily the first id you passed. The others no
    /// longer exist.
    pub carea_id: String,
    /// The careas that were merged into `carea_id` and are gone. Any ids you were
    /// holding for them are stale — call `get_page` again before using them.
    pub merged_from: Vec<String>,
    /// The layout `carea_id` now has. `null` means the group was left without one.
    pub layout: Option<String>,
    /// Layouts the merged-away careas carried, which the merge discarded. Not empty only
    /// when you passed `reassign: true`, since otherwise the merge would have been
    /// refused.
    pub dropped_layouts: Vec<String>,
    /// Flows the merged-away careas carried, which the merge discarded. A flow is the
    /// reading stream a carea belongs to: if one of these mattered, set it again on
    /// `carea_id` in the Folios editor.
    pub dropped_flows: Vec<String>,
}

/// What `assign_layouts` did to the page.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct AssignLayoutsResult {
    pub machine_name: String,
    pub stem: String,
    /// The page number as printed in the book.
    pub name: String,
    /// The careas that were changed without being merged, with the layout each now has.
    /// A group that was merged reports its own layout under `merged` instead, so nothing
    /// appears in both.
    pub assigned: Vec<AssignedLayout>,
    /// The groups of careas that were merged into one. Every id listed in a group's
    /// `merged_from` no longer exists.
    pub merged: Vec<MergedCareas>,
    /// The careas that already had a layout and were therefore left untouched. Empty
    /// when you passed `reassign: true`. If this is not empty and you meant to replace
    /// those layouts, ask the user before calling again with `reassign` — somebody chose
    /// them, quite possibly by hand.
    pub skipped: Vec<SkippedLayout>,
    /// Careas on this page that still have no layout, by id. The page is only finished
    /// when this is empty. A carea that stays here because no layout describes it is the
    /// signal to stop: show the user the page in `edit` mode and ask them to rework it.
    pub unassigned_carea_ids: Vec<String>,
    /// False when nothing needed changing and no file was written.
    pub changed: bool,
    /// Anything the user should know about what just happened.
    pub warnings: Vec<String>,
    /// Where to look at the result in the user's browser.
    pub folio_url: String,
}

// ── FLOWS ─────────────────────────────────────────────────────────────────

/// A carea that now carries a flow.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct AssignedFlow {
    pub carea_id: String,
    /// The flow it now has. `null` means the assignment was cleared.
    pub flow: Option<String>,
}

/// A carea that was left alone because it already had a flow.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct SkippedFlow {
    pub carea_id: String,
    /// The flow it kept. Nothing was written for this carea.
    pub kept: String,
    /// What you asked for, which was not applied. `null` if you asked to clear it.
    pub requested: Option<String>,
}

/// A group of careas that became one, in the course of a flow assignment.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct MergedCareasForFlow {
    /// The carea that survives and now carries the flow: the first of the group in
    /// document order, which is not necessarily the first id you passed. The others no
    /// longer exist.
    pub carea_id: String,
    /// The careas that were merged into `carea_id` and are gone. Any ids you were
    /// holding for them are stale — call `get_page` again before using them.
    pub merged_from: Vec<String>,
    /// The flow `carea_id` now has. `null` means the group was left without one.
    pub flow: Option<String>,
    /// Flows the merged-away careas carried, which the merge discarded. Not empty only
    /// when you passed `reassign: true`, since otherwise the merge would have been
    /// refused.
    pub dropped_flows: Vec<String>,
    /// Layouts the merged-away careas carried, which the merge discarded. A layout is
    /// the area of the page a carea occupies: if one of these mattered, set it again on
    /// `carea_id` with `assign_layouts` or in the Folios editor.
    pub dropped_layouts: Vec<String>,
}

/// What `assign_flows` did to the page.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct AssignFlowsResult {
    pub machine_name: String,
    pub stem: String,
    /// The page number as printed in the book.
    pub name: String,
    /// The careas that were changed without being merged, with the flow each now has. A
    /// group that was merged reports its own flow under `merged` instead, so nothing
    /// appears in both.
    pub assigned: Vec<AssignedFlow>,
    /// The groups of careas that were merged into one. Every id listed in a group's
    /// `merged_from` no longer exists.
    pub merged: Vec<MergedCareasForFlow>,
    /// The careas that already had a flow and were therefore left untouched. Empty when
    /// you passed `reassign: true`. If this is not empty and you meant to replace those
    /// flows, ask the user before calling again with `reassign` — somebody chose them,
    /// quite possibly by hand.
    pub skipped: Vec<SkippedFlow>,
    /// Careas on this page that still have no flow, by id. The page is only finished
    /// when this is empty. A carea that stays here because no flow describes it is the
    /// signal to stop: show the user the page in `edit` mode and ask them to rework it.
    pub unassigned_carea_ids: Vec<String>,
    /// False when nothing needed changing and no file was written.
    pub changed: bool,
    /// Anything the user should know about what just happened.
    pub warnings: Vec<String>,
    /// Where to look at the result in the user's browser.
    pub folio_url: String,
}

/// What `mark_heading` did to the book.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct MarkHeadingResult {
    pub machine_name: String,
    pub stem: String,
    /// The page number as printed in the book.
    pub name: String,
    /// The block that now carries the heading. After a merge this is the first of the
    /// blocks you passed; the others no longer exist.
    pub block_id: String,
    /// The kind it now has.
    pub kind: String,
    /// The heading's text, so you can check it against the table of contents entry.
    pub text: String,
    /// The blocks that were merged away into `block_id`, if any.
    pub merged_from: Vec<String>,
    /// False when the block already had this kind and nothing was written.
    pub changed: bool,
    /// Whether the structure database gained a headline row for this block. False means
    /// the page has no printed name yet, so the heading cannot be recorded against one —
    /// tell the user, because the mark itself is otherwise invisible outside the page.
    pub headline_recorded: bool,
    /// Anything the user should know about what just happened.
    pub warnings: Vec<String>,
    /// Where to look at the result in the user's browser.
    pub folio_url: String,
}

/// One word a text correction touched.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct ChangedWord {
    pub word_id: String,
    /// What the word says now.
    pub text: String,
    /// What it said before. Check this against what you meant to correct: an id that had
    /// gone stale will show a word you were not aiming at, and the fix is to read the
    /// page again rather than to guess the right id.
    pub previous_text: String,
    /// The confidence the word now carries. The figure you sent, or the one it already
    /// had when you sent none.
    pub wconf: i32,
    /// The confidence it carried before, which for an uncorrected word is Tesseract's
    /// own reading of how clear the pixels were.
    pub previous_wconf: i32,
    /// False when the word already said this at this confidence and nothing was written.
    pub changed: bool,
}

/// What `change_word_texts` did to the book.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct ChangeWordTextsResult {
    pub machine_name: String,
    pub stem: String,
    /// The page number as printed in the book.
    pub name: String,
    /// Every word in the call, with what it said before and what it says now.
    pub words: Vec<ChangedWord>,
    /// False when every word already said what you asked for, at the confidence you
    /// gave, and no file was written.
    pub changed: bool,
    /// Anything the user should know about what just happened.
    pub warnings: Vec<String>,
    /// Where to look at the result in the user's browser.
    pub folio_url: String,
}

/// What `remove_items` did to the book.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct RemoveItemsResult {
    pub machine_name: String,
    pub stem: String,
    /// The page number as printed in the book.
    pub name: String,
    /// The tier that was removed: `word`, `line`, `block` or `carea`.
    pub kind: String,
    /// The ids you asked for that are now gone, in the order you gave them.
    pub removed: Vec<String>,
    /// Elements you did not name that went with them, because your removals left them
    /// empty: the line whose last word you took, the block that was that line's last, the
    /// carea that was that block's last. Read these before you act on ids you read
    /// earlier — they are the part of the page that moved without being asked to.
    pub cascaded: Vec<String>,
    /// False when nothing was removed and no file was written.
    pub changed: bool,
    /// Anything the user should know about what just happened.
    pub warnings: Vec<String>,
    /// Where to look at the result in the user's browser.
    pub folio_url: String,
}

/// One container as `shuffle` left it.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct ShuffledContainer {
    pub id: String,
    /// What it holds now, in order.
    pub children: Vec<String>,
    /// Its box as `[left, top, right, bottom]`, recomputed from what it holds. An image
    /// block keeps the box that was drawn for it.
    pub bbox: [i32; 4],
    /// True if this container did not exist before the call.
    pub minted: bool,
}

/// What `shuffle` did to the book.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct ShuffleResult {
    pub machine_name: String,
    pub stem: String,
    /// The page number as printed in the book.
    pub name: String,
    /// The tier that was rebuilt.
    pub kind: String,
    /// Every container in the parent now, in reading order -- the ones you rebuilt and
    /// the ones you left alone together, because the page reads as a sequence and your
    /// next decision is about the whole of it.
    pub containers: Vec<ShuffledContainer>,
    /// Containers that no longer exist: emptied by your arrangement, or taken apart by it
    /// and not named again. Their content moved; they did not survive it.
    pub dissolved: Vec<String>,
    /// Ids minted for the containers you asked for without naming. Use these, not names
    /// of your own, in anything that refers to them afterwards.
    pub minted: Vec<String>,
    /// The elements that ended up somewhere other than where they were.
    pub moved: Vec<String>,
    /// False when the arrangement described the page as it already was, and no file was
    /// written.
    pub changed: bool,
    /// Anything the user should know about what just happened.
    pub warnings: Vec<String>,
    /// Where to look at the result in the user's browser.
    pub folio_url: String,
}

/// Map a matcher candidate onto the agent-facing shape.
pub fn heading_candidate(
    cand: &Candidate,
    page_ref: &PageRef,
    repeats: &HashSet<String>,
) -> HeadingCandidate {
    HeadingCandidate {
        stem: page_ref.stem.clone(),
        name: page_ref.name.clone(),
        carea_id: cand.carea_id.clone(),
        block_ids: cand.block_ids.clone(),
        line_ids: cand.line_ids.clone(),
        text: cand.text.clone(),
        score: (cand.score * 1000.0).round() / 1000.0,
        prefix_ignored: cand.prefix_ignored.clone(),
        action: cand.action.as_str().to_string(),
        sibling_line_ids: cand.sibling_line_ids.clone(),
        bbox: cand.bbox,
        repeats_across_pages: cand.block_ids.iter().any(|id| repeats.contains(id)),
    }
}

// ── WORK ITEMS ───────────────────────────────────────────────────────────────

/// One line of conversation on a work item.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct WorkReplyView {
    /// Who wrote it: `human` or `agent`.
    pub by: String,
    /// The name they go by, when they gave one. Display only.
    pub label: Option<String>,
    /// When, as RFC 3339 in UTC.
    pub at: String,
    pub text: String,
}

/// A work item: something to be done on a book, a page or a section, written
/// by the user or by an agent and closed by either.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct WorkItemView {
    /// The item's id, such as `wi-11`. Pass this to complete_work_item,
    /// reply_to_work_item, update_work_item and delete_work_item. Ids are never
    /// reused, so one quoted in an earlier conversation still means the same
    /// item -- or nothing at all, if it has since been deleted.
    pub id: String,
    /// `message`, `note`, `rescan`, `fix_hocr` or `interpret_word`.
    pub kind: String,
    /// `open` or `done`.
    pub status: String,
    /// `book`, `page` or `section`.
    pub scope: String,
    /// The page's scan stem, for a page-scoped item. This is the value the
    /// other tools take.
    pub page: Option<String>,
    /// The page number as printed in the book. This is what to call the page
    /// when talking to the user. Absent when the page has no printed name.
    pub page_name: Option<String>,
    /// The section's `path_id`, for a section-scoped item.
    pub section: Option<String>,
    /// The hOCR careas, blocks, lines or words this item is about.
    ///
    /// These go stale: merging, splitting or rescanning renumbers the elements
    /// on a page, so an id filed days ago may no longer be there. Nothing
    /// repairs them, and an id that no longer resolves is not an error -- read
    /// `excerpt` to see what the item was about and find the text again.
    pub element_ids: Vec<String>,
    /// One short line naming what has to be done.
    pub title: String,
    /// The detail, when there is any.
    pub body: Option<String>,
    /// What the text said when the item was written, which is how an item
    /// stays meaningful after its element ids have gone stale.
    pub excerpt: Option<String>,
    /// Who wrote it: `human` or `agent`. An item the user wrote is theirs;
    /// reply to it rather than rewriting it, unless they have asked you to
    /// change it.
    pub author: String,
    /// The name the author goes by, when one was given.
    pub author_label: Option<String>,
    /// Who the item is waiting on: `human`, `agent` or `anyone`. An item with
    /// `agent` is work the user has left for you.
    pub audience: String,
    /// RFC 3339, UTC.
    pub created_at: String,
    /// When it was last touched, RFC 3339, UTC.
    pub updated_at: String,
    pub closed_at: Option<String>,
    /// Who closed it: `human` or `agent`.
    pub closed_by: Option<String>,
    /// The conversation on this item, oldest first. The user's answer to an
    /// `interpret_word` question arrives here.
    pub replies: Vec<WorkReplyView>,
    /// Where the user works this item in the interface. Give them this when
    /// you want them to look at it.
    pub work_url: String,
}

/// The work items on a project.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct WorkItemList {
    pub machine_name: String,
    /// The items that matched, in the order they were filed.
    pub items: Vec<WorkItemView>,
    /// How many items matched this filter.
    pub matched: usize,
    /// How many items the project has open in total, whatever the filter.
    pub open_total: usize,
    /// How many of those open items are waiting on an agent.
    pub open_for_agent: usize,
    /// Things worth knowing about this answer, such as its having been cut
    /// short.
    pub warnings: Vec<String>,
}

/// What add_work_items filed.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct AddWorkItemsResult {
    pub machine_name: String,
    /// The items as stored, with the ids they were given.
    pub created: Vec<WorkItemView>,
    /// How many items the project now has open.
    pub open_total: usize,
    /// Things the user should be told.
    pub warnings: Vec<String>,
    /// The page where the user works these items.
    pub work_url: String,
}

/// One work item after it was changed.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct WorkItemResult {
    pub machine_name: String,
    pub item: WorkItemView,
    /// Things the user should be told.
    pub warnings: Vec<String>,
}

/// A work item that no longer exists.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct DeletedWorkItemResult {
    pub machine_name: String,
    /// The item as it was, in full. Nothing else holds a copy: this feature
    /// keeps no history, so if this deletion was a mistake, these fields are
    /// the only way to put the item back -- file it again with add_work_items
    /// before you do anything else. It will come back with a new id.
    pub deleted: WorkItemView,
    pub warnings: Vec<String>,
}

/// Map a stored work item onto the agent-facing view.
///
/// `page_name` is looked up by the caller, which holds the page database: an
/// item stores the stem, and the printed name is what the user will say.
pub fn work_item_view(
    item: &crate::routes::projects::models::WorkItem,
    machine_name: &str,
    page_name: Option<String>,
) -> WorkItemView {
    WorkItemView {
        id: item.id.clone(),
        kind: item.kind.json_name().to_string(),
        status: item.status.json_name().to_string(),
        scope: item.target.scope.json_name().to_string(),
        page: item.target.page.clone(),
        page_name: page_name.filter(|n| !n.trim().is_empty()),
        section: item.target.section.clone(),
        element_ids: item.target.element_ids.clone(),
        title: item.title.clone(),
        body: item.body.clone(),
        excerpt: item.excerpt.clone(),
        author: item.author.by.json_name().to_string(),
        author_label: item.author.label.clone(),
        audience: item.audience.json_name().to_string(),
        created_at: item.created_at.clone(),
        updated_at: item.updated_at.clone(),
        closed_at: item.closed_at.clone(),
        closed_by: item.closed_by.map(|by| by.json_name().to_string()),
        replies: item
            .replies
            .iter()
            .map(|reply| WorkReplyView {
                by: reply.author.by.json_name().to_string(),
                label: reply.author.label.clone(),
                at: reply.at.clone(),
                text: reply.text.clone(),
            })
            .collect(),
        work_url: format!("/projects/{machine_name}/work"),
    }
}

/// One page's hints after a hint batch, in full.
///
/// The whole list rather than the entries that changed: a hint is addressed by
/// its position, so anything added or removed renumbers the rest. Handing back
/// the page as it now stands is what saves the agent a `get_page` before its
/// next hint call, and what keeps it from acting on numbers that have moved.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct PageHintsView {
    /// The page identifier the tools take, from the scan filename.
    pub stem: String,
    /// The page number as printed in the book.
    pub name: String,
    /// How many hints this call put on or took off this page.
    pub changed: usize,
    /// Every hint now on the page, numbered from 1.
    pub hints: Vec<HintView>,
    /// Where to look at this page in the user's browser.
    pub folio_url: String,
}

/// What a hint batch did.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub struct HintsResult {
    pub machine_name: String,
    /// How many hints the whole batch put on or took off.
    pub changed: usize,
    /// Each page the batch touched, with its hints as they now stand.
    pub pages: Vec<PageHintsView>,
    /// Things the user should be told, chiefly that hints do nothing until the
    /// page is recognised again.
    pub warnings: Vec<String>,
}
