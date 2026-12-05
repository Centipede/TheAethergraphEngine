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

/// Verify the blocks form an unbroken run, and say what is in the way when they do not.
fn check_consecutive(page: &HocrPage, ids: &[String]) -> Result<(), String> {
    let order = document_order(page);
    let mut positions: Vec<usize> = ids
        .iter()
        .filter_map(|id| order.iter().position(|o| o == id))
        .collect();
    positions.sort_unstable();
    positions.dedup();

    let (Some(&first), Some(&last)) = (positions.first(), positions.last()) else {
        return Ok(());
    };
    if last - first + 1 == positions.len() {
        return Ok(());
    }

    let between: Vec<&str> = (first..=last)
        .filter(|i| !positions.contains(i))
        .map(|i| order[i].as_str())
        .collect();

    let verb = if between.len() == 1 { "sits" } else { "sit" };
    Err(format!(
        "Blocks {ids:?} are not consecutive: {} {verb} between them in reading order. \
         Merging them would pull that text into the heading. Reading order runs down \
         each carea in turn, not across the page. Pass a run that \
         find_heading_candidates reported, or mark the blocks separately.",
        between.join(", ")
    ))
}
