//! What happens where two lines meet.

use super::lines::*;
use crate::hocr_parser::{HocrBbox, HocrLine, HocrWord};

fn word(text: &str) -> HocrWord {
    HocrWord {
        level: "word".to_string(),
        id: String::new(),
        bbox: HocrBbox([0, 0, 1, 1]),
        lang: None,
        text: text.to_string(),
        wconf: 95,
        dropcap: None,
    }
}

fn line(words: &[&str]) -> HocrLine {
    HocrLine {
        level: "line".to_string(),
        id: String::new(),
        bbox: HocrBbox([0, 0, 1, 1]),
        lang: None,
        words: words.iter().map(|w| word(w)).collect(),
        baseline: None,
        x_size: None,
        x_descenders: None,
        x_ascenders: None,
    }
}

#[test]
fn a_plain_line_end_becomes_one_space() {
    let text = join_lines(&[line(&["Winter", "came"]), line(&["early", "that", "year."])]);
    assert_eq!(text, "Winter came early that year.");
}

#[test]
fn a_hyphen_at_the_line_end_glues_the_word_and_goes() {
    // The scan's own artefact: "fænomener" set across two lines.
    let text = join_lines(&[line(&["det", "såkaldte", "permafrostfæno-"]), line(&["mener."])]);
    assert_eq!(text, "det såkaldte permafrostfænomener.");
}

#[test]
fn all_three_hyphens_glue() {
    // Which of them Tesseract emits we have never checked, so all three do the
    // same thing and this test is where a surprise would show up.
    for hyphen in HYPHENS {
        let text = join_lines(&[line(&[&format!("fæno{hyphen}")]), line(&["mener"])]);
        assert_eq!(text, "fænomener", "{hyphen:?} should glue");
    }
}

#[test]
fn a_compound_at_the_line_end_is_glued_wrongly_on_purpose() {
    // The mock cannot tell a broken word from a compound that happens to fall
    // at the line end, and this is the case the planners want made explicit in
    // the hOCR. The day lines carry hints, this test fails and says so.
    let text = join_lines(&[line(&["Kiev-"]), line(&["Rusland"])]);
    assert_eq!(
        text, "KievRusland",
        "wrong, and recorded as wrong: a line hint is what fixes it"
    );
}

#[test]
fn an_empty_line_is_not_a_break() {
    // A line the OCR left without words is an artefact of the scan, not
    // something the prose meant.
    let text = join_lines(&[line(&["Winter"]), line(&[]), line(&["came"])]);
    assert_eq!(text, "Winter came");
}

#[test]
fn the_verdict_is_the_one_the_join_uses() {
    assert_eq!(
        does_line_continue(&line(&["fæno-"]), &line(&["mener"])),
        LineJoin::Hyphenated
    );
    assert_eq!(
        does_line_continue(&line(&["came"]), &line(&["early"])),
        LineJoin::Spaced
    );
}
