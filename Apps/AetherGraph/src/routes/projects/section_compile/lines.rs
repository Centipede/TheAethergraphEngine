//! Where one line of a scan meets the next.
//!
//! # The mock
//!
//! Lines carry no hints. Blocks do -- [`HocrBlockHints`] holds the tests and
//! the two verdicts that Bridge mode writes -- but the line below a line is a
//! question nobody has asked the operator yet, and there is no way in the UI to
//! answer it. The planners want it explicit in the hOCR, the way a paragraph's
//! edges already are.
//!
//! Until then [`does_line_continue`] guesses from the text, and it is the only
//! place in the codebase that answers the question. When lines gain hints, this
//! body reads them and nothing else changes.
//!
//! [`HocrBlockHints`]: crate::hocr_parser::HocrBlockHints

use crate::hocr_parser::HocrLine;

/// The three hyphens a scan can end a line with.
///
/// Which one Tesseract actually emits is a thing we have never checked, so all
/// three glue and a test asserts each: the day a real scan disagrees, the test
/// is where it says so.
pub const HYPHENS: [char; 3] = ['-', '\u{2010}', '\u{00AD}'];

/// What to do where two lines meet.
///
/// [`LineJoin::Broken`] is never constructed yet: the mock cannot tell verse
/// from prose, and only an explicit hint will. It is in the enum because the
/// join already knows what to do with it, so the day lines carry hints there is
/// one body to change and no new case to find.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum LineJoin {
    /// A word broken across the line end: glue the halves and drop the hyphen.
    Hyphenated,
    /// Ordinary running text: one space.
    Spaced,
    /// A line break the prose means -- verse, an address, a table of contents.
    /// Nothing produces this yet; the mock cannot tell, and only an explicit
    /// hint will.
    Broken,
}

/// Whether `line` runs on into `next`, and how.
///
/// **This is a mock.** It reads the last character of the line and nothing
/// else: a trailing hyphen means the word is broken, anything else means a
/// space. It is wrong about a compound that happens to fall at the line end --
/// `Kiev-` / `Rusland` becomes `KievRusland` -- and that case is exactly why
/// the planners want the hint in the hOCR rather than guessed here. It also
/// never returns [`LineJoin::Broken`], because a guess cannot tell verse from
/// prose.
pub fn does_line_continue(line: &HocrLine, _next: &HocrLine) -> LineJoin {
    match line_text(line).chars().last() {
        Some(last) if HYPHENS.contains(&last) => LineJoin::Hyphenated,
        _ => LineJoin::Spaced,
    }
}

/// One line's words, in order, with the whitespace they are separated by.
pub fn line_text(line: &HocrLine) -> String {
    let words: Vec<&str> = line
        .words
        .iter()
        .map(|word| word.text.trim())
        .filter(|text| !text.is_empty())
        .collect();
    words.join(" ")
}

/// Every line of a logical block, joined into prose.
///
/// The lines arrive as one array however many hOCR blocks or pages they came
/// from: which typographical block a line sat in is a fact about the layout and
/// has no say in the words, so the page turn is just another line boundary and
/// there is no seam to special-case.
pub fn join_lines(lines: &[HocrLine]) -> String {
    let mut out = String::new();
    let mut previous: Option<&HocrLine> = None;

    for line in lines {
        let text = line_text(line);
        if text.is_empty() {
            // A line with no words is not a line break the prose meant; it is
            // an artefact of the scan, and the lines either side of it are
            // neighbours.
            continue;
        }
        if let Some(previous) = previous {
            match does_line_continue(previous, line) {
                // The hyphen belongs to the line end, not to the word.
                LineJoin::Hyphenated => {
                    out.pop();
                }
                LineJoin::Broken => out.push('\n'),
                LineJoin::Spaced => out.push(' '),
            }
        }
        out.push_str(&text);
        previous = Some(line);
    }
    out
}
