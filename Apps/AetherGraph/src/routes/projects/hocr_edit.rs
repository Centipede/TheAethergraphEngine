//! Page edits named by id, and the one way to persist a page.
//!
//! The REST handlers and the MCP tools do the same work on the same files, so the work
//! lives here rather than in either of them. In particular [`persist`] is the single
//! place that knows an hOCR write must also reconcile the structure database and the
//! section mappings: adding a second write path that forgot that would leave headlines
//! pointing at blocks that no longer exist, and sections compiled from blocks that have
//! moved out of them.
//!
//! This is the layer where an edit is a decision rather than a mutation, which is what
//! divides it from `impl HocrPage`. The methods there take indices and assume someone has
//! already checked: they cascade through `cleanup_*` because an empty line is not a legal
//! tree, which is an invariant and not a policy, and they are also reached by the
//! ingestor and the recogniser, which have no caller to advise. What belongs here instead
//! is everything that turns an id into one of those calls: resolving the id, refusing in
//! words the caller can act on, deciding that a batch is all-or-nothing, deciding what
//! counts as changed, and writing. What belongs at the edges above -- the handlers and
//! `mcp` -- is shape and vocabulary: status codes against `McpError`, forms against
//! schemars arguments, the DTOs, the prose an agent reads, and side effects like moving
//! the user's view. If it names an id string it belongs in this file; if it indexes
//! `self.careas[c]` it belongs in the parser; if it picks a status code or writes for an
//! agent it belongs at an edge.

pub mod shuffle;

use crate::hocr_parser::{HocrBlockKind, HocrPage, HocrPath};
use crate::routes::projects::section_map;
use crate::routes::projects::storage;
use crate::routes::projects::structure_sync;
use std::path::PathBuf;

/// Which tier of a page's tree an operation names.
///
/// A caller that passes ids also says which tier it means them to be, rather than
/// leaving that to be inferred from whatever the ids turn out to point at. The ids do
/// carry their own tier -- `par_1_7` is a block, `block_1_1` a carea -- but inferring
/// from them means a stale or mistyped id quietly operates on the wrong one, and across
/// these four tiers that is the difference between dropping a speck and dropping a
/// column of text. Stated, the tier is an assertion the resolver can check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Carea,
    Block,
    Line,
    Word,
}

impl ItemKind {
    /// Every tier, outermost first, which is the order a caller-facing list wants.
    pub const ALL: [ItemKind; 4] = [
        ItemKind::Carea,
        ItemKind::Block,
        ItemKind::Line,
        ItemKind::Word,
    ];

    /// The tier a caller names it by, which is also the word an edge accepts.
    pub fn as_str(self) -> &'static str {
        match self {
            ItemKind::Carea => "carea",
            ItemKind::Block => "block",
            ItemKind::Line => "line",
            ItemKind::Word => "word",
        }
    }

    /// The plural, for messages about a whole batch.
    pub fn plural(self) -> &'static str {
        match self {
            ItemKind::Carea => "careas",
            ItemKind::Block => "blocks",
            ItemKind::Line => "lines",
            ItemKind::Word => "words",
        }
    }

    /// Read a tier from the word a caller sent, or `None` if it is not one of them.
    pub fn parse(name: &str) -> Option<ItemKind> {
        ItemKind::ALL.into_iter().find(|k| k.as_str() == name)
    }

    /// How far from the page this tier sits: careas 0, words 3.
    ///
    /// Only the ordering matters. It is what lets a removal tell the parents that went
    /// with an element from the children that went inside it.
    fn depth(self) -> usize {
        match self {
            ItemKind::Carea => 0,
            ItemKind::Block => 1,
            ItemKind::Line => 2,
            ItemKind::Word => 3,
        }
    }

    /// What this tier is, for a refusal that has to explain the mistake.
    ///
    /// Deliberately says nothing about what the caller was trying to do with it. The
    /// operation knows that and appends its own advice; the resolver is shared by
    /// retyping, relayouting and removal, and a sentence about any one of them read
    /// wrong in the other two.
    fn describes(self) -> &'static str {
        match self {
            ItemKind::Carea => {
                "Careas are a page's content areas, the columns and bands it divides \
                 into, with ids like block_1_1."
            }
            ItemKind::Block => {
                "Blocks are the paragraph-level elements inside a carea, with ids like \
                 par_1_7."
            }
            ItemKind::Line => {
                "Lines are the rows of words inside a block, with ids like line_1_4."
            }
            ItemKind::Word => "Words are the leaf elements, with ids like word_1_12.",
        }
    }
}

/// The tier a path points at, or `None` for the page itself.
fn kind_of(path: &HocrPath) -> Option<ItemKind> {
    match path {
        HocrPath::Page => None,
        HocrPath::Carea { .. } => Some(ItemKind::Carea),
        HocrPath::Block { .. } => Some(ItemKind::Block),
        HocrPath::Line { .. } => Some(ItemKind::Line),
        HocrPath::Word { .. } => Some(ItemKind::Word),
    }
}

/// Resolve an id to its path, rejecting anything that is not of the given tier.
///
/// The refusal names the offending id and says what it actually is, rather than just
/// failing, because the caller is often an agent working from ids it read a moment ago
/// and can correct itself if told what went wrong.
pub fn resolve_item(page: &HocrPage, kind: ItemKind, id: &str) -> Result<HocrPath, String> {
    let Some(path) = crate::hocr_parser::find_node(page, id) else {
        return Err(format!("No element '{id}' on this page."));
    };

    if kind_of(&path) == Some(kind) {
        return Ok(path);
    }

    let actual = match kind_of(&path) {
        Some(k) => format!("a {}", k.as_str()),
        None => "the page itself".to_string(),
    };
    Err(format!(
        "'{id}' is not a {}: it is {actual}. {}",
        kind.as_str(),
        kind.describes()
    ))
}

/// Resolve block ids to their index pairs, rejecting anything that is not a block.
pub fn resolve_blocks(page: &HocrPage, ids: &[String]) -> Result<Vec<(usize, usize)>, String> {
    if ids.is_empty() {
        return Err("No block ids given.".to_string());
    }
    ids.iter()
        .map(|id| match resolve_item(page, ItemKind::Block, id)? {
            HocrPath::Block { carea, block } => Ok((carea, block)),
            // resolve_item returned Ok for ItemKind::Block, so the path is a Block.
            other => unreachable!("resolve_item gave {other:?} for a block"),
        })
        .collect()
}

/// Resolve a carea id to its index, rejecting anything that is not a carea.
pub fn resolve_carea(page: &HocrPage, id: &str) -> Result<usize, String> {
    match resolve_item(page, ItemKind::Carea, id)? {
        HocrPath::Carea { carea } => Ok(carea),
        other => unreachable!("resolve_item gave {other:?} for a carea"),
    }
}

/// Resolve several carea ids to their indices, rejecting anything that is not a carea.
pub fn resolve_careas(page: &HocrPage, ids: &[String]) -> Result<Vec<usize>, String> {
    if ids.is_empty() {
        return Err("No carea ids given.".to_string());
    }
    ids.iter().map(|id| resolve_carea(page, id)).collect()
}

/// Resolve a word id to its index path, rejecting anything that is not a word.
pub fn resolve_word(page: &HocrPage, id: &str) -> Result<(usize, usize, usize, usize), String> {
    match resolve_item(page, ItemKind::Word, id)? {
        HocrPath::Word {
            carea,
            block,
            line,
            word,
        } => Ok((carea, block, line, word)),
        other => unreachable!("resolve_item gave {other:?} for a word"),
    }
}

/// One word's new text, as a caller asks for it.
///
/// Deliberately without serde or schemars derives: the REST form struct and the MCP
/// argument struct live at their own edges and map into this, so neither layer's
/// conventions leak into the shared edit.
pub struct WordTextChange {
    pub word_id: String,
    pub text: String,
    /// How sure of this reading the caller is, 0 to 100, or `None` to leave the figure
    /// the recogniser gave the word alone.
    pub wconf: Option<i32>,
}

/// What a word-text change actually did, including what was there before.
///
/// `previous_text` is what lets a caller check it corrected the word it meant to, rather
/// than one whose id had gone stale.
#[derive(Debug)]
pub struct AppliedWordText {
    pub word_id: String,
    pub text: String,
    pub previous_text: String,
    pub wconf: i32,
    pub previous_wconf: i32,
    pub changed: bool,
}

/// Refuse a confidence that is not a percentage.
///
/// hOCR writes confidence as `x_wconf`, 0 to 100, and the interface colours a word by it.
/// A figure from outside that range would paint as a shade nobody chose and would mean
/// nothing to anything reading the file later.
fn check_wconf(word_id: &str, wconf: i32) -> Result<(), String> {
    if !(0..=100).contains(&wconf) {
        return Err(format!(
            "A confidence of {wconf} was given for '{word_id}'. Confidence is a \
             percentage from 0 to 100: send 100 for a reading you are sure of, and a \
             lower figure for one you are not."
        ));
    }
    Ok(())
}

/// Set one word's text, and how sure of it whoever retyped it is.
///
/// Empty text is refused rather than written: a word with no text is invisible in the
/// interface but still in the file, and [`remove_items`] is the way a word goes away. The
/// text is trimmed, because trailing space in an hOCR word element is noise that the
/// serialiser would preserve.
///
/// `wconf` is the caller's confidence, not the recogniser's. A person retyping a word
/// they are looking at sends 100, and the interface does. Left out, the recogniser's
/// figure stands, which after a correction is almost always wrong: it says how sure
/// Tesseract was of text that is no longer in the word. So the option is there for a
/// caller with no view on the matter, not as the sensible default.
pub fn change_word_text(
    page: &mut HocrPage,
    word_id: &str,
    text: &str,
    wconf: Option<i32>,
) -> Result<AppliedWordText, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(format!(
            "No text given for '{word_id}'. A word cannot be blanked, because an empty \
             word element stays in the page where nobody can see it. Remove the word \
             instead."
        ));
    }
    if let Some(wconf) = wconf {
        check_wconf(word_id, wconf)?;
    }

    let (c, b, l, w) = resolve_word(page, word_id)?;
    let before = &page.careas[c].blocks[b].lines[l].words[w];
    let previous_text = before.text.clone();
    let previous_wconf = before.wconf;

    page.change_word_text(c, b, l, w, text);
    if let Some(wconf) = wconf {
        page.change_word_confidence(c, b, l, w, wconf);
    }

    let wconf = wconf.unwrap_or(previous_wconf);
    Ok(AppliedWordText {
        word_id: word_id.to_string(),
        text: text.to_string(),
        changed: text != previous_text || wconf != previous_wconf,
        previous_text,
        wconf,
        previous_wconf,
    })
}

/// Set the text of several words in one go.
///
/// Every change is checked before any of them is applied, so a batch with one bad id, one
/// empty string or one confidence outside 0 to 100 leaves the page exactly as it was. A
/// caller that discovered half its corrections had landed would have no way to tell which
/// half.
pub fn change_word_texts(
    page: &mut HocrPage,
    changes: &[WordTextChange],
) -> Result<Vec<AppliedWordText>, String> {
    if changes.is_empty() {
        return Err("No words given.".to_string());
    }

    for (i, change) in changes.iter().enumerate() {
        if changes[..i].iter().any(|c| c.word_id == change.word_id) {
            return Err(format!(
                "'{}' appears twice in the same call, with different text each time. \
                 Nothing was changed, because there is no telling which one you meant.",
                change.word_id
            ));
        }
        if change.text.trim().is_empty() {
            return Err(format!(
                "No text given for '{}'. A word cannot be blanked, because an empty word \
                 element stays in the page where nobody can see it. Remove the word \
                 instead. Nothing was changed.",
                change.word_id
            ));
        }
        if let Some(wconf) = change.wconf {
            check_wconf(&change.word_id, wconf)
                .map_err(|e| format!("{e} Nothing was changed."))?;
        }
        resolve_word(page, &change.word_id).map_err(|e| format!("{e} Nothing was changed."))?;
    }

    // Re-resolving inside the loop is free of the hazard it guards against elsewhere in
    // this file: changing text alters no structure, so no index moves under us. The
    // validation above is what makes the whole batch all-or-nothing.
    changes
        .iter()
        .map(|change| change_word_text(page, &change.word_id, &change.text, change.wconf))
        .collect()
}

/// What a removal did, in terms of ids rather than indices.
///
/// `removed` and `cascaded` are worked out by comparing the page's ids before and after,
/// not by tallying as the loop goes: a removal that empties a parent takes that parent
/// out from under the loop, and a tally kept by hand would have to anticipate every way
/// that can happen. The two sets are exact, whatever cascaded where.
#[derive(Debug)]
pub struct Removal {
    /// The ids the caller asked for that are now gone, in the order it gave them.
    pub removed: Vec<String>,
    /// Elements that went with them, which the caller never named: a line emptied of its
    /// last word, the block that line was the last of, the carea that block was the last
    /// of. Only parents, never the contents of something the caller removed outright --
    /// a carea's blocks going with the carea is what removing a carea means.
    pub cascaded: Vec<String>,
    /// Anything that happened which the caller did not ask for and should be told.
    pub warnings: Vec<String>,
}

/// Every element id on the page with the tier it sits at, in document order.
fn element_kinds(page: &HocrPage) -> Vec<(String, ItemKind)> {
    let mut out = Vec::new();
    for carea in &page.careas {
        out.push((carea.id.clone(), ItemKind::Carea));
        for block in &carea.blocks {
            out.push((block.id.clone(), ItemKind::Block));
            for line in &block.lines {
                out.push((line.id.clone(), ItemKind::Line));
                for word in &line.words {
                    out.push((word.id.clone(), ItemKind::Word));
                }
            }
        }
    }
    out
}

/// Remove several elements of one tier, and report what went with them.
///
/// Every id is checked against the tier before anything is touched, so a batch with one
/// id of the wrong tier, or one that is not on the page at all, leaves the page exactly
/// as it was. A caller that discovered half its removals had landed would have no way to
/// tell which half, and unlike a bad text change a bad removal cannot be undone: the only
/// way back is restoring the page from its OCR output, which loses every other edit on it.
///
/// Removing the last child of an element removes that element too, and that cascades up:
/// a line's last word takes the line, the block's last line takes the block, the carea's
/// last block takes the carea. So every index path after the removal shifts, and each id
/// is resolved again when its turn comes rather than up front. Ids are stable; indices
/// are not. The cascade only ever goes upwards, so no removal here can carry off another
/// id in the same call: a tier's elements are siblings, and removing one takes its parent
/// at most, never another of its own kind. An id that has gone by the time its turn comes
/// is therefore unreachable today, and is passed over rather than refused -- the caller
/// asked for it gone and it is gone. The accounting does not depend on that staying true,
/// because it is read off the page rather than tallied as the loop runs.
pub fn remove_items(
    page: &mut HocrPage,
    kind: ItemKind,
    ids: &[String],
) -> Result<Removal, String> {
    if ids.is_empty() {
        return Err(format!("No {} ids given.", kind.as_str()));
    }

    for id in ids {
        resolve_item(page, kind, id).map_err(|e| format!("{e} Nothing was removed."))?;
    }

    let before = element_kinds(page);

    let mut seen: Vec<&String> = Vec::new();
    for id in ids {
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);

        // Resolved again here, and not from the pass above, because an earlier removal
        // may have emptied this element's parent and taken the pair of them out,
        // shifting every path after it -- or taken this very element.
        let Ok(path) = resolve_item(page, kind, id) else {
            continue;
        };
        match path {
            HocrPath::Carea { carea } => page.remove_carea(carea),
            HocrPath::Block { carea, block } => page.remove_block(carea, block),
            HocrPath::Line { carea, block, line } => page.remove_line(carea, block, line),
            HocrPath::Word {
                carea,
                block,
                line,
                word,
            } => page.remove_word(carea, block, line, word),
            // resolve_item only returns a path of the tier it was asked for, and the page
            // itself is not one of the four tiers.
            HocrPath::Page => unreachable!("resolve_item gave the page for a {}", kind.as_str()),
        }
    }

    let after: std::collections::HashSet<String> =
        element_kinds(page).into_iter().map(|(id, _)| id).collect();
    let gone: Vec<(String, ItemKind)> = before
        .into_iter()
        .filter(|(id, _)| !after.contains(id))
        .collect();

    // The caller's own ids first, in the order it listed them, so a long batch reads back
    // against what was sent.
    let removed: Vec<String> = ids
        .iter()
        .filter(|id| gone.iter().any(|(gone_id, _)| &gone_id == id))
        .fold(Vec::new(), |mut acc, id| {
            if !acc.contains(id) {
                acc.push(id.clone());
            }
            acc
        });

    // Only what sat above the tier that was removed. Everything below it went because it
    // was inside something the caller asked to have removed, which is not news.
    let cascaded: Vec<String> = gone
        .iter()
        .filter(|(id, k)| k.depth() < kind.depth() && !ids.contains(id))
        .map(|(id, _)| id.clone())
        .collect();

    let mut warnings = Vec::new();
    if !cascaded.is_empty() {
        warnings.push(format!(
            "Emptied by those removals, and gone with them: {}. Nothing else was lost -- \
             each was already empty when it went -- but the page's structure has changed, \
             so read it again before removing anything else.",
            cascaded.join(", ")
        ));
    }

    Ok(Removal {
        removed,
        cascaded,
        warnings,
    })
}

/// Merge the given blocks into the first of them, if there is more than one, and set the
/// surviving block's kind. Returns the surviving block's id.
///
/// Merging is by block, never by line: `merge_blocks` keeps each line intact, whereas
/// `merge_lines` would collapse the words into a single line and destroy the per-line
/// `x_size` that heading typography is read from.
pub fn merge_and_retype(
    page: &mut HocrPage,
    ids: &[String],
    kind: HocrBlockKind,
) -> Result<String, String> {
    let mut blocks = resolve_blocks(page, ids)?;

    if blocks.len() > 1 {
        // merge_blocks reports non-consecutive blocks in terms of its own (carea, block)
        // indices, which mean nothing to a caller that only knows ids. Check it here so
        // the message can name the blocks that are in the way.
        check_consecutive(page, ids)?;
        page.merge_blocks(&mut blocks)?;
    }

    let (carea, block) = blocks[0];
    page.change_block_kind(carea, block, kind);
    Ok(page.careas[carea].blocks[block].id.clone())
}

/// Merge the given careas into the first of them, if there is more than one, and return
/// the surviving carea's index.
///
/// Shared by [`merge_and_relayout`] and [`merge_and_reflow`], which differ only in which
/// of the surviving carea's two names they then set.
fn merge_careas_by_id(page: &mut HocrPage, ids: &[String]) -> Result<usize, String> {
    let mut careas = resolve_careas(page, ids)?;

    if careas.len() > 1 {
        // For careas, document order IS index order, so this check catches nothing
        // merge_careas would let through. Its whole job is the message: merge_careas
        // reports non-consecutive careas as raw indices, which mean nothing to a caller
        // that only knows ids. Do not "simplify" it away.
        check_careas_consecutive(page, ids)?;
        page.merge_careas(&mut careas)?;
    }

    // merge_careas sorted and deduped the vec in place, so the lowest index is the
    // survivor -- and the cleanup_carea at the end of it REMOVES that carea when the
    // whole group held no blocks between them, which is why this is a get().
    let index = careas[0];
    if page.careas.get(index).is_none() {
        return Err(format!(
            "Careas {ids:?} hold no blocks between them, so nothing survived the merge."
        ));
    }

    Ok(index)
}

/// Merge the given careas into the first of them, if there is more than one, and set the
/// surviving carea's layout. Returns the surviving carea's id.
///
/// The carea-level twin of [`merge_and_retype`], and the one place a caller should reach
/// for when a layout decision and a merge are the same decision.
pub fn merge_and_relayout(
    page: &mut HocrPage,
    ids: &[String],
    layout: Option<String>,
) -> Result<String, String> {
    let index = merge_careas_by_id(page, ids)?;
    page.change_carea_layout(index, layout);
    Ok(page.careas[index].id.clone())
}

/// Merge the given careas into the first of them, if there is more than one, and set the
/// surviving carea's flow. Returns the surviving carea's id.
///
/// The flow twin of [`merge_and_relayout`], for when a flow decision and a merge are the
/// same decision.
pub fn merge_and_reflow(
    page: &mut HocrPage,
    ids: &[String],
    flow: Option<String>,
) -> Result<String, String> {
    let index = merge_careas_by_id(page, ids)?;
    page.change_carea_flow(index, flow);
    Ok(page.careas[index].id.clone())
}

/// Write a page back and keep the structure database truthful.
///
/// Callers are expected to have set `page.page_id` to the stem, the way
/// `handlers_api_hocr::parse_page` does on the way in. It is only the id Tesseract puts
/// on its top-level element, and every read re-stamps it, but writing it consistently
/// keeps files comparable whoever edited them.
pub fn persist(
    page: &HocrPage,
    projects_dir: &PathBuf,
    machine_name: &str,
    stem: &str,
) -> Result<(), String> {
    persist_knowing(page, projects_dir, machine_name, stem, None)
}

/// The same, for a caller that parsed the page itself and took its
/// [`section_map::Before`] from that parse.
///
/// Every MCP write tool is such a caller: it parses the page, edits it in
/// memory and writes it once, so reading the file again here to ask what it
/// used to say is a second parse of bytes already in hand -- 3.4-4.0 ms a call
/// on a page of ordinary size, which is the whole cost of a word-text fix.
/// Batched work is where that shows: an agent's run is ten or twenty edits, not
/// one.
///
/// The handed-over `before` is trusted only while the file it was taken from is
/// still the file on disk. If anything else wrote the page in between -- the UI
/// while the agent was thinking -- it describes a state this write is not
/// replacing, so the page is read instead. `None` means the caller has nothing
/// to offer and the page is read, which is what [`persist`] passes.
pub fn persist_knowing(
    page: &HocrPage,
    projects_dir: &PathBuf,
    machine_name: &str,
    stem: &str,
    before: Option<section_map::Before>,
) -> Result<(), String> {
    // Settled before writing: the mapping pass has to know whether this edit
    // changed anything a mapping is derived from, and once the file is
    // overwritten there is no record of how the page looked a moment ago.
    // Skipped entirely in a project with no mappings, which is every project
    // until a section has been compiled.
    let before = before
        .filter(|before| before.is_current(projects_dir, machine_name, stem))
        .or_else(|| section_map::before_on_disk(projects_dir, machine_name, stem));

    let html = page.to_hocr_html();
    storage::save_hocr_edited(projects_dir, machine_name, stem, &html)
        .map_err(|e| format!("could not write hOCR for '{stem}': {e}"))?;
    structure_sync::sync_page(projects_dir, machine_name, stem, page);
    section_map::sync_page(projects_dir, machine_name, stem, before, page);
    Ok(())
}

/// Every block id on the page, in reading order: down each carea in turn.
fn document_order(page: &HocrPage) -> Vec<String> {
    page.careas
        .iter()
        .flat_map(|c| c.blocks.iter().map(|b| b.id.clone()))
        .collect()
}

/// Every carea id on the page, in document order.
fn carea_order(page: &HocrPage) -> Vec<String> {
    page.careas.iter().map(|c| c.id.clone()).collect()
}

/// The ids that sit between `ids` in `order`, or `None` when they form an unbroken run.
///
/// Shared by the block and the carea check. The wording of each refusal stays with its
/// own caller, because what the caller should do about it differs.
fn between(order: &[String], ids: &[String]) -> Option<Vec<String>> {
    let mut positions: Vec<usize> = ids
        .iter()
        .filter_map(|id| order.iter().position(|o| o == id))
        .collect();
    positions.sort_unstable();
    positions.dedup();

    let (&first, &last) = (positions.first()?, positions.last()?);
    if last - first + 1 == positions.len() {
        return None;
    }

    Some(
        (first..=last)
            .filter(|i| !positions.contains(i))
            .map(|i| order[i].clone())
            .collect(),
    )
}

/// Verify the blocks form an unbroken run, and say what is in the way when they do not.
fn check_consecutive(page: &HocrPage, ids: &[String]) -> Result<(), String> {
    let Some(between) = between(&document_order(page), ids) else {
        return Ok(());
    };

    let verb = if between.len() == 1 { "sits" } else { "sit" };
    Err(format!(
        "Blocks {ids:?} are not consecutive: {} {verb} between them in reading order. \
         Merging them would pull that text into the heading. Reading order runs down \
         each carea in turn, not across the page. Pass a run that \
         find_heading_candidates reported, or mark the blocks separately.",
        between.join(", ")
    ))
}

/// Verify the careas form an unbroken run, and say what is in the way when they do not.
///
/// Public, unlike its block-level twin, because a caller doing several merges in one go
/// has to check every one of them before it mutates anything: a call that merged two
/// groups and then refused a third would leave the page half-way through a decision.
pub fn check_careas_consecutive(page: &HocrPage, ids: &[String]) -> Result<(), String> {
    let Some(between) = between(&carea_order(page), ids) else {
        return Ok(());
    };

    let verb = if between.len() == 1 { "sits" } else { "sit" };
    Err(format!(
        "Careas {ids:?} are not consecutive: {} {verb} between them in document order, \
         and merging across them would reorder the page. A carea that interrupts a \
         column this way is usually a heading or a band spanning it; get_page reports \
         the same thing as a cluster that is not contiguous. Either take the careas in \
         between into the group, or leave the column as the two parts it is.",
        between.join(", ")
    ))
}
