//! The markdown, and the ladder it hangs the headings on.

use super::markdown::*;
use crate::hocr_parser::HocrBlockKind as K;

#[test]
fn the_top_kind_the_book_uses_gets_one_hash() {
    // A book of chapters and sections that has no parts opens on `# Chapter`.
    // Mapping kinds to levels by name would have made it `## Chapter` for want
    // of a part it never had.
    let ladder = [K::Chapter, K::Section];
    assert_eq!(level_of(K::Chapter, &ladder), 1);
    assert_eq!(level_of(K::Section, &ladder), 2);
}

#[test]
fn a_book_with_parts_pushes_the_rest_down_a_rung() {
    let ladder = [K::Part, K::Chapter, K::Section];
    assert_eq!(level_of(K::Part, &ladder), 1);
    assert_eq!(level_of(K::Chapter, &ladder), 2);
    assert_eq!(level_of(K::Section, &ladder), 3);
}

#[test]
fn a_book_of_one_heading_kind_gets_one_hash() {
    assert_eq!(level_of(K::Subsection, &[K::Subsection]), 1);
}

#[test]
fn a_kind_the_scan_did_not_see_keeps_its_own_rank() {
    // Not a case we expect -- the ladder is scanned from the same book -- but
    // falling back to the kind's own depth keeps headings in order rather than
    // flattening them all onto `#`.
    assert_eq!(level_of(K::Section, &[K::Chapter]), 3);
}

#[test]
fn markdown_has_only_six_levels() {
    let ladder = [
        K::Part,
        K::Chapter,
        K::Section,
        K::Subsection,
        K::Subsubsection,
        K::Subsubsubsection,
        K::Subsubsubsubsection,
    ];
    assert_eq!(level_of(K::Subsubsubsubsection, &ladder), 6);
}

#[test]
fn an_image_is_named_after_the_page_and_the_block() {
    assert_eq!(image_name("12", "par_1_7"), "12-par_1_7.jpg");
}

#[test]
fn an_image_name_cannot_walk_out_of_its_folder() {
    // Page names come from the book and block ids from Tesseract, so neither is
    // ours to trust as a file name.
    assert_eq!(image_name("../../etc", "pa/ss wd"), "______etc-pa_ss_wd.jpg");
}
