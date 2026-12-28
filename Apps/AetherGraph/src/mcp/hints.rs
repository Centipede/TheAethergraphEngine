//! Hints as the MCP tools take them: a kind name and a rectangle.
//!
//! The UI makes a hint by dragging on the scan, so it never has to say what a
//! rectangle means. An agent has only numbers, and the numbers it holds come
//! from `get_page` -- which reports every box in **original scan pixels**. A
//! hint's [`PixelRect`] is in that same space, because `crop_edges` whitens the
//! scanning margins rather than cutting them off, so the scan keeps its full
//! size and nothing is ever rebased. A rectangle an agent read off a carea can
//! therefore be handed straight back as a hint with no conversion at all. That
//! is the single fact this module rests on, and the reason the tools take raw
//! coordinates rather than anything page-relative.
//!
//! Everything here is pure and refuses rather than repairs: a bad entry in a
//! batch has to be able to stop the whole batch before anything is written, and
//! that is only possible if validation is separable from the write.

use crate::routes::projects::models::{HintType, Page, PixelRect};

/// The hint kinds, spelled as the tools and `get_page` spell them.
///
/// The order is the UI's tool row, so an error message lists them the way the
/// user sees them on the Hint screen.
pub const KINDS: [&str; 5] = ["dropcap", "image", "callout", "garbage", "box"];

/// Turn a kind name and an optional letter into a [`HintType`].
///
/// `letter` belongs to `dropcap` alone and is required there: the agent is
/// looking at the initial when it marks one, and a dropcap saved without its
/// letter loses the character from the page for good -- the recogniser is never
/// shown the region, so nothing else can put it back. On every other kind a
/// letter is refused rather than dropped, because a letter on an `image` hint
/// means the caller has confused the kinds and silence would hide that.
pub fn parse_kind(kind: &str, letter: Option<&str>) -> Result<HintType, String> {
    let name = kind.trim().to_ascii_lowercase();
    let letter = letter.map(str::trim).filter(|l| !l.is_empty());

    if name != "dropcap" {
        if let Some(letter) = letter {
            return Err(format!(
                "A '{name}' hint takes no letter, and '{letter}' was given. Only a \
                 dropcap carries one. If you meant the decorated initial itself, the \
                 kind is 'dropcap'."
            ));
        }
    }

    match name.as_str() {
        "dropcap" => match letter {
            Some(letter) => Ok(HintType::DropCap {
                letter: letter.to_string(),
            }),
            None => Err("A dropcap hint needs the letter it stands for. The region is \
                         whited out before the recogniser sees it, so this letter is the \
                         only record of the character: read it off the scan and pass it \
                         as `letter`."
                .to_string()),
        },
        "image" => Ok(HintType::Image),
        "callout" => Ok(HintType::Callout),
        "garbage" => Ok(HintType::Garbage),
        "box" => Ok(HintType::Box),
        _ => Err(format!(
            "'{kind}' is not a hint kind. The kinds are: {}.",
            KINDS.join(", ")
        )),
    }
}

/// Turn `[left, top, right, bottom]` into a rectangle on this page.
///
/// Checked against the scan's own dimensions rather than against the crop: dirt,
/// a library stamp or a bleed-through from the facing page sits in the scanning
/// margin precisely because it is not part of the printed page, and `garbage` is
/// the kind for it. So outside the crop is allowed and outside the scan is not.
///
/// A page whose dimensions were never recorded -- `scan_width` and `scan_height`
/// default to zero -- is checked for shape only. Refusing those would refuse
/// every page of a project imported before the sizes were stored, which is a
/// worse answer than trusting the caller's arithmetic.
pub fn parse_area(area: &[i32], page: &Page) -> Result<PixelRect, String> {
    let [left, top, right, bottom] = *area else {
        return Err(format!(
            "An area is four numbers, [left, top, right, bottom] in original scan \
             pixels, and {} were given.",
            area.len()
        ));
    };

    if left < 0 || top < 0 || right < 0 || bottom < 0 {
        return Err(format!(
            "The area [{left}, {top}, {right}, {bottom}] has a negative coordinate. \
             Scan pixels start at 0 in the top left corner of the whole scan."
        ));
    }
    if right <= left || bottom <= top {
        return Err(format!(
            "The area [{left}, {top}, {right}, {bottom}] encloses nothing. It is \
             [left, top, right, bottom], so right must be greater than left and bottom \
             greater than top."
        ));
    }

    if page.scan_width > 0 && right > page.scan_width as i32 {
        return Err(format!(
            "The area [{left}, {top}, {right}, {bottom}] runs past the right edge of \
             the scan, which is {} pixels wide.",
            page.scan_width
        ));
    }
    if page.scan_height > 0 && bottom > page.scan_height as i32 {
        return Err(format!(
            "The area [{left}, {top}, {right}, {bottom}] runs past the bottom edge of \
             the scan, which is {} pixels high.",
            page.scan_height
        ));
    }

    Ok(PixelRect {
        left: left as u32,
        top: top as u32,
        right: right as u32,
        bottom: bottom as u32,
    })
}

/// The hints to remove from one page, as positions to delete in descending order.
///
/// `wanted` is 1-based, matching the `index` `get_page` reports, because that is
/// the number the agent was handed and counting from it is where mistakes come
/// from. Descending because removing shifts everything after it: the only safe
/// order within one page is back to front, and doing that here rather than at
/// the call site is what keeps a batch spanning several pages honest.
///
/// A repeated index is refused rather than deduplicated. Asking twice for the
/// same hint means the caller's picture of the page is wrong, and a quiet
/// success would leave it wrong.
pub fn removal_positions(count: usize, wanted: &[usize]) -> Result<Vec<usize>, String> {
    if wanted.is_empty() {
        return Err("No hint indices given. Each entry names the hints to remove from \
                    one page, by the `index` get_page reported."
            .to_string());
    }
    if count == 0 {
        return Err("That page has no hints, so there is nothing to remove.".to_string());
    }

    let mut positions = Vec::with_capacity(wanted.len());
    for &index in wanted {
        if index < 1 || index > count {
            return Err(format!(
                "There is no hint {index} on that page: it has {count}, numbered 1 to \
                 {count}. Call get_page for the current list -- indices shift whenever a \
                 hint is removed."
            ));
        }
        if positions.contains(&(index - 1)) {
            return Err(format!(
                "Hint {index} is named twice in the same entry. Name each hint once."
            ));
        }
        positions.push(index - 1);
    }

    positions.sort_unstable_by(|a, b| b.cmp(a));
    Ok(positions)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(width: u32, height: u32) -> Page {
        Page {
            scan: "side-011.jpg".to_string(),
            scan_width: width,
            scan_height: height,
            ..Page::default()
        }
    }

    #[test]
    fn every_kind_parses_under_the_name_get_page_reports() {
        assert_eq!(parse_kind("image", None), Ok(HintType::Image));
        assert_eq!(parse_kind("callout", None), Ok(HintType::Callout));
        assert_eq!(parse_kind("garbage", None), Ok(HintType::Garbage));
        assert_eq!(parse_kind("box", None), Ok(HintType::Box));
        assert_eq!(
            parse_kind("dropcap", Some("A")),
            Ok(HintType::DropCap {
                letter: "A".to_string()
            })
        );
    }

    #[test]
    fn a_kind_is_forgiving_of_case_and_space() {
        assert_eq!(parse_kind("  BOX ", None), Ok(HintType::Box));
    }

    /// The rename's whole point: `block` is an hOCR paragraph, not a hint kind,
    /// and an agent that says it must be told so rather than silently given a
    /// Box.
    #[test]
    fn block_is_not_a_hint_kind() {
        let err = parse_kind("block", None).unwrap_err();
        assert!(err.contains("not a hint kind"), "{err}");
        assert!(err.contains("box"), "{err}");
    }

    #[test]
    fn a_dropcap_without_its_letter_is_refused() {
        let err = parse_kind("dropcap", None).unwrap_err();
        assert!(err.contains("letter"), "{err}");
        assert!(parse_kind("dropcap", Some("   ")).is_err());
    }

    #[test]
    fn a_letter_on_another_kind_is_refused_rather_than_dropped() {
        let err = parse_kind("image", Some("A")).unwrap_err();
        assert!(err.contains("takes no letter"), "{err}");
    }

    #[test]
    fn an_area_inside_the_scan_is_taken_as_given() {
        assert_eq!(
            parse_area(&[100, 200, 900, 400], &page(1000, 1400)),
            Ok(PixelRect {
                left: 100,
                top: 200,
                right: 900,
                bottom: 400
            })
        );
    }

    /// Scanning dirt lives in the margin the crop excludes, so the bound is the
    /// scan, not the printed page.
    #[test]
    fn an_area_in_the_scanning_margin_is_allowed() {
        assert!(parse_area(&[0, 0, 40, 40], &page(1000, 1400)).is_ok());
    }

    #[test]
    fn an_area_past_the_edge_of_the_scan_is_refused() {
        let err = parse_area(&[100, 200, 1200, 400], &page(1000, 1400)).unwrap_err();
        assert!(err.contains("right edge"), "{err}");
        let err = parse_area(&[100, 200, 900, 1500], &page(1000, 1400)).unwrap_err();
        assert!(err.contains("bottom edge"), "{err}");
    }

    #[test]
    fn an_area_enclosing_nothing_is_refused() {
        assert!(parse_area(&[100, 200, 100, 400], &page(1000, 1400)).is_err());
        assert!(parse_area(&[100, 200, 900, 200], &page(1000, 1400)).is_err());
        assert!(parse_area(&[900, 200, 100, 400], &page(1000, 1400)).is_err());
    }

    #[test]
    fn an_area_that_is_not_four_numbers_is_refused() {
        let err = parse_area(&[100, 200, 900], &page(1000, 1400)).unwrap_err();
        assert!(err.contains("four numbers"), "{err}");
    }

    /// A project imported before scan sizes were recorded still gets its hints.
    #[test]
    fn a_page_of_unknown_size_is_checked_for_shape_only() {
        assert!(parse_area(&[100, 200, 99_000, 99_000], &page(0, 0)).is_ok());
        assert!(parse_area(&[100, 200, 100, 400], &page(0, 0)).is_err());
    }

    #[test]
    fn removals_come_back_back_to_front() {
        assert_eq!(removal_positions(5, &[1, 4, 2]), Ok(vec![3, 1, 0]));
    }

    #[test]
    fn an_index_off_the_end_is_refused_with_the_count() {
        let err = removal_positions(3, &[4]).unwrap_err();
        assert!(err.contains("it has 3"), "{err}");
        assert!(removal_positions(3, &[0]).is_err());
    }

    #[test]
    fn the_same_index_twice_is_refused() {
        let err = removal_positions(5, &[2, 2]).unwrap_err();
        assert!(err.contains("twice"), "{err}");
    }

    #[test]
    fn a_page_with_no_hints_has_nothing_to_remove() {
        assert!(removal_positions(0, &[1]).is_err());
        assert!(removal_positions(5, &[]).is_err());
    }
}
