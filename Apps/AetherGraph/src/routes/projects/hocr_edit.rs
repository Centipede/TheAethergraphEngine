//! Block edits that more than one caller performs, and the one way to persist a page.
//!
//! The REST handlers and the MCP tools do the same work on the same files, so the work
//! lives here rather than in either of them. In particular [`persist`] is the single
//! place that knows an hOCR write must also reconcile the structure database: adding a
//! second write path that forgot that would leave headlines pointing at blocks that no
//! longer exist.

use crate::hocr_parser::{HocrBlockKind, HocrPage, HocrPath};
use crate::routes::projects::storage;
use crate::routes::projects::structure_sync;
use std::path::PathBuf;

/// Resolve block ids to paths, rejecting anything that is not a block.
///
/// The error names the offending id rather than just failing, because the caller is
/// often an agent that can correct itself if told what went wrong.
pub fn resolve_blocks(page: &HocrPage, ids: &[String]) -> Result<Vec<(usize, usize)>, String> {
    if ids.is_empty() {
        return Err("No block ids given.".to_string());
    }
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        match crate::hocr_parser::find_node(page, id) {
            Some(HocrPath::Block { carea, block }) => out.push((carea, block)),
            Some(_) => {
                return Err(format!(
                    "'{id}' is not a block. Blocks are the paragraph-level elements \
                     (ids like par_1_7); careas (block_1_1) and lines (line_1_4) cannot \
                     be retyped."
                ));
            }
            None => return Err(format!("No element '{id}' on this page.")),
        }
    }
    Ok(out)
}

/// Resolve a carea id to its index, rejecting anything that is not a carea.
///
/// Like [`resolve_blocks`], the error names the id and says what it actually is, because
/// the caller is often an agent working from ids it read a moment ago.
pub fn resolve_carea(page: &HocrPage, id: &str) -> Result<usize, String> {
    match crate::hocr_parser::find_node(page, id) {
        Some(HocrPath::Carea { carea }) => Ok(carea),
        Some(_) => Err(format!(
            "'{id}' is not a carea. Careas are the content areas of a page, with ids              like block_1_1; blocks (par_1_7), lines (line_1_4) and words cannot carry              a layout."
        )),
        None => Err(format!("No element '{id}' on this page.")),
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
///
/// Like [`resolve_carea`], the error names the id and says what it actually is, because
/// the caller is often an agent working from ids it read a moment ago.
pub fn resolve_word(page: &HocrPage, id: &str) -> Result<(usize, usize, usize, usize), String> {
    match crate::hocr_parser::find_node(page, id) {
        Some(HocrPath::Word {
            carea,
            block,
            line,
            word,
        }) => Ok((carea, block, line, word)),
        Some(_) => Err(format!(
            "'{id}' is not a word. Words are the leaf elements, with ids like word_1_12; \
             careas (block_1_1), blocks (par_1_7) and lines (line_1_4) hold text but do \
             not carry any of their own."
        )),
        None => Err(format!("No element '{id}' on this page.")),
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
/// interface but still in the file, and [`remove_words`] is the way a word goes away. The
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

/// Remove several words, and report the ones that had already gone.
///
/// Removing the last word of a line removes the line too, and that cascades up through
/// block and carea. No other word is lost with it -- the line was empty by then -- but
/// every index path after the deleted line shifts, so each id is resolved again when its
/// turn comes rather than up front. Ids are stable; indices are not.
pub fn remove_words(
    page: &mut HocrPage,
    ids: &[String],
) -> Result<(Vec<String>, Vec<String>), String> {
    if ids.is_empty() {
        return Err("No word ids given.".to_string());
    }

    for id in ids {
        resolve_word(page, id).map_err(|e| format!("{e} Nothing was removed."))?;
    }

    let mut removed = Vec::new();
    let mut warnings = Vec::new();
    let mut seen: Vec<&String> = Vec::new();

    for id in ids {
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);

        // Resolved again here, and not from the pass above, because an earlier removal
        // may have emptied a line and taken it out, shifting every path after it.
        match resolve_word(page, id) {
            Ok((c, b, l, w)) => {
                page.remove_word(c, b, l, w);
                removed.push(id.clone());
            }
            // Not reachable through any input this function accepts: removing a word
            // takes no other word with it, and repeats are skipped above. Reported
            // rather than ignored so that a future operation which does cascade cannot
            // make this loop silently skip work.
            Err(_) => warnings.push(format!(
                "'{id}' was no longer on the page when its turn came, so it was left \
                 alone. Read the page again before removing anything else."
            )),
        }
    }

    Ok((removed, warnings))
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
    let html = page.to_hocr_html();
    storage::save_hocr_edited(projects_dir, machine_name, stem, &html)
        .map_err(|e| format!("could not write hOCR for '{stem}': {e}"))?;
    structure_sync::sync_page(projects_dir, machine_name, stem, page);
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
