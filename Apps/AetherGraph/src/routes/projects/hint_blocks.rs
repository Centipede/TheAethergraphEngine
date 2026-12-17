//! Block hints: the regions a page hands to the recogniser on their own.
//!
//! Tesseract reads a page as one picture, so a line it believes in can run
//! straight through an info box and join text from two different content areas.
//! A Block hint cuts that knot. The region is whited out of the mother page like
//! any other hint -- so the mother page's lines stop at its edge -- and is then
//! put through exactly the treatment a whole page gets: the same image pipeline,
//! the same recogniser, the same parser. The only thing thrown away is the outer
//! page container of the result, which is an artefact of having recognised a
//! crop; its careas are what the mother page keeps.
//!
//! Both recognition paths live here because both need the same two halves of the
//! job, and because the hint-to-structure conversion at the end of the module
//! was written out twice before this module existed.

use crate::hocr_parser::{DropCapInjection, HocrBbox, HocrCarea, HocrPage, ParserConfig};
use crate::image_utils;
use crate::ocr::OcrTarget;
use crate::routes::projects::models::{Hint, HintType, Page, PixelRect, ProcessingSettings};

/// White margin left around a block before it is recognised.
///
/// Tesseract reads a glyph flush against the edge of an image badly, and this is
/// the figure `carea_rescan` has always used for the same reason. Every
/// coordinate that comes back is shifted by it again on the way in.
pub const PADDING: u32 = 50;

/// A block's region paired with the hOCR the recogniser returned for it.
pub type BlockHocr = (PixelRect, String);

/// Every Block hint on the page, recognised one at a time.
///
/// Returns what came back, plus a note for each block that did not: a box with no
/// area, an image pipeline that refused, a backend that failed. A bad box must
/// not cost the page the recognition it has already done, so nothing here is
/// fatal -- the caller reports the notes beside a page that otherwise succeeded.
///
/// Takes the scan by value: the images are cut on a blocking thread, as the
/// page's own masking is, and one pass over the scan there is cheaper than
/// handing a copy of it to each block.
pub async fn recognise(
    target: &OcrTarget,
    scan_bytes: Vec<u8>,
    page: &Page,
    settings: Option<&ProcessingSettings>,
    language: &str,
) -> (Vec<BlockHocr>, Vec<String>) {
    let areas = block_areas(&page.hints);
    if areas.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let hints = page.hints.clone();
    let crop = page.crop_edges;
    let settings = settings.cloned();

    let prepared = tokio::task::spawn_blocking(move || {
        areas
            .into_iter()
            .map(|area| {
                // The block's own hint must not mask the block; everything else
                // on the page, inside it or not, still must.
                let masked = image_utils::hints_for_region(&hints, area.to_bbox());
                let image = image_utils::extract_and_process_carea_image(
                    &scan_bytes,
                    area.to_bbox(),
                    crop,
                    &[],
                    &masked,
                    PADDING,
                    settings.as_ref(),
                );
                (area, image)
            })
            .collect::<Vec<_>>()
    })
    .await;

    let prepared = match prepared {
        Ok(prepared) => prepared,
        Err(_) => {
            return (
                Vec::new(),
                vec!["the block image task panicked".to_string()],
            );
        }
    };

    let mut recognised = Vec::new();
    let mut notes = Vec::new();

    for (n, (area, image)) in prepared.into_iter().enumerate() {
        let label = format!("block hint {}", n + 1);

        let image = match image {
            Ok(bytes) => bytes,
            Err(e) => {
                notes.push(format!("{label}: {e}"));
                continue;
            }
        };

        let name = format!("block-{}.png", n + 1);
        match crate::ocr::run(target, vec![(name, image)], language).await {
            Ok(results) => match results.into_iter().next() {
                Some(result) => match result.hocr {
                    Some(hocr) => recognised.push((area, hocr)),
                    None => notes.push(format!(
                        "{label}: {}",
                        result.error.unwrap_or_else(|| "OCR failed".to_string())
                    )),
                },
                None => notes.push(format!("{label}: the recogniser returned nothing")),
            },
            Err(e) => notes.push(format!("{label}: {e}")),
        }
    }

    (recognised, notes)
}

/// Fold the blocks' recognition back into the page.
///
/// Blocking work only -- parsing and geometry -- so a caller can do it inside one
/// `spawn_blocking` alongside its own parse. Returns a note for any block whose
/// hOCR would not parse; the rest still merge.
pub fn merge(page: &mut HocrPage, blocks: &[BlockHocr], language: &str) -> Vec<String> {
    let mut notes = Vec::new();
    let mut careas: Vec<HocrCarea> = Vec::new();

    for (n, (area, hocr)) in blocks.iter().enumerate() {
        let Some(mut recognised) = crate::hocr_parser::parse(hocr, ParserConfig::default()) else {
            notes.push(format!("block hint {}: its hOCR could not be parsed", n + 1));
            continue;
        };
        recognised.cascade_lang(Some(language));

        // The block was recognised as a picture of its own, so its coordinates
        // start at the padding's top left corner. Putting them back in scan space
        // is the same sum `carea_rescan` does.
        let dx = area.left as i32 - PADDING as i32;
        let dy = area.top as i32 - PADDING as i32;
        for carea in &mut recognised.careas {
            carea.shift(dx, dy);
        }

        // The page container goes no further: only what was inside it belongs to
        // the mother page.
        careas.append(&mut recognised.careas);
    }

    page.insert_careas_by_position(careas);
    notes
}

/// The areas of the page's Block hints, in the order the user drew them.
pub fn block_areas(hints: &[Hint]) -> Vec<PixelRect> {
    hints
        .iter()
        .filter(|hint| matches!(hint.hint_type, HintType::Block))
        .map(|hint| hint.area)
        .collect()
}

/// Whether recognising this page means rebuilding its hOCR afterwards.
///
/// Three of the five hint kinds leave something behind: a Block has careas to
/// merge, a DropCap and an Image come back as structure. A page hinted only with
/// callouts and garbage is finished the moment the recogniser answers.
pub fn needs_further_processing(hints: &[Hint]) -> bool {
    hints.iter().any(|hint| {
        matches!(
            hint.hint_type,
            HintType::Block | HintType::DropCap { .. } | HintType::Image
        )
    })
}

/// The structure the user's hints put back after recognition.
///
/// Both the recogniser and the PDF text layer are given a page with these
/// regions blanked, so neither reports what is in them; this is where the marks
/// become hOCR again. `ignore_dropcaps` is the PDF importer's option to leave
/// oversized initials out altogether.
pub fn injections(
    hints: &[Hint],
    ignore_dropcaps: bool,
) -> (Vec<DropCapInjection>, Vec<HocrBbox>) {
    let mut dropcaps = Vec::new();
    let mut images = Vec::new();

    for hint in hints {
        let bbox = hint.area.to_bbox();
        match &hint.hint_type {
            HintType::DropCap { letter } => {
                if !ignore_dropcaps {
                    dropcaps.push(DropCapInjection {
                        text: letter.clone(),
                        bbox,
                    });
                }
            }
            HintType::Image => images.push(bbox),
            HintType::Callout | HintType::Garbage | HintType::Block => {}
        }
    }

    (dropcaps, images)
}

/// Put the user's dropcaps and images back onto a page.
///
/// Called after any Block careas have been merged, so a dropcap or an image
/// inside a block finds the line it belongs to.
pub fn inject(page: &mut HocrPage, hints: &[Hint], ignore_dropcaps: bool) {
    let (dropcaps, images) = injections(hints, ignore_dropcaps);
    if !dropcaps.is_empty() {
        page.inject_dropcaps(dropcaps);
    }
    if !images.is_empty() {
        page.inject_images(images);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hocr_parser::ParserConfig;

    const PAGE: &str = r#"
        <div class='ocr_page' id='page_1' title='bbox 0 0 2000 3000'>
          <div class='ocr_carea' id='block_1_1' title="bbox 100 200 900 400">
            <p class='ocr_par' id='par_1_1' title="bbox 100 200 900 400">
              <span class='ocr_line' id='line_1_1' title="bbox 100 200 900 400">
                <span class='ocrx_word' id='word_1_1' title='bbox 100 200 300 400; x_wconf 95'>Page</span>
              </span>
            </p>
          </div>
        </div>
    "#;

    /// The block was recognised as a picture of its own, 50px of white around it,
    /// so a word flush with the padding's inner corner sits at the block's own top
    /// left on the page.
    const BLOCK: &str = r#"
        <div class='ocr_page' id='page_1' title='bbox 0 0 500 300'>
          <div class='ocr_carea' id='block_1_1' title="bbox 50 50 450 250">
            <p class='ocr_par' id='par_1_1' title="bbox 50 50 450 250">
              <span class='ocr_line' id='line_1_1' title="bbox 50 50 450 250">
                <span class='ocrx_word' id='word_1_1' title='bbox 50 50 250 250; x_wconf 88'>Boxed</span>
              </span>
            </p>
          </div>
        </div>
    "#;

    fn page() -> HocrPage {
        crate::hocr_parser::parse(PAGE, ParserConfig::default()).unwrap()
    }

    #[test]
    fn merge_puts_a_blocks_coordinates_back_into_scan_space() {
        let mut page = page();
        let area = PixelRect { left: 500, top: 800, right: 900, bottom: 1000 };

        let notes = merge(&mut page, &[(area, BLOCK.to_string())], "dan");

        assert!(notes.is_empty());
        assert_eq!(page.careas.len(), 2);

        // Below the page's own carea (top 200), so it goes after it.
        let merged = &page.careas[1];
        assert_eq!(merged.bbox.0, [500, 800, 900, 1000]);
        assert_eq!(merged.blocks[0].lines[0].words[0].bbox.0, [500, 800, 700, 1000]);
        assert_eq!(merged.blocks[0].lines[0].words[0].text, "Boxed");

        // Its id collided with the page's own and was reassigned.
        assert_ne!(merged.id, page.careas[0].id);

        // The language the job ran in is recorded, as it is for a rescan.
        assert_eq!(merged.blocks[0].lang.as_deref(), Some("dan"));
    }

    /// A block whose hOCR is unusable is reported and skipped; the page keeps
    /// what it already had.
    #[test]
    fn merge_reports_a_block_it_cannot_parse() {
        let mut page = page();
        let area = PixelRect { left: 500, top: 800, right: 900, bottom: 1000 };

        let notes = merge(&mut page, &[(area, "not hocr at all".to_string())], "dan");

        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("block hint 1"));
        assert_eq!(page.careas.len(), 1);
    }

    #[test]
    fn only_three_of_the_five_hint_kinds_mean_further_processing() {
        let hint = |hint_type| Hint {
            hint_type,
            area: PixelRect { left: 0, top: 0, right: 10, bottom: 10 },
        };

        assert!(needs_further_processing(&[hint(HintType::Block)]));
        assert!(needs_further_processing(&[hint(HintType::Image)]));
        assert!(needs_further_processing(&[hint(HintType::DropCap { letter: "A".to_string() })]));
        assert!(!needs_further_processing(&[hint(HintType::Callout), hint(HintType::Garbage)]));
        assert!(!needs_further_processing(&[]));
    }

    /// What the marks become once recognition is done. A Block is not among them:
    /// it has already put its careas on the page.
    #[test]
    fn injections_cover_dropcaps_and_images_only() {
        let hints = vec![
            Hint {
                hint_type: HintType::DropCap { letter: "V".to_string() },
                area: PixelRect { left: 100, top: 200, right: 160, bottom: 260 },
            },
            Hint {
                hint_type: HintType::Image,
                area: PixelRect { left: 300, top: 400, right: 700, bottom: 800 },
            },
            Hint {
                hint_type: HintType::Block,
                area: PixelRect { left: 0, top: 0, right: 10, bottom: 10 },
            },
            Hint {
                hint_type: HintType::Garbage,
                area: PixelRect { left: 20, top: 20, right: 30, bottom: 30 },
            },
        ];

        let (dropcaps, images) = injections(&hints, false);
        assert_eq!(dropcaps.len(), 1);
        assert_eq!(dropcaps[0].text, "V");
        assert_eq!(images, vec![HocrBbox([300, 400, 700, 800])]);

        // The PDF importer's option to leave oversized initials alone.
        let (none, images) = injections(&hints, true);
        assert!(none.is_empty());
        assert_eq!(images.len(), 1);
    }
}
