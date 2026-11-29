//! Finding the lines on a page that form a heading named in a table of contents.
//!
//! The division of labour is deliberate. This module does the deterministic half:
//! normalise text, grow a window over consecutive lines, score it against the target,
//! rank what comes back. It never decides. Choosing between two plausible candidates,
//! and deciding what counts as a miss, is the agent's job — it is the one party that
//! knows what the user said about how this particular book sets its headings.
//!
//! Matching is done at LINE level rather than block level. A heading is a run of
//! consecutive lines, and whether Tesseract happened to make that run its own paragraph
//! is an accident of the scan, not a property of the book.

use crate::hocr_parser::{HocrLine, HocrPage};

/// Longest run of consecutive lines ever considered as one heading.
pub const MAX_LINES_CAP: usize = 4;

/// Stop growing a window once it is this much longer than the target. Growth exists to
/// reach the target's length, so overshooting it by half means this run is not the one.
const LENGTH_OVERSHOOT: f32 = 1.6;

/// Shortest word worth using as a cheap pre-filter token.
const TOKEN_MIN_CHARS: usize = 3;

/// Below this ratio the two strings are close enough in length that a plain comparison
/// says everything, and looking for the target *inside* the window would only find noise.
const CONTAINMENT_RATIO: f32 = 1.15;

/// How much longer than the target a window may be before containment starts to lose
/// credit. Generous enough to cover a heading that carries its own number in front of
/// it, tight enough that a line of body text cannot score as a heading just for
/// mentioning the word.
const CONTAINMENT_ALLOWANCE: f32 = 1.5;

// ── TEXT ─────────────────────────────────────────────────────────────────────

/// Normalise for comparison: lower case, punctuation to space, whitespace collapsed.
///
/// Digits and non-ASCII letters are kept, unlike [`super::features`]'s
/// `normalise_for_repeat`, which strips digits because a running header's page number is
/// the one part guaranteed to differ. Here the opposite holds: `Krise 1533-47` and
/// `Rusland i 1600-tallet` are headings whose digits are the most distinctive thing
/// about them, and `æøå` must survive for a Danish book to match at all.
pub fn normalise(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .flat_map(|c| c.to_lowercase())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Drop a trailing run of digits — the folio number a table of contents prints after the
/// title. Applied to the target only: a heading in the body does not carry its own page
/// number, so leaving it on would penalise every real match by its length.
pub fn strip_trailing_folio(normalised: &str) -> String {
    let tokens: Vec<&str> = normalised.split_whitespace().collect();
    match tokens.as_slice() {
        // Nothing but a number: keep it. A numbered heading is still a heading, and an
        // empty target would match everything on the page.
        [_] | [] => normalised.to_string(),
        [head @ .., last] if last.chars().all(|c| c.is_ascii_digit()) => head.join(" "),
        _ => normalised.to_string(),
    }
}

/// A line's text, words joined by single spaces.
pub fn line_text(line: &HocrLine) -> String {
    let words: Vec<&str> = line
        .words
        .iter()
        .map(|w| w.text.trim())
        .filter(|t| !t.is_empty())
        .collect();
    words.join(" ")
}

/// Join consecutive lines the way a reader would.
///
/// A line ending in a hyphen is a word broken across the line break, so the hyphen and
/// the space both go: `selvstændig-` + `hed og fald` reads as `selvstændighed og fald`.
/// Same rule as `HocrBlock::test_hyphenation` uses to detect the case.
pub fn join_lines(texts: &[String]) -> String {
    let mut out = String::new();
    for (i, text) in texts.iter().enumerate() {
        let text = text.trim();
        if i > 0 {
            let hyphenated = out.ends_with('-') || out.ends_with('—') || out.ends_with('–');
            if hyphenated {
                out.pop();
            } else if !out.is_empty() {
                out.push(' ');
            }
        }
        out.push_str(text);
    }
    out
}

// ── PAGE LINES ───────────────────────────────────────────────────────────────

/// One line of a page, with everything needed to act on it afterwards.
#[derive(Debug, Clone)]
pub struct LineRef {
    /// Index of the carea this line sits in. A heading never spans two careas, so this
    /// is what stops a window joining lines from two different columns.
    pub carea: usize,
    pub carea_id: String,
    pub block_id: String,
    pub line_id: String,
    pub text: String,
    pub bbox: [i32; 4],
    /// How many lines the block this line belongs to has in total. Used to work out
    /// whether a window covers whole blocks or cuts into one.
    pub block_line_count: usize,
}

/// Every line on the page in document order: down each carea in turn, never across.
pub fn page_lines(page: &HocrPage) -> Vec<LineRef> {
    let mut out = Vec::new();
    for (c, carea) in page.careas.iter().enumerate() {
        for block in &carea.blocks {
            for line in &block.lines {
                out.push(LineRef {
                    carea: c,
                    carea_id: carea.id.clone(),
                    block_id: block.id.clone(),
                    line_id: line.id.clone(),
                    text: line_text(line),
                    bbox: line.bbox.0,
                    block_line_count: block.lines.len(),
                });
            }
        }
    }
    out
}

// ── SCORING ──────────────────────────────────────────────────────────────────

/// How a candidate run lines up with the blocks underneath it, and therefore what would
/// have to happen to turn it into one heading block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// The run is exactly one whole block. Retype it and you are done.
    Retype,
    /// The run is several whole consecutive blocks. Merge them, then retype.
    MergeBlocks,
    /// The run is only part of a block — OCR glued the heading to its neighbour. The
    /// block would have to be split first, which this branch deliberately does not do.
    SplitNeeded,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Retype => "retype",
            Action::MergeBlocks => "merge_blocks",
            Action::SplitNeeded => "split_needed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub carea_id: String,
    pub block_ids: Vec<String>,
    pub line_ids: Vec<String>,
    /// The run's text as it reads on the page, before normalisation.
    pub text: String,
    pub score: f64,
    /// What was taken off the front before scoring, when `ignore_leading` matched.
    pub prefix_ignored: Option<String>,
    pub action: Action,
    /// The other lines of the block the run sits in, when `action` is `SplitNeeded`.
    /// These are what a split would need, so they are reported rather than looked up again.
    pub sibling_line_ids: Vec<String>,
    /// The run's own bounding box, the union of its lines'.
    pub bbox: [i32; 4],
}

#[derive(Debug, Clone)]
pub struct MatchOpts {
    pub max_lines: usize,
    pub ignore_leading: Vec<String>,
    pub min_score: f64,
    pub max_candidates: usize,
}

impl Default for MatchOpts {
    fn default() -> Self {
        Self {
            max_lines: 2,
            ignore_leading: Vec::new(),
            min_score: 0.55,
            max_candidates: 5,
        }
    }
}

/// Plain edit-distance similarity, 0.0 to 1.0.
pub fn similarity(a: &str, b: &str) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    strsim::normalized_levenshtein(a, b)
}

/// How well the shorter string is contained in the longer one.
///
/// Deliberately fuzzy rather than `str::contains`. The rule of thumb this implements —
/// "if the line is in the heading but much shorter, try joining it with its neighbour" —
/// is about structure, and a hard containment test would answer the structural question
/// with a spelling test. This very book has `fålske` where it means `falske`; one bad
/// character must not be able to hide a true match. So: slide a window the length of the
/// shorter string along the longer one and keep the best edit-distance score.
pub fn containment(window: &str, target: &str) -> f64 {
    let window_len = window.chars().count();
    let target_len = target.chars().count();
    if window_len == 0 || target_len == 0 {
        return 0.0;
    }

    // Direction matters, and getting it wrong breaks the whole method. A window that is
    // only PART of the target must score badly, because a low score is exactly what
    // tells the caller to grow the window and try again. Rewarding it would make the
    // first line of every two-line heading look like a perfect match, and the heading
    // would never be found whole.
    if (window_len as f32) < target_len as f32 * CONTAINMENT_RATIO {
        return 0.0;
    }

    // The window is the longer string, so look for the target inside it. Lengths are
    // tried either side of the target's, since an OCR error can add or drop characters
    // and an exact-length window would be punished for it twice.
    let tolerance = (target_len / 8).max(2);
    let window_chars: Vec<char> = window.chars().collect();
    let mut best = 0.0_f64;

    for len in target_len.saturating_sub(tolerance).max(1)..=(target_len + tolerance).min(window_len)
    {
        for start in 0..=(window_len - len) {
            let slice: String = window_chars[start..start + len].iter().collect();
            let score = strsim::normalized_levenshtein(target, &slice);
            if score > best {
                best = score;
                if best >= 1.0 {
                    break;
                }
            }
        }
    }

    // How much of the window the target actually accounts for. Without this, a body line
    // that merely contains the word -- "geografi på den ene side og menneskets" against
    // the heading "Geografi" -- scores a perfect match, because the target really is in
    // there. The text around it is evidence against, not neutral, so the score is scaled
    // by how much of the window is surplus.
    let allowed = target_len as f32 * CONTAINMENT_ALLOWANCE;
    let coverage = (allowed / window_len as f32).min(1.0) as f64;
    best * coverage
}

/// Strip a leading word the user has warned about, plus any number that follows it.
///
/// This is where a spoken guideline lands: "in this book a chapter title is preceded by
/// `Chapter 4:`" becomes `ignore_leading: ["chapter"]`. Returns the remainder and what
/// was removed, so the agent can see its guess was actually used.
pub fn strip_leading(normalised: &str, ignore_leading: &[String]) -> (String, Option<String>) {
    if ignore_leading.is_empty() {
        return (normalised.to_string(), None);
    }
    let tokens: Vec<&str> = normalised.split_whitespace().collect();
    let Some(first) = tokens.first() else {
        return (normalised.to_string(), None);
    };
    let matches = ignore_leading
        .iter()
        .any(|w| normalise(w) == *first);
    if !matches {
        return (normalised.to_string(), None);
    }

    // Take the marker word, and a bare number after it if there is one: "chapter 4".
    let mut take = 1;
    if let Some(second) = tokens.get(1) {
        if second.chars().all(|c| c.is_ascii_digit()) {
            take = 2;
        }
    }
    if take >= tokens.len() {
        // Nothing would be left to match on; leave it alone.
        return (normalised.to_string(), None);
    }
    (tokens[take..].join(" "), Some(tokens[..take].join(" ")))
}

/// Score one window against each form of the target, taking the best view of it.
///
/// `targets` holds the entry with its trailing page number removed and, when that
/// changed anything, the entry as given. Trying both costs one more comparison and
/// settles a question that cannot be answered from the text alone: whether the trailing
/// number in `Moskva-staten 1242-1598` is a folio or half of a date range.
fn score_window(window: &str, targets: &[String], opts: &MatchOpts) -> (f64, Option<String>) {
    let (stripped, prefix) = strip_leading(window, &opts.ignore_leading);

    let mut best = 0.0_f64;
    let mut best_prefix = None;

    for target in targets {
        // The prefix reading is tried first and kept on a tie. Fuzzy containment would
        // find the title inside the window anyway, so without this the prefix would
        // never be reported — and the agent would have no way to see that the guideline
        // it was given actually fitted the page.
        if prefix.is_some() {
            let without = similarity(&stripped, target).max(containment(&stripped, target));
            if without >= best {
                best = without;
                best_prefix = prefix.clone();
            }
        }
        let plain = similarity(window, target).max(containment(window, target));
        if plain > best {
            best = plain;
            best_prefix = None;
        }
    }
    (best, best_prefix)
}

/// Tokens worth using to decide whether a line is worth scoring at all.
fn tokens(normalised: &str) -> Vec<&str> {
    normalised
        .split_whitespace()
        .filter(|t| t.chars().count() >= TOKEN_MIN_CHARS)
        .collect()
}

/// Find the runs of consecutive lines on `page` that could be the heading `target`.
///
/// Windows never cross a carea boundary, because reading order runs down each carea in
/// turn and two columns' lines are not consecutive in any sense a reader would accept.
pub fn scan_page(page: &HocrPage, target: &str, opts: &MatchOpts) -> Vec<Candidate> {
    let target_full = normalise(target);
    let target_norm = strip_trailing_folio(&target_full);
    if target_norm.is_empty() {
        return Vec::new();
    }
    // Both readings of the entry: without its page number, and exactly as given.
    let mut targets = vec![target_norm.clone()];
    if target_full != target_norm {
        targets.push(target_full);
    }
    // Growth is guarded against the longest reading, so a window is never cut short.
    let target_len = targets
        .iter()
        .map(|t| t.chars().count())
        .max()
        .unwrap_or(0) as f32;
    let target_tokens = tokens(&target_norm);

    let lines = page_lines(page);
    let max_lines = opts.max_lines.clamp(1, MAX_LINES_CAP);

    let mut candidates: Vec<Candidate> = Vec::new();

    for start in 0..lines.len() {
        let mut texts: Vec<String> = Vec::new();

        for n in 0..max_lines {
            let Some(line) = lines.get(start + n) else {
                break;
            };
            // A window is a run through one carea, so stop at the boundary.
            if line.carea != lines[start].carea {
                break;
            }
            texts.push(line.text.clone());

            let joined = join_lines(&texts);
            let joined_norm = normalise(&joined);
            if joined_norm.is_empty() {
                continue;
            }

            // Cheap pre-filter: a run that shares no substantial word with the target is
            // not worth the edit-distance work. Skipped when neither side has a long
            // enough word to compare, since then the filter would reject everything.
            if !target_tokens.is_empty() {
                let window_tokens = tokens(&joined_norm);
                if !window_tokens.is_empty()
                    && !window_tokens
                        .iter()
                        .any(|wt| target_tokens.iter().any(|tt| tt == wt))
                    && similarity(&joined_norm, &target_norm) < 0.4
                {
                    // Keep growing: the next line may bring the shared word with it.
                    continue;
                }
            }

            let (score, prefix_ignored) = score_window(&joined_norm, &targets, opts);
            if score >= opts.min_score {
                let run = &lines[start..start + n + 1];
                candidates.push(build_candidate(
                    run,
                    &lines,
                    joined,
                    score,
                    prefix_ignored,
                ));
            }

            // Growth exists to reach the target's length. Once well past it, a longer
            // run can only be worse, so stop rather than scoring the rest.
            if joined_norm.chars().count() as f32 > target_len * LENGTH_OVERSHOOT {
                break;
            }
        }
    }

    finish(candidates, opts.max_candidates)
}

/// Work out which blocks a run touches and whether it covers them whole.
fn build_candidate(
    run: &[LineRef],
    all: &[LineRef],
    text: String,
    score: f64,
    prefix_ignored: Option<String>,
) -> Candidate {
    let first = &run[0];

    let mut block_ids: Vec<String> = Vec::new();
    for line in run {
        if block_ids.last().map(|id| id != &line.block_id).unwrap_or(true) {
            block_ids.push(line.block_id.clone());
        }
    }

    // The run covers whole blocks when, for every block it touches, it holds all of that
    // block's lines.
    let covers_whole_blocks = block_ids.iter().all(|bid| {
        let in_block = run.iter().filter(|l| &l.block_id == bid).count();
        let total = run
            .iter()
            .find(|l| &l.block_id == bid)
            .map(|l| l.block_line_count)
            .unwrap_or(0);
        in_block == total
    });

    let action = if !covers_whole_blocks {
        Action::SplitNeeded
    } else if block_ids.len() == 1 {
        Action::Retype
    } else {
        Action::MergeBlocks
    };

    // For a split, the agent needs to know what else is in the way.
    let sibling_line_ids = if action == Action::SplitNeeded {
        all.iter()
            .filter(|l| {
                block_ids.contains(&l.block_id)
                    && !run.iter().any(|r| r.line_id == l.line_id)
            })
            .map(|l| l.line_id.clone())
            .collect()
    } else {
        Vec::new()
    };

    let bbox = run.iter().skip(1).fold(first.bbox, |acc, l| {
        [
            acc[0].min(l.bbox[0]),
            acc[1].min(l.bbox[1]),
            acc[2].max(l.bbox[2]),
            acc[3].max(l.bbox[3]),
        ]
    });

    Candidate {
        carea_id: first.carea_id.clone(),
        block_ids,
        line_ids: run.iter().map(|l| l.line_id.clone()).collect(),
        text,
        score,
        prefix_ignored,
        action,
        sibling_line_ids,
        bbox,
    }
}

/// Sort, drop duplicates and overlaps, and keep the best few.
///
/// Ties break towards the shorter run and then towards the earlier one: if a single line
/// scores as well as that line plus the next, the single line is the heading.
fn finish(mut candidates: Vec<Candidate>, max_candidates: usize) -> Vec<Candidate> {
    candidates.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            // When the user has said the book prefixes its headings ("Chapter 4:"), a
            // run that includes that prefix is the heading, even though dropping the
            // prefix scores the same. The prefix line is part of what must be merged.
            .then(
                b.prefix_ignored
                    .is_some()
                    .cmp(&a.prefix_ignored.is_some()),
            )
            .then(a.line_ids.len().cmp(&b.line_ids.len()))
    });

    // Two windows that share a line are two readings of the same place on the page.
    // Keeping both would present the agent with a false choice, so only the best survives.
    let mut kept: Vec<Candidate> = Vec::new();
    for cand in candidates {
        let overlaps = kept.iter().any(|k| {
            k.line_ids
                .iter()
                .any(|id| cand.line_ids.contains(id))
        });
        if !overlaps {
            kept.push(cand);
        }
        if kept.len() >= max_candidates {
            break;
        }
    }
    kept
}

// ── VERDICT ──────────────────────────────────────────────────────────────────

/// A match is called unique only when it is both good and clearly better than the rest.
const UNIQUE_MIN_SCORE: f64 = 0.82;
/// How far ahead the best must be before the second stops being a real alternative.
const UNIQUE_MARGIN: f64 = 0.08;

/// What the ranked candidates add up to, and what the agent should do about it.
pub fn verdict(candidates: &[Candidate]) -> (&'static str, String) {
    let Some(best) = candidates.first() else {
        return (
            "none",
            "No run of lines on this page resembles that entry. The heading may be on a \
             neighbouring page (raise page_radius), the wording may differ from the table \
             of contents (lower min_score), or the heading may run over more lines than \
             max_lines allows. If none of those help, report the entry as unmatched."
                .to_string(),
        );
    };

    let second = candidates.get(1).map(|c| c.score).unwrap_or(0.0);
    if best.score >= UNIQUE_MIN_SCORE && best.score - second >= UNIQUE_MARGIN {
        let advice = match best.action {
            Action::SplitNeeded => format!(
                "One clear match, but it is only part of block {}. That block holds other \
                 lines too, so marking it would turn body text into a heading. \
                 mark_heading refuses this; report the entry as unmatched and say the \
                 heading needs splitting from its block by hand.",
                best.block_ids.join(", ")
            ),
            _ => format!(
                "One clear match. Pass block_ids {:?} to mark_heading with the level this \
                 entry has in the table of contents.",
                best.block_ids
            ),
        };
        return ("unique", advice);
    }

    (
        "ambiguous",
        "More than one run scores about the same, so this needs your judgement rather \
         than the top score. Crop the candidates with get_block_image and compare how \
         they are set: in most books the heading level is carried by the typeface, not by \
         size. Mark one only once you are sure."
            .to_string(),
    )
}
