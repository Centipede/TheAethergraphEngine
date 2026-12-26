//! The mapping between the logical structure and the blocks that carry it.
//!
//! A page is text placed by a layouter; a section is what the writer handed the
//! layouter. This module is the correspondence between the two, and it is the
//! only place in the project that holds it.
//!
//! # One derivation, never a two-way sync
//!
//! There are exactly two authorities. The **pages** own typography: which
//! careas there are, which flow each sits in, which blocks they hold, and --
//! from Bridge mode -- whether a block continues the one before it. The
//! **structure database** owns logic: the tree, and which headline block opens
//! which section. Everything else here is derived from those two, so no
//! operation has to "update the other side". It has to recompute the derived
//! side for what it touched, which is one function called from the write paths.
//!
//! Two facts join the sides, and nothing else does:
//!
//! 1. [`Section::headline`] names a `(page, block_id)`. A section begins at
//!    that block and runs until the next sibling's headline.
//! 2. [`HocrCarea::flow`](crate::hocr_parser::HocrCarea::flow) names a flow
//!    section's `path_id`, which is already how
//!    [`structure_edit::organise_sections`](super::structure_edit::organise_sections)
//!    files a heading under the right track.
//!
//! # The machine
//!
//! The flow is the outer loop, not a per-block lookup. A node whose children
//! are parallel tracks -- a chapter with `main` and `footnotes` -- hands each
//! track the blocks of the careas assigned to it, across every page, in
//! document order. A node whose children are sequential sections cuts its
//! stream at its children's headlines. Both recurse, so a chapter's `main` flow
//! is cut at section headings while its `footnotes` flow, which contains no
//! headings at all, keeps the whole track as content of its own.
//!
//! That order matters: because the stream is partitioned by track before
//! `break_from_*` is read, a footnote carea sitting between two body careas
//! cannot interrupt a body paragraph that spans them.
//!
//! A section with no usable headline gets no cut and therefore no stream of its
//! own. That is the right answer for a floating section and for an orphaned
//! one, and it costs a flow nothing, since a flow is placed by its track rather
//! than by a heading.
//!
//! # What is written
//!
//! - `sections/mappings/<path_full>.json` -- the content blocks of one section,
//!   as `Documentation/Planning/AetherGraph.md` specifies them. Derived whole,
//!   never edited: a wrong join is repaired on the page in Bridge mode and the
//!   mapping rebuilt, which is why no `original`/`edited` pairing is wanted
//!   here and why any of these files is safe to delete.
//! - `in_section_pf` on each block, in the hOCR `title` microformat beside the
//!   carea's `flow` and `layout`. The back-reference, so a page can answer
//!   "which sections am I part of" without the structure database being read.
//!
//! The opening heading is part of its section's mapping, as a `heading`
//! content block. Keeping it out would have left the one block of a section
//! that carries no content -- and the mapping and the back-references would no
//! longer be two spellings of one fact, which is what makes a cheap "has this
//! page's contribution changed" test possible at all.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::hocr_parser::{Evidence, HocrBlockKind, HocrPage, ParserConfig};
use crate::routes::projects::models::{PageDb, Section, StructureDb, SubsectionType};
use crate::routes::projects::storage;

// ── THE MAPPING FILE ─────────────────────────────────────────────────

/// What one logical content block is made of.
///
/// `textblocks` keeps the name the planning document uses even for an image
/// block, since the mapping is a list of hOCR block ids whatever those blocks
/// turned out to hold.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BlockRun {
    pub page: String,
    pub textblocks: Vec<String>,
}

/// What a content block is: the hOCR kinds collapsed to what a compiled
/// document distinguishes.
///
/// Every heading kind lands on `Heading`. The level is not lost -- the section
/// tree carries it, and a heading inside a section's own content is one the
/// operator has not turned into a section, where the level is a page-level fact
/// a reader of the mapping has no use for.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ContentKind {
    Paragraph,
    Heading,
    Image,
    Table,
    List,
}

impl From<HocrBlockKind> for ContentKind {
    fn from(kind: HocrBlockKind) -> Self {
        match kind {
            HocrBlockKind::Paragraph => ContentKind::Paragraph,
            HocrBlockKind::Image => ContentKind::Image,
            HocrBlockKind::Table => ContentKind::Table,
            HocrBlockKind::List => ContentKind::List,
            _ => ContentKind::Heading,
        }
    }
}

/// One logical block of a section: a paragraph, an image, a heading.
///
/// `blocks` is one entry per page, in reading order, so a paragraph broken
/// across a page turn comes out as one content block citing two pages -- which
/// is the whole reason the mapping exists.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ContentBlock {
    #[serde(rename = "type")]
    pub kind: ContentKind,
    pub blocks: Vec<BlockRun>,
}

/// The mapping of one section, as it is stored.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SectionMapping {
    pub book_mn: String,
    pub path_full: String,
    #[serde(rename = "content-blocks")]
    pub content_blocks: Vec<ContentBlock>,
}

// ── PURE CORE ────────────────────────────────────────────────────────

/// One block, reduced to what the mapping machine reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockFact {
    pub id: String,
    pub kind: ContentKind,
    /// Whether this block starts a new logical block rather than continuing the
    /// one before it, as far as its own edge is concerned.
    pub break_from_preceding: Evidence,
    pub break_from_following: Evidence,
    /// The back-reference the page currently carries, which the next rebuild
    /// will overwrite.
    pub in_section_pf: Option<String>,
}

/// One carea: the track it belongs to, and the blocks in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CareaFact {
    pub flow: Option<String>,
    pub blocks: Vec<BlockFact>,
}

/// One page, in document order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageFacts {
    pub page_name: String,
    pub careas: Vec<CareaFact>,
}

/// Reduce a parsed page to the facts the machine reads.
pub fn page_facts(page: &HocrPage, page_name: &str) -> PageFacts {
    PageFacts {
        page_name: page_name.to_string(),
        careas: page
            .careas
            .iter()
            .map(|carea| CareaFact {
                flow: carea.flow.clone().filter(|f| !f.is_empty()),
                blocks: carea
                    .blocks
                    .iter()
                    .map(|block| BlockFact {
                        id: block.id.clone(),
                        kind: ContentKind::from(block.kind),
                        break_from_preceding: block.hints.break_from_preceding,
                        break_from_following: block.hints.break_from_following,
                        in_section_pf: block.in_section_pf.clone(),
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// Everything one pass derived, before any of it is written.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct BookMap {
    /// One per section that holds content, in the order the book reads.
    pub mappings: Vec<SectionMapping>,
    /// `page -> block_id -> path_full`: the back-reference as it should be.
    pub assignments: HashMap<String, HashMap<String, String>>,
    /// Every section the tree currently holds that is not orphaned.
    pub live_paths: BTreeSet<String>,
    /// Blocks that belong to no section: front matter before the first
    /// heading, a track no flow claims. Not an error -- a book is ingested
    /// before it is structured -- but worth reporting.
    pub blocks_unassigned: usize,
}

/// One block of the book, with the page and the track it was found in.
struct Slot<'a> {
    page: &'a str,
    flow: Option<&'a str>,
    block: &'a BlockFact,
}

/// Derive the whole book's mapping from the pages and the tree.
///
/// `pages` must be in book order; nothing here sorts them, because the order a
/// book reads in lives in the page database and this function is also driven
/// from tests that spell it out.
pub fn build(book_mn: &str, db: &StructureDb, pages: &[PageFacts]) -> BookMap {
    let slots: Vec<Slot> = pages
        .iter()
        .flat_map(|page| {
            page.careas.iter().flat_map(move |carea| {
                carea.blocks.iter().map(move |block| Slot {
                    page: &page.page_name,
                    flow: carea.flow.as_deref(),
                    block,
                })
            })
        })
        .collect();

    let mut out = BookMap::default();
    collect_live_paths(&db.sections, "", &mut out.live_paths);

    let stream: Vec<usize> = (0..slots.len()).collect();
    place(
        book_mn,
        &slots,
        &stream,
        "",
        &db.sections,
        SubsectionType::Sections,
        None,
        &mut out,
    );

    out
}

/// Hand `stream` to the children of one node, then keep what is left.
///
/// The node is named by `node_path`, empty for the book itself, whose leftover
/// blocks belong to no section at all.
#[allow(clippy::too_many_arguments)]
fn place(
    book_mn: &str,
    slots: &[Slot],
    stream: &[usize],
    node_path: &str,
    children: &[Section],
    organised: SubsectionType,
    default_flow: Option<&str>,
    out: &mut BookMap,
) {
    if children.is_empty() {
        emit(book_mn, slots, stream, node_path, out);
        return;
    }

    match organised {
        SubsectionType::Flows => {
            // Partition by track. A carea naming a track this node does not
            // carry falls to the default flow, the same resolution
            // `structure_edit::flow_container` makes when filing a heading:
            // the flow vocabulary is the project's, and a mapping is not the
            // place to invent one.
            let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); children.len()];
            let mut leftover = Vec::new();
            let default_index =
                default_flow.and_then(|name| children.iter().position(|c| c.path_id == name));

            for &i in stream {
                let target = slots[i]
                    .flow
                    .and_then(|flow| children.iter().position(|c| c.path_id == flow))
                    .or(default_index);
                match target {
                    Some(k) => buckets[k].push(i),
                    None => leftover.push(i),
                }
            }

            // Only reachable where a node organises its children into tracks
            // and names no default, which validation refuses to save. Keeping
            // the blocks on the parent reports the breakage instead of hiding
            // it in whichever track came first.
            emit(book_mn, slots, &leftover, node_path, out);

            for (child, bucket) in children.iter().zip(buckets) {
                recurse(book_mn, slots, &bucket, node_path, child, out);
            }
        }
        SubsectionType::Sections => {
            // Cut at the children's headlines. Positions come from the stream,
            // so a child whose heading sits on a page the parent does not
            // reach simply has no cut and gets nothing.
            let mut cuts: Vec<(usize, usize)> = Vec::new();
            for (k, child) in children.iter().enumerate() {
                if child.is_orphaned {
                    continue;
                }
                let Some(headline) = &child.headline else {
                    continue;
                };
                if let Some(at) = stream.iter().position(|&i| {
                    slots[i].page == headline.page && slots[i].block.id == headline.block_id
                }) {
                    cuts.push((at, k));
                }
            }
            cuts.sort_by_key(|(at, _)| *at);
            cuts.dedup_by_key(|(at, _)| *at);

            let first = cuts.first().map(|(at, _)| *at).unwrap_or(stream.len());
            emit(book_mn, slots, &stream[..first], node_path, out);

            for (n, (at, k)) in cuts.iter().enumerate() {
                let end = cuts.get(n + 1).map(|(at, _)| *at).unwrap_or(stream.len());
                recurse(book_mn, slots, &stream[*at..end], node_path, &children[*k], out);
            }

            // A child with no cut still has to be visited: its own subsections
            // may be linked to headings, and anything under it that is
            // likewise unplaced has to be reported rather than skipped.
            let placed: HashSet<usize> = cuts.iter().map(|(_, k)| *k).collect();
            for (k, child) in children.iter().enumerate() {
                if !placed.contains(&k) {
                    recurse(book_mn, slots, &[], node_path, child, out);
                }
            }
        }
    }
}

fn recurse(
    book_mn: &str,
    slots: &[Slot],
    stream: &[usize],
    parent_path: &str,
    child: &Section,
    out: &mut BookMap,
) {
    let path = if parent_path.is_empty() {
        child.path_id.clone()
    } else {
        format!("{parent_path}.{}", child.path_id)
    };
    place(
        book_mn,
        slots,
        stream,
        &path,
        &child.subsections,
        child.subsection_type,
        child.subsection_default_flow.as_deref(),
        out,
    );
}

/// Turn the blocks a node kept into its mapping, and record the back-reference.
fn emit(book_mn: &str, slots: &[Slot], stream: &[usize], node_path: &str, out: &mut BookMap) {
    if node_path.is_empty() {
        out.blocks_unassigned += stream.len();
        return;
    }
    if stream.is_empty() {
        return;
    }

    for &i in stream {
        out.assignments
            .entry(slots[i].page.to_string())
            .or_default()
            .insert(slots[i].block.id.clone(), node_path.to_string());
    }

    out.mappings.push(SectionMapping {
        book_mn: book_mn.to_string(),
        path_full: node_path.to_string(),
        content_blocks: content_blocks(slots, stream),
    });
}

/// Group a node's blocks into logical blocks, joining what the pages say
/// belongs together.
fn content_blocks(slots: &[Slot], stream: &[usize]) -> Vec<ContentBlock> {
    let mut out: Vec<ContentBlock> = Vec::new();
    let mut previous: Option<usize> = None;

    for &i in stream {
        let slot = &slots[i];
        let joins = previous.is_some_and(|p| {
            slot.kind_joins(&slots[p]) && joins(slots[p].block, slot.block)
        });

        if joins {
            let run = out.last_mut().expect("a join implies a previous block");
            match run.blocks.last_mut() {
                Some(last) if last.page == slot.page => last.textblocks.push(slot.block.id.clone()),
                _ => run.blocks.push(BlockRun {
                    page: slot.page.to_string(),
                    textblocks: vec![slot.block.id.clone()],
                }),
            }
        } else {
            out.push(ContentBlock {
                kind: slot.block.kind,
                blocks: vec![BlockRun {
                    page: slot.page.to_string(),
                    textblocks: vec![slot.block.id.clone()],
                }],
            });
        }

        previous = Some(i);
    }

    out
}

impl Slot<'_> {
    /// Only prose continues. An image or a heading is one logical block
    /// whatever its neighbours claim, and two of them in a row are two blocks.
    fn kind_joins(&self, previous: &Slot) -> bool {
        self.block.kind == ContentKind::Paragraph && previous.block.kind == ContentKind::Paragraph
    }
}

/// Whether `next` continues `previous`, by what the two blocks say about the
/// edge between them.
///
/// Both sides get a vote, and the firmer one wins: an operator's `assigned`
/// beats a detector's `suggested`, whichever side of the boundary it sits on.
/// Where the two are equally firm and disagree, the answer is a break --
/// Bridge mode shows that as a conflict, and joining two paragraphs that may
/// not belong together buries the problem inside a compiled paragraph, while
/// leaving them apart keeps it where it can be seen and fixed.
///
/// Silence is also a break. A page that has never been bridged yields one
/// logical block per hOCR block, which is the honest reading of a page nobody
/// has looked at yet.
fn joins(previous: &BlockFact, next: &BlockFact) -> bool {
    let from_next = (rank(next.break_from_preceding), next.break_from_preceding.is_true());
    let from_previous = (
        rank(previous.break_from_following),
        previous.break_from_following.is_true(),
    );

    let (strongest, other) = if from_next.0 >= from_previous.0 {
        (from_next, from_previous)
    } else {
        (from_previous, from_next)
    };

    match strongest {
        (0, _) => false,
        (rank, Some(false)) => !matches!(other, (r, Some(true)) if r == rank),
        _ => false,
    }
}

/// How firmly a piece of evidence is held.
///
/// `Undetermined` and `Error` rank with silence: both mean the test ran and
/// settled nothing, which is not a claim about the edge.
fn rank(evidence: Evidence) -> u8 {
    match evidence {
        Evidence::Assigned(_) => 3,
        Evidence::Determined(_) => 2,
        Evidence::Suggested(_) => 1,
        _ => 0,
    }
}

fn collect_live_paths(sections: &[Section], prefix: &str, out: &mut BTreeSet<String>) {
    for section in sections {
        let path = if prefix.is_empty() {
            section.path_id.clone()
        } else {
            format!("{prefix}.{}", section.path_id)
        };
        if !section.is_orphaned {
            out.insert(path.clone());
        }
        collect_live_paths(&section.subsections, &path, out);
    }
}

// ── WHAT ONE PAGE CONTRIBUTES ────────────────────────────────────────

/// A fingerprint of everything on a page that the mapping is derived from.
///
/// Word text is not in it, and neither is a bbox: an operator correcting OCR
/// does not move a paragraph from one section to another. What is in it is the
/// track of each carea, the id and kind of each block, and both of its break
/// verdicts -- change any of those and the mapping can change with it.
///
/// Compared before and after a page is written, which is what keeps an ordinary
/// edit from paying for a rebuild. It deliberately leaves `in_section_pf` out:
/// that is the derived side, and a rebuild writing it back is not a reason to
/// rebuild again.
pub fn fingerprint(page: &HocrPage) -> String {
    let mut out = String::new();
    for carea in &page.careas {
        out.push_str(carea.flow.as_deref().unwrap_or("-"));
        out.push('|');
        for block in &carea.blocks {
            out.push_str(&block.id);
            out.push(':');
            out.push_str(&format!("{:?}", block.kind));
            out.push(':');
            out.push_str(&block.hints.break_from_preceding.to_hocr_string());
            out.push(':');
            out.push_str(&block.hints.break_from_following.to_hocr_string());
            out.push(';');
        }
        out.push('\n');
    }
    out
}

// ── I/O ──────────────────────────────────────────────────────────────

/// What a rebuild did.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct MapReport {
    /// Pages whose hOCR was read.
    pub pages_read: usize,
    /// Pages passed over: unnamed, sharing a name with another page, or with no
    /// hOCR on disk. A page that has never been recognised contributes nothing.
    pub pages_skipped: usize,
    /// Sections that came out holding content.
    pub sections_mapped: usize,
    pub mappings_written: usize,
    /// Mapping files deleted: a section that has gone, been orphaned, or lost
    /// every block it had.
    pub mappings_removed: usize,
    /// Compilation folders deleted, for the same reasons.
    pub compilations_removed: usize,
    /// Compilation folders carried over to a section's new name, because the
    /// section moved rather than went.
    pub compilations_renamed: usize,
    /// Pages whose hOCR was rewritten because a back-reference changed.
    pub pages_rewritten: usize,
    pub blocks_unassigned: usize,
}

/// Rebuild every mapping in the book, and say what happened.
///
/// Whole-book by design. A section's stream is cut from the book's, so a
/// heading appearing on one page changes what every later page belongs to;
/// there is no honest way to rebuild part of it. What keeps that affordable is
/// that nothing calls this unless a page's [`fingerprint`] actually changed --
/// see [`sync_page`].
///
/// Pages are rewritten only where a back-reference differs, so a rebuild that
/// confirms what is already on disk writes nothing at all.
pub fn rebuild(projects_dir: &PathBuf, machine_name: &str) -> Result<MapReport, String> {
    let db = storage::try_load_structure_db(&storage::structuredb_path(projects_dir, machine_name))?;
    let page_db = storage::load_page_db(&storage::pagedb_path(projects_dir, machine_name));

    let mut report = MapReport::default();
    let mut pages: Vec<(String, String, HocrPage)> = Vec::new();
    for (page_name, stem) in ordered_pages(&page_db) {
        match read_page(projects_dir, machine_name, &stem) {
            Some(page) => {
                report.pages_read += 1;
                pages.push((page_name, stem, page));
            }
            None => report.pages_skipped += 1,
        }
    }

    let facts: Vec<PageFacts> = pages
        .iter()
        .map(|(page_name, _, page)| page_facts(page, page_name))
        .collect();
    let map = build(machine_name, &db, &facts);

    report.sections_mapped = map.mappings.len();
    report.blocks_unassigned = map.blocks_unassigned;

    // 1. The back-reference, into the pages that need it.
    let empty = HashMap::new();
    for (page_name, stem, page) in pages.iter_mut() {
        let wanted = map.assignments.get(page_name).unwrap_or(&empty);
        let mut changed = false;
        for carea in page.careas.iter_mut() {
            for block in carea.blocks.iter_mut() {
                let assigned = wanted.get(&block.id).cloned();
                if block.in_section_pf != assigned {
                    block.in_section_pf = assigned;
                    changed = true;
                }
            }
        }
        if changed {
            page.page_id = stem.clone();
            storage::save_hocr_edited(projects_dir, machine_name, stem, &page.to_hocr_html())
                .map_err(|e| format!("could not write hOCR for '{stem}': {e}"))?;
            report.pages_rewritten += 1;
        }
    }

    // 2. The mapping files.
    let dir = storage::mappings_dir(projects_dir, machine_name);
    let mut wanted = BTreeSet::new();
    for mapping in &map.mappings {
        wanted.insert(mapping.path_full.clone());
        if write_mapping(&dir, mapping)? {
            report.mappings_written += 1;
        }
    }

    // 3. Prune. A mapping or a compilation whose section no longer holds
    //    content is removed rather than left behind: `sections/` is a folder
    //    the operator browses, and a compiled chapter that has lost its
    //    headline is worse there than no folder at all. Nothing is lost -- the
    //    section's own properties stay in `sectiondata.json`, and the next
    //    rebuild restores everything removed here.
    //    A section that moved is the exception: its compiled text is still
    //    correct, since nothing about a section's content depends on where it
    //    sits, so the folder is carried over to the new name rather than
    //    deleted for a later recompile to recreate.
    let compilations = storage::compilations_dir(projects_dir, machine_name);
    report.compilations_renamed =
        rename_moved_compilations(&dir, &compilations, &wanted, &map.mappings)?;
    report.mappings_removed = prune_mappings(&dir, &wanted)?;
    report.compilations_removed = prune_compilations(&compilations, &wanted)?;

    Ok(report)
}

/// The same pass, for a caller that cannot be handed a failure.
///
/// Every write-triggered path is like this: the hOCR or the structure database
/// has already been saved, so a mapping failure must not turn a successful edit
/// into a 500. Failures are logged.
pub fn rebuild_quietly(projects_dir: &PathBuf, machine_name: &str) {
    if let Err(e) = rebuild(projects_dir, machine_name) {
        eprintln!("section map: {e}");
    }
}

/// Whether this project has any mapping at all.
///
/// A book nobody has compiled a section of pays nothing for any of this, which
/// is what lets the page-write path call in unconditionally.
pub fn has_mappings(projects_dir: &PathBuf, machine_name: &str) -> bool {
    std::fs::read_dir(storage::mappings_dir(projects_dir, machine_name))
        .map(|mut entries| {
            entries.any(|entry| {
                entry
                    .map(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

/// The fingerprint of the page as it stands on disk, for a caller about to
/// overwrite it.
///
/// `None` means there is nothing to compare against -- no mappings in this
/// project -- and the caller can skip the whole question. An unreadable page
/// comes back as a fingerprint that matches nothing, so a rebuild happens
/// rather than being silently skipped.
pub fn fingerprint_on_disk(
    projects_dir: &PathBuf,
    machine_name: &str,
    stem: &str,
) -> Option<String> {
    if !has_mappings(projects_dir, machine_name) {
        return None;
    }
    Some(
        read_page(projects_dir, machine_name, stem)
            .map(|page| fingerprint(&page))
            .unwrap_or_default(),
    )
}

/// Keep the mappings in step with a page that has just been written.
///
/// `before` is what [`fingerprint_on_disk`] returned before the write. Nothing
/// happens unless the page's structure actually changed, so correcting a word
/// costs one page parse and no rebuild.
pub fn sync_page(
    projects_dir: &PathBuf,
    machine_name: &str,
    before: Option<String>,
    page: &HocrPage,
) {
    let Some(before) = before else {
        return;
    };
    if before == fingerprint(page) {
        return;
    }
    rebuild_quietly(projects_dir, machine_name);
}

/// Pages in book order, as `(page_name, scan stem)`.
///
/// A page with no name, or sharing its name with another, is left out: the
/// structure database is keyed by page name, so neither can be addressed by a
/// mapping. Same reading as `structure_sync`.
fn ordered_pages(page_db: &PageDb) -> Vec<(String, String)> {
    let mut occurrences: HashMap<&str, usize> = HashMap::new();
    for page in &page_db.pages {
        *occurrences.entry(page.name.as_str()).or_insert(0) += 1;
    }

    let mut pages: Vec<_> = page_db
        .pages
        .iter()
        .filter(|page| !page.name.is_empty() && occurrences.get(page.name.as_str()) == Some(&1))
        .collect();
    pages.sort_by_key(|page| page.index);
    pages
        .into_iter()
        .map(|page| (page.name.clone(), stem_of(&page.scan).to_string()))
        .collect()
}

fn stem_of(scan: &str) -> &str {
    Path::new(scan)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(scan)
}

fn read_page(projects_dir: &PathBuf, machine_name: &str, stem: &str) -> Option<HocrPage> {
    let path = storage::hocr_active_path(projects_dir, machine_name, stem)?;
    let html = std::fs::read_to_string(&path).ok()?;
    crate::hocr_parser::parse(&html, ParserConfig::default())
}

/// Write one mapping, and say whether it differed from what was there.
fn write_mapping(dir: &Path, mapping: &SectionMapping) -> Result<bool, String> {
    let path = dir.join(format!("{}.json", mapping.path_full));
    let json = serde_json::to_string_pretty(mapping)
        .map_err(|e| format!("could not serialise mapping for {}: {e}", mapping.path_full))?;

    if std::fs::read_to_string(&path).is_ok_and(|existing| existing == json) {
        return Ok(false);
    }

    std::fs::create_dir_all(dir)
        .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &json).map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("could not write {}: {e}", path.display())
    })?;
    Ok(true)
}

/// Carry a compilation folder over to the name a moved section now has.
///
/// There is no section identity to match on, and deliberately so: a `path_full`
/// the operator can read in their own file browser was judged worth more than
/// an opaque id that would survive a move for free. What stands in for identity
/// is the mapping itself. A moved section holds exactly the blocks it held
/// before -- a move re-parents a node, it does not re-cut the page -- so a
/// mapping about to be deleted whose content blocks are identical to one just
/// written under another name *is* that section, at its new address.
///
/// Wrong only if two sections hold exactly the same blocks, which cannot happen:
/// a block belongs to one section. An empty mapping is never matched, since
/// that would make every contentless section the same section.
fn rename_moved_compilations(
    mappings: &Path,
    compilations: &Path,
    wanted: &BTreeSet<String>,
    written: &[SectionMapping],
) -> Result<usize, String> {
    let Ok(entries) = std::fs::read_dir(mappings) else {
        return Ok(0);
    };

    let mut renamed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let Some(stale) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if wanted.contains(stale) || !is_path_full_shaped(stale) {
            continue;
        }
        let from = compilations.join(stale);
        if !from.is_dir() {
            continue;
        }

        let Ok(previous) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(previous) = serde_json::from_str::<SectionMapping>(&previous) else {
            continue;
        };
        if previous.content_blocks.is_empty() {
            continue;
        }

        let Some(moved_to) = written
            .iter()
            .find(|mapping| mapping.content_blocks == previous.content_blocks)
        else {
            continue;
        };
        let to = compilations.join(&moved_to.path_full);
        if to.exists() {
            continue;
        }
        std::fs::rename(&from, &to)
            .map_err(|e| format!("could not rename {}: {e}", from.display()))?;
        renamed += 1;
    }
    Ok(renamed)
}

fn prune_mappings(dir: &Path, wanted: &BTreeSet<String>) -> Result<usize, String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(0);
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if wanted.contains(name) {
            continue;
        }
        std::fs::remove_file(&path)
            .map_err(|e| format!("could not remove {}: {e}", path.display()))?;
        removed += 1;
    }
    Ok(removed)
}

/// Remove the compiled output of a section that no longer holds content.
///
/// Only directories, and only ones named the way a `path_full` is named. This
/// deletes a folder tree, so it refuses to touch anything whose name it does
/// not recognise rather than trusting the directory listing.
fn prune_compilations(dir: &Path, wanted: &BTreeSet<String>) -> Result<usize, String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(0);
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if wanted.contains(name) || !is_path_full_shaped(name) {
            continue;
        }
        std::fs::remove_dir_all(&path)
            .map_err(|e| format!("could not remove {}: {e}", path.display()))?;
        removed += 1;
    }
    Ok(removed)
}

/// Whether a directory name could be a `path_full`: dot-joined `path_id`s, and
/// a `path_id` is `a-z`, `0-9`, `-` and `_` only.
fn is_path_full_shaped(name: &str) -> bool {
    !name.is_empty()
        && name.split('.').all(|segment| {
            !segment.is_empty()
                && segment
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        })
}

#[cfg(test)]
mod tests;
