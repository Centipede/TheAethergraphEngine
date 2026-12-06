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

    page.change_carea_layout(index, layout);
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
