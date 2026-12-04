//! Scan-filename generation for PDF import.
//!
//! Pure logic: no Pdfium, no filesystem. A PDF is usually appended to a book
//! that already holds pages, so the importer must continue an existing
//! numbering rather than restart at zero. The user supplies the filename the
//! *first imported page* should get (e.g. `side-437`); everything else is
//! derived from it.
//!
//! Note this names the on-disk scan file — [`crate::routes::projects::models::Page::scan`],
//! whose stem is the `{stem}` route parameter and the `pages/hocr/<stem>/`
//! directory. The printed page name (`Page::name`: `front`, `ii`, `1`) is a
//! separate concept, assigned later by the page-list renaming tools.

use std::collections::HashSet;

/// Zero-padding used when the user's pattern carries no digits at all.
pub const DEFAULT_WIDTH: usize = 3;

/// Longest stem we will generate, to keep paths sane.
const MAX_STEM_LEN: usize = 100;

/// A parsed "first page filename", decomposed into the parts needed to
/// generate a run of names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamePattern {
    /// Everything before the trailing digit run, e.g. `side-`.
    pub prefix: String,
    /// The value the first imported page gets, e.g. `437`.
    pub start: u32,
    /// Zero-padding width taken from the digit run, e.g. `3` for `437`.
    pub width: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameError {
    /// The field was blank.
    Empty,
    /// Illegal characters, a path separator, or a `..` component.
    Invalid(String),
    /// The digit run cannot be held in a `u32`, or the stem is absurdly long.
    TooLong(String),
    /// The derived offset would number a page below zero.
    Underflow {
        first_filename: String,
        shortfall: i64,
    },
}

impl std::fmt::Display for NameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NameError::Empty => write!(f, "enter a filename for the first imported page"),
            NameError::Invalid(s) => write!(
                f,
                "'{s}' is not a usable filename: use letters, digits, '-', '_' and '.' only"
            ),
            NameError::TooLong(s) => write!(f, "'{s}' is too long to use as a filename"),
            NameError::Underflow { first_filename, shortfall } => write!(
                f,
                "'{first_filename}' is too low for the selected pages: the numbering would fall {shortfall} below zero"
            ),
        }
    }
}

fn is_allowed(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.'
}

/// Parse a user-entered first-page filename into a [`NamePattern`].
///
/// Any extension the user typed is *not* honoured — the render format decides
/// that — so `side-437.png` parses exactly like `side-437`.
pub fn parse_pattern(input: &str) -> Result<NamePattern, NameError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(NameError::Empty);
    }
    if trimmed.len() > MAX_STEM_LEN {
        return Err(NameError::TooLong(trimmed.to_string()));
    }

    // Drop a trailing image extension if the user typed one.
    let stem = match trimmed.rsplit_once('.') {
        Some((head, ext))
            if !head.is_empty()
                && matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "tif" | "tiff" | "webp"
                ) =>
        {
            head
        }
        _ => trimmed,
    };

    if stem.is_empty() {
        return Err(NameError::Empty);
    }
    if stem.contains("..")
        || stem.starts_with('.')
        || !stem.chars().all(is_allowed)
    {
        return Err(NameError::Invalid(trimmed.to_string()));
    }

    // Split the trailing run of digits off the end.
    let digit_start = stem
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_digit())
        .map(|(i, _)| i)
        .last();

    match digit_start {
        Some(i) => {
            let (prefix, digits) = stem.split_at(i);
            let start = digits
                .parse::<u32>()
                .map_err(|_| NameError::TooLong(trimmed.to_string()))?;
            Ok(NamePattern {
                prefix: prefix.to_string(),
                start,
                width: digits.len(),
            })
        }
        None => {
            // No digits at all: treat the whole thing as a prefix and start at 1.
            let prefix = if stem.ends_with('-') || stem.ends_with('_') {
                stem.to_string()
            } else {
                format!("{stem}-")
            };
            Ok(NamePattern {
                prefix,
                start: 1,
                width: DEFAULT_WIDTH,
            })
        }
    }
}

impl NamePattern {
    /// Render a number using this pattern's prefix and padding. Padding is a
    /// minimum, so a run that overflows its width grows instead of truncating.
    pub fn stem_for(&self, number: u32) -> String {
        format!(
            "{}{:0width$}",
            self.prefix,
            number,
            width = self.width
        )
    }

    /// The pattern that continues one past this one's start value.
    pub fn next(&self) -> NamePattern {
        NamePattern {
            prefix: self.prefix.clone(),
            start: self.start.saturating_add(1),
            width: self.width,
        }
    }
}

/// One page the import will produce.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedPage {
    /// Zero-based page index within the source PDF.
    pub pdf_page_index: u16,
    /// Filename stem, e.g. `side-437`.
    pub stem: String,
    /// Full filename including extension, e.g. `side-437.png`.
    pub filename: String,
}

/// Work out the filename for every selected PDF page.
///
/// Numbering is by *offset*, not by position in the selection:
/// `offset = start - pages[0]`, then each page gets `pdf_page_index + offset`.
/// For a contiguous selection this is the same as counting up from `start`,
/// but when the selection skips pages the gaps are preserved in the numbering,
/// which is what the "spotting missing pages" workflow wants.
pub fn plan_names(
    pattern: &NamePattern,
    pages: &[u16],
    ext: &str,
) -> Result<Vec<PlannedPage>, NameError> {
    if pages.is_empty() {
        return Ok(Vec::new());
    }

    let first = pages[0] as i64;
    let offset = pattern.start as i64 - first;

    // The lowest-numbered page is the first one, since `pages` is ascending;
    // guard anyway in case a caller passes an unsorted slice.
    let lowest = pages.iter().map(|p| *p as i64 + offset).min().unwrap_or(0);
    if lowest < 0 {
        return Err(NameError::Underflow {
            first_filename: pattern.stem_for(pattern.start),
            shortfall: -lowest,
        });
    }

    Ok(pages
        .iter()
        .map(|&page| {
            let number = (page as i64 + offset) as u32;
            let stem = pattern.stem_for(number);
            PlannedPage {
                pdf_page_index: page,
                filename: format!("{stem}.{ext}"),
                stem,
            }
        })
        .collect())
}

/// Planned stems that would clash with something already in the project.
///
/// Compared on the *stem*, not the full filename: the stem is what names the
/// `pages/hocr/<stem>/` directory and the `<stem>.jpg` thumbnail, so
/// `side-437.png` collides with an existing `side-437.jpg`.
pub fn collisions(planned: &[PlannedPage], existing_stems: &HashSet<String>) -> Vec<String> {
    let mut hits: Vec<String> = planned
        .iter()
        .filter(|p| existing_stems.contains(&p.stem))
        .map(|p| p.filename.clone())
        .collect();
    hits.sort();
    hits.dedup();
    hits
}

/// Duplicate stems *within* one planned run. Only reachable if a caller passes
/// a page list containing repeats.
pub fn internal_duplicates(planned: &[PlannedPage]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut dups: Vec<String> = planned
        .iter()
        .filter(|p| !seen.insert(p.stem.clone()))
        .map(|p| p.filename.clone())
        .collect();
    dups.sort();
    dups.dedup();
    dups
}

/// Turn an arbitrary filename into something safe to use as a stem.
pub fn sanitize_stem(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(raw);
    let base = base.rsplit_once('.').map_or(base, |(head, _)| {
        if head.is_empty() { base } else { head }
    });

    let mut out = String::new();
    let mut last_dash = false;
    for c in base.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out.truncate(40);
    while out.ends_with('-') {
        out.pop();
    }

    if out.is_empty() {
        "page".to_string()
    } else {
        out
    }
}

/// Suggest the filename to prefill the import field with.
///
/// Continues the project's existing numbering when there is one: the scan with
/// the highest trailing number wins, and its prefix and width are reused. An
/// empty project falls back to the PDF's own filename.
pub fn suggest_pattern<'a, I>(existing_scans: I, pdf_filename: &str) -> NamePattern
where
    I: IntoIterator<Item = &'a str>,
{
    let mut best: Option<NamePattern> = None;

    for scan in existing_scans {
        let stem = scan.rsplit_once('.').map_or(scan, |(head, _)| head);
        // Only consider names that actually end in digits; a name without them
        // tells us nothing about where to continue.
        let Ok(parsed) = parse_pattern(stem) else {
            continue;
        };
        if !stem.chars().last().is_some_and(|c| c.is_ascii_digit()) {
            continue;
        }
        if best.as_ref().is_none_or(|b| parsed.start > b.start) {
            best = Some(parsed);
        }
    }

    match best {
        Some(b) => b.next(),
        None => NamePattern {
            prefix: format!("{}-", sanitize_stem(pdf_filename)),
            start: 1,
            width: DEFAULT_WIDTH,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pat(prefix: &str, start: u32, width: usize) -> NamePattern {
        NamePattern { prefix: prefix.to_string(), start, width }
    }

    #[test]
    fn parses_the_documented_examples() {
        assert_eq!(parse_pattern("side-437").unwrap(), pat("side-", 437, 3));
        assert_eq!(parse_pattern("scan0012").unwrap(), pat("scan", 12, 4));
        assert_eq!(parse_pattern("A-1").unwrap(), pat("A-", 1, 1));
        assert_eq!(parse_pattern("plate").unwrap(), pat("plate-", 1, DEFAULT_WIDTH));
    }

    #[test]
    fn parses_bare_digits_and_trailing_separators() {
        assert_eq!(parse_pattern("12").unwrap(), pat("", 12, 2));
        assert_eq!(parse_pattern("side-").unwrap(), pat("side-", 1, DEFAULT_WIDTH));
        assert_eq!(parse_pattern("side_").unwrap(), pat("side_", 1, DEFAULT_WIDTH));
    }

    #[test]
    fn ignores_a_typed_extension() {
        assert_eq!(parse_pattern("side-437.png").unwrap(), pat("side-", 437, 3));
        assert_eq!(parse_pattern("side-437.JPG").unwrap(), pat("side-", 437, 3));
        // A dot that is not an image extension stays part of the stem.
        assert_eq!(parse_pattern("side.437").unwrap(), pat("side.", 437, 3));
    }

    #[test]
    fn trims_surrounding_whitespace() {
        assert_eq!(parse_pattern("  side-437  ").unwrap(), pat("side-", 437, 3));
    }

    #[test]
    fn rejects_unusable_input() {
        assert_eq!(parse_pattern(""), Err(NameError::Empty));
        assert_eq!(parse_pattern("   "), Err(NameError::Empty));
        assert!(matches!(parse_pattern("../etc/passwd"), Err(NameError::Invalid(_))));
        assert!(matches!(parse_pattern("a/b"), Err(NameError::Invalid(_))));
        assert!(matches!(parse_pattern("a\\b"), Err(NameError::Invalid(_))));
        assert!(matches!(parse_pattern(".hidden"), Err(NameError::Invalid(_))));
        assert!(matches!(parse_pattern("side 437"), Err(NameError::Invalid(_))));
        assert!(matches!(parse_pattern("sidé-437"), Err(NameError::Invalid(_))));
        assert!(matches!(parse_pattern("x".repeat(200).as_str()), Err(NameError::TooLong(_))));
        // Digit run too large for u32.
        assert!(matches!(parse_pattern("side-99999999999"), Err(NameError::TooLong(_))));
    }

    #[test]
    fn contiguous_selection_counts_up() {
        let p = parse_pattern("side-437").unwrap();
        let planned = plan_names(&p, &[5, 6, 7], "png").unwrap();
        let names: Vec<_> = planned.iter().map(|x| x.filename.as_str()).collect();
        assert_eq!(names, ["side-437.png", "side-438.png", "side-439.png"]);
        assert_eq!(planned[0].pdf_page_index, 5);
        assert_eq!(planned[2].pdf_page_index, 7);
    }

    #[test]
    fn skipped_pages_leave_gaps_in_the_numbering() {
        let p = parse_pattern("side-437").unwrap();
        let planned = plan_names(&p, &[5, 7], "png").unwrap();
        let names: Vec<_> = planned.iter().map(|x| x.filename.as_str()).collect();
        // Page 6 was not selected, so 438 is left unused.
        assert_eq!(names, ["side-437.png", "side-439.png"]);
    }

    #[test]
    fn width_grows_on_overflow_but_is_honoured_otherwise() {
        let p = parse_pattern("side-998").unwrap();
        let planned = plan_names(&p, &[0, 1, 2, 3], "png").unwrap();
        let names: Vec<_> = planned.iter().map(|x| x.filename.as_str()).collect();
        assert_eq!(names, ["side-998.png", "side-999.png", "side-1000.png", "side-1001.png"]);

        let unpadded = parse_pattern("A-1").unwrap();
        let planned = plan_names(&unpadded, &[0, 1], "jpg").unwrap();
        let names: Vec<_> = planned.iter().map(|x| x.filename.as_str()).collect();
        assert_eq!(names, ["A-1.jpg", "A-2.jpg"]);
    }

    #[test]
    fn offset_is_relative_to_the_first_selected_page() {
        // Importing PDF pages 100..=101 anchored at side-000 must not
        // produce side-100; the first selected page is the anchor.
        let p = parse_pattern("side-000").unwrap();
        let planned = plan_names(&p, &[100, 101], "png").unwrap();
        let names: Vec<_> = planned.iter().map(|x| x.filename.as_str()).collect();
        assert_eq!(names, ["side-000.png", "side-001.png"]);
    }

    #[test]
    fn underflow_is_reported_not_wrapped() {
        // Unsorted input whose later page sits below the anchor.
        let p = parse_pattern("side-002").unwrap();
        let err = plan_names(&p, &[10, 5], "png").unwrap_err();
        assert!(matches!(err, NameError::Underflow { shortfall: 3, .. }), "got {err:?}");
    }

    #[test]
    fn empty_selection_plans_nothing() {
        let p = parse_pattern("side-437").unwrap();
        assert!(plan_names(&p, &[], "png").unwrap().is_empty());
    }

    #[test]
    fn collisions_compare_on_stem_across_extensions() {
        let p = parse_pattern("side-100").unwrap();
        let planned = plan_names(&p, &[0, 1, 2], "png").unwrap();
        // The project holds JPEGs; the import would write PNGs with the same stems.
        let existing: HashSet<String> =
            ["side-100", "side-102"].iter().map(|s| s.to_string()).collect();
        assert_eq!(collisions(&planned, &existing), ["side-100.png", "side-102.png"]);
    }

    #[test]
    fn no_collisions_when_continuing_past_the_end() {
        let p = parse_pattern("side-477").unwrap();
        let planned = plan_names(&p, &[0, 1], "png").unwrap();
        let existing: HashSet<String> =
            (0..=476).map(|n| format!("side-{n:03}")).collect();
        assert!(collisions(&planned, &existing).is_empty());
    }

    #[test]
    fn internal_duplicates_are_detected() {
        let p = parse_pattern("side-001").unwrap();
        let planned = plan_names(&p, &[3, 3], "png").unwrap();
        assert_eq!(internal_duplicates(&planned), ["side-001.png"]);
    }

    #[test]
    fn suggests_the_next_name_from_existing_scans() {
        let scans: Vec<String> = (0..=476).map(|n| format!("side-{n:03}.jpg")).collect();
        let refs: Vec<&str> = scans.iter().map(|s| s.as_str()).collect();
        assert_eq!(suggest_pattern(refs, "whatever.pdf"), pat("side-", 477, 3));
    }

    #[test]
    fn suggestion_ignores_names_without_digits() {
        let got = suggest_pattern(vec!["cover.jpg", "side-007.jpg", "back.jpg"], "b.pdf");
        assert_eq!(got, pat("side-", 8, 3));
    }

    #[test]
    fn suggests_from_the_pdf_name_for_an_empty_project() {
        assert_eq!(
            suggest_pattern(Vec::<&str>::new(), "My Book (2nd ed.).pdf"),
            pat("My-Book-2nd-ed-", 1, DEFAULT_WIDTH)
        );
    }

    #[test]
    fn suggestion_round_trips_through_the_parser() {
        // What we prefill must parse back to the same thing, or the UI and the
        // backend would disagree about the first filename.
        let scans = vec!["side-476.jpg"];
        let suggested = suggest_pattern(scans, "x.pdf");
        let text = suggested.stem_for(suggested.start);
        assert_eq!(text, "side-477");
        assert_eq!(parse_pattern(&text).unwrap(), suggested);
    }

    #[test]
    fn sanitize_handles_awkward_filenames() {
        assert_eq!(sanitize_stem("My Book.pdf"), "My-Book");
        assert_eq!(sanitize_stem("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_stem("a///b.pdf"), "b");
        // Nothing but dots: the extension strips to "...", which has no
        // usable characters, so the fallback applies.
        assert_eq!(sanitize_stem("....pdf"), "page");
        assert_eq!(sanitize_stem("---.pdf"), "page");
        assert_eq!(sanitize_stem(""), "page");
        assert_eq!(sanitize_stem("ünïcödé.pdf"), "n-c-d");
        assert!(sanitize_stem(&"x".repeat(100)).len() <= 40);
    }
}
