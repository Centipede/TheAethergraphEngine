//! Turning a PDF's text layer into hOCR.
//!
//! A born-digital PDF already knows every character and where it sits, so there
//! is nothing to *recognise*. What is missing is structure: PDF has no notion of
//! a word, a line, a paragraph or a column — only glyphs at coordinates. This
//! module rebuilds that structure, which is the whole job.
//!
//! The input is already in scan-pixel space (see [`crate::pdf::pdfium::page_chars`]),
//! so nothing here deals with PDF points, the bottom-left origin or page
//! rotation. That keeps every function below testable on plain numbers, with no
//! `libpdfium` present.
//!
//! # Deliberate limits
//!
//! * Columns are found by looking for an empty vertical gutter in the *body*
//!   text. A table whose columns are separated by whitespace will therefore be
//!   split into careas, and a page whose only gutter is bridged by a full-width
//!   rule will not be split at all. Both are recoverable in Edit mode, and both
//!   are better than guessing harder.
//! * Tables and lists come through as ordinary paragraphs. That is a decision,
//!   not an omission.

use crate::hocr_parser::{
    DropCapInjection, HocrBbox, HocrBlock, HocrBlockHints, HocrBlockKind, HocrCarea, HocrLine,
    HocrPage, HocrWord,
};
use crate::pdf::PdfChar;

/// A character is a dropcap candidate once its font is this many times the
/// page's body size. Three-line dropcaps run around 3x; headings in a book are
/// rarely below 1.3x, so 1.8 separates the two without catching bold run-in
/// heads.
const DROPCAP_RATIO: f32 = 1.8;

/// Chars whose font exceeds this multiple of the body median are left out of
/// the gutter histogram, so a banner headline spanning both columns does not
/// hide the gutter underneath it.
const GUTTER_BODY_RATIO: f32 = 1.3;

/// A gutter must be at least this fraction of the page width to count. Narrower
/// gaps occur inside ordinary justified text.
const MIN_GUTTER_FRACTION: f32 = 0.025;

/// ...and each resulting column must hold at least this fraction of the page's
/// characters, so a marginal note or a page number is never promoted to a
/// column of its own.
const MIN_COLUMN_SHARE: f32 = 0.12;

/// Two characters belong to the same line when their baselines differ by less
/// than this multiple of the body font size.
const BASELINE_TOLERANCE: f32 = 0.35;

/// A horizontal gap wider than this multiple of the font size separates words,
/// as a backstop for PDFs that position words without emitting any space.
const WORD_GAP_RATIO: f32 = 0.28;

/// A vertical step larger than this multiple of the typical line advance starts
/// a new paragraph.
const BLOCK_GAP_RATIO: f32 = 1.45;

/// A line indented by more than this multiple of the font size past its block's
/// left edge starts a new paragraph.
const INDENT_RATIO: f32 = 0.9;

/// The page's crop and hinted regions, in scan pixels.
#[derive(Debug, Clone, Default)]
pub struct PageGeometry {
    pub width: i32,
    pub height: i32,
    /// What survives the crop, as `[left, top, right, bottom]`.
    pub keep: [i32; 4],
    /// Regions to discard entirely: every hint type, exactly as
    /// `apply_hints_to_image` whites them all out before Tesseract sees them.
    pub exclude: Vec<[i32; 4]>,
}

impl PageGeometry {
    /// A whole page with nothing cropped or hinted away.
    pub fn whole(width: u32, height: u32) -> Self {
        Self {
            width: width as i32,
            height: height as i32,
            keep: [0, 0, width as i32, height as i32],
            exclude: Vec::new(),
        }
    }

    fn admits(&self, c: &PdfChar) -> bool {
        let (cx, cy) = c.centre();
        if cx < self.keep[0] || cx > self.keep[2] || cy < self.keep[1] || cy > self.keep[3] {
            return false;
        }
        !self
            .exclude
            .iter()
            .any(|r| cx >= r[0] && cx <= r[2] && cy >= r[1] && cy <= r[3])
    }
}

#[derive(Debug, Clone, Default)]
pub struct BuildOpts {
    /// Drop oversized leading capitals instead of recording them as dropcaps.
    pub ignore_dropcaps: bool,
}

#[derive(Debug, Clone)]
pub struct BuildResult {
    pub page: HocrPage,
    /// Dropcaps found by their size, for the caller to feed to
    /// [`HocrPage::inject_dropcaps`] along with any the user hinted by hand.
    pub dropcaps: Vec<DropCapInjection>,
    /// How many characters were dropped by the crop or a hint.
    pub excluded: usize,
}

/// Build an hOCR page from harvested characters.
pub fn build(stem: &str, chars: &[PdfChar], geom: &PageGeometry, opts: &BuildOpts) -> BuildResult {
    let before = chars.len();
    let mut kept: Vec<PdfChar> = chars
        .iter()
        .filter(|c| !c.generated && geom.admits(c))
        .cloned()
        .collect();
    let excluded = before - kept.len();

    let body = body_font(&kept);

    // Dropcaps leave the body stream before anything is grouped: a three-line
    // capital sits on its own baseline, far from the text it belongs to, and
    // would otherwise become a line, and then a paragraph, of its own.
    let dropcaps = if body > 0.0 {
        take_dropcaps(&mut kept, body)
    } else {
        Vec::new()
    };

    let mut careas = Vec::new();
    for (ci, column) in split_columns(&kept, geom, body).into_iter().enumerate() {
        let lines = group_lines(&column, body);
        let blocks = group_blocks(lines, body);
        if blocks.is_empty() {
            continue;
        }

        let mut out_blocks = Vec::new();
        for (bi, block_lines) in blocks.into_iter().enumerate() {
            let mut out_lines = Vec::new();
            for (li, line) in block_lines.into_iter().enumerate() {
                if let Some(l) = emit_line(&line, ci, bi, li) {
                    out_lines.push(l);
                }
            }
            if out_lines.is_empty() {
                continue;
            }
            let bbox = union(out_lines.iter().map(|l| l.bbox));
            out_blocks.push(HocrBlock {
                level: "block".to_string(),
                id: format!("par_1_{}_{}", ci + 1, bi + 1),
                bbox,
                lang: None,
                hints: HocrBlockHints::default(),
                metrics: None,
                kind: HocrBlockKind::Paragraph,
                in_section_pf: None,
                lines: out_lines,
            });
        }

        if out_blocks.is_empty() {
            continue;
        }
        let bbox = union(out_blocks.iter().map(|b| b.bbox));
        careas.push(HocrCarea {
            level: "carea".to_string(),
            id: format!("block_1_{}", ci + 1),
            bbox,
            flow: None,
            layout: None,
            blocks: out_blocks,
            unknowns: Vec::new(),
        });
    }

    let page_bbox = if careas.is_empty() {
        HocrBbox([0, 0, geom.width, geom.height])
    } else {
        HocrBbox([0, 0, geom.width, geom.height])
    };

    BuildResult {
        page: HocrPage {
            level: "page".to_string(),
            page_id: stem.to_string(),
            bbox: page_bbox,
            careas,
            unknowns: Vec::new(),
        },
        dropcaps: if opts.ignore_dropcaps { Vec::new() } else { dropcaps },
        excluded,
    }
}

/// The page's body font size, as the median over visible characters.
///
/// A median rather than a mean, so a page with a big heading or a dropcap still
/// reports the size most of its text is set in.
fn body_font(chars: &[PdfChar]) -> f32 {
    let mut sizes: Vec<f32> = chars
        .iter()
        .filter(|c| !c.ch.is_whitespace())
        .map(|c| c.font_px)
        .collect();
    if sizes.is_empty() {
        return 0.0;
    }
    sizes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    sizes[sizes.len() / 2]
}

/// Pull oversized lone capitals out of the stream.
///
/// A dropcap is one big glyph standing next to small ones; a heading is a *run*
/// of big glyphs. Counting how many large characters sit together is what tells
/// the two apart, so a chapter title is left in the body stream to become an
/// ordinary block the user can retype.
fn take_dropcaps(chars: &mut Vec<PdfChar>, body: f32) -> Vec<DropCapInjection> {
    let threshold = body * DROPCAP_RATIO;

    let mut large: Vec<usize> = (0..chars.len())
        .filter(|&i| !chars[i].ch.is_whitespace() && chars[i].font_px >= threshold)
        .collect();
    if large.is_empty() {
        return Vec::new();
    }
    large.sort_by(|&a, &b| {
        let ca = &chars[a];
        let cb = &chars[b];
        ca.origin_y
            .partial_cmp(&cb.origin_y)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(ca.origin_x.partial_cmp(&cb.origin_x).unwrap_or(std::cmp::Ordering::Equal))
    });

    // Split the large characters into runs of neighbours.
    let mut runs: Vec<Vec<usize>> = Vec::new();
    for &i in &large {
        let c = &chars[i];
        let joins = runs.last().and_then(|r| r.last()).is_some_and(|&p| {
            let prev = &chars[p];
            (c.origin_y - prev.origin_y).abs() <= prev.font_px * 0.5
                && (c.bbox[0] - prev.bbox[2]) as f32 <= prev.font_px
        });
        if joins {
            runs.last_mut().unwrap().push(i);
        } else {
            runs.push(vec![i]);
        }
    }

    let lone: Vec<usize> = runs.into_iter().filter(|r| r.len() == 1).map(|r| r[0]).collect();
    if lone.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    // Remove from the back so the earlier indices stay valid.
    let mut sorted = lone.clone();
    sorted.sort_unstable();
    for &i in sorted.iter().rev() {
        let c = chars.remove(i);
        out.push(DropCapInjection {
            text: c.ch.to_string(),
            bbox: HocrBbox(c.bbox),
        });
    }
    out.reverse();
    out
}

/// Split characters into columns on an empty vertical gutter.
fn split_columns(chars: &[PdfChar], geom: &PageGeometry, body: f32) -> Vec<Vec<PdfChar>> {
    let all = || vec![chars.to_vec()];
    if chars.len() < 20 || body <= 0.0 || geom.width <= 0 {
        return all();
    }

    // Only body-sized text votes, so a spanning headline does not paper over
    // the gutter it crosses.
    let voters: Vec<&PdfChar> = chars
        .iter()
        .filter(|c| !c.ch.is_whitespace() && c.font_px <= body * GUTTER_BODY_RATIO)
        .collect();
    if voters.len() < 20 {
        return all();
    }

    let bucket = (body / 2.0).max(1.0);
    let n = (geom.width as f32 / bucket).ceil() as usize + 1;
    let mut covered = vec![false; n];
    for c in &voters {
        let lo = ((c.bbox[0] as f32 / bucket).floor() as usize).min(n - 1);
        let hi = ((c.bbox[2] as f32 / bucket).ceil() as usize).min(n - 1);
        for b in covered.iter_mut().take(hi + 1).skip(lo) {
            *b = true;
        }
    }

    let first = covered.iter().position(|&b| b);
    let last = covered.iter().rposition(|&b| b);
    let (Some(first), Some(last)) = (first, last) else {
        return all();
    };

    let min_gutter = (geom.width as f32 * MIN_GUTTER_FRACTION / bucket).ceil() as usize;
    let mut cuts: Vec<f32> = Vec::new();
    let mut run_start: Option<usize> = None;
    for i in first..=last {
        if covered[i] {
            if let Some(s) = run_start.take() {
                if i - s >= min_gutter.max(1) {
                    cuts.push((s + i) as f32 / 2.0 * bucket);
                }
            }
        } else if run_start.is_none() {
            run_start = Some(i);
        }
    }
    if cuts.is_empty() {
        return all();
    }

    let mut columns: Vec<Vec<PdfChar>> = vec![Vec::new(); cuts.len() + 1];
    for c in chars {
        let x = c.centre().0 as f32;
        let idx = cuts.iter().position(|&cut| x < cut).unwrap_or(cuts.len());
        columns[idx].push(c.clone());
    }

    // A "column" holding almost nothing is a marginal note, not a column.
    let floor = (chars.len() as f32 * MIN_COLUMN_SHARE) as usize;
    if columns.iter().any(|c| c.len() < floor) {
        return all();
    }
    columns.retain(|c| !c.is_empty());
    if columns.is_empty() { all() } else { columns }
}

/// Characters sharing a baseline, in reading order.
fn group_lines(chars: &[PdfChar], body: f32) -> Vec<Vec<PdfChar>> {
    let mut sorted: Vec<PdfChar> = chars.to_vec();
    sorted.sort_by(|a, b| {
        a.origin_y
            .partial_cmp(&b.origin_y)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.origin_x.partial_cmp(&b.origin_x).unwrap_or(std::cmp::Ordering::Equal))
    });

    let tol = (body * BASELINE_TOLERANCE).max(1.0);
    let mut lines: Vec<Vec<PdfChar>> = Vec::new();
    let mut current_baseline = f32::NAN;

    for c in sorted {
        if lines.is_empty() || (c.origin_y - current_baseline).abs() > tol {
            current_baseline = c.origin_y;
            lines.push(vec![c]);
        } else {
            lines.last_mut().unwrap().push(c);
        }
    }

    for line in &mut lines {
        line.sort_by(|a, b| {
            a.origin_x.partial_cmp(&b.origin_x).unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    lines
}

/// Lines grouped into paragraphs, on vertical gaps and indentation.
fn group_blocks(lines: Vec<Vec<PdfChar>>, body: f32) -> Vec<Vec<Vec<PdfChar>>> {
    if lines.is_empty() {
        return Vec::new();
    }

    // The typical line advance, as the median step between baselines.
    let mut advances: Vec<f32> = lines
        .windows(2)
        .filter_map(|w| {
            let a = w[0].first()?.origin_y;
            let b = w[1].first()?.origin_y;
            Some(b - a)
        })
        .filter(|d| *d > 0.0)
        .collect();
    advances.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    // The lower quartile, not the median: paragraph gaps are themselves in this
    // sample, and on a short block they can outvote the ordinary leading. Three
    // lines split into two paragraphs give advances [24, 96], whose median is
    // 96 — which would make the paragraph break look normal and swallow it.
    // Normal advances always outnumber gaps, so a low percentile lands on one.
    let advance = advances
        .get(advances.len() / 4)
        .copied()
        .unwrap_or(body * 1.2)
        .max(1.0);

    let mut blocks: Vec<Vec<Vec<PdfChar>>> = Vec::new();
    let mut block_left = f32::NAN;

    for (i, line) in lines.into_iter().enumerate() {
        let left = line.first().map(|c| c.bbox[0] as f32).unwrap_or(0.0);
        let baseline = line.first().map(|c| c.origin_y).unwrap_or(0.0);

        let starts_block = if i == 0 || blocks.is_empty() {
            true
        } else {
            let prev_baseline = blocks
                .last()
                .and_then(|b| b.last())
                .and_then(|l| l.first())
                .map(|c| c.origin_y)
                .unwrap_or(baseline);
            let gap = baseline - prev_baseline;
            gap > advance * BLOCK_GAP_RATIO || left > block_left + body * INDENT_RATIO
        };

        if starts_block {
            block_left = left;
            blocks.push(vec![line]);
        } else {
            // A paragraph's left edge is its narrowest line: the first line may
            // be indented, so track the minimum rather than the first.
            block_left = block_left.min(left);
            blocks.last_mut().unwrap().push(line);
        }
    }

    blocks
}

/// One line of characters as an [`HocrLine`], words split on spaces and gaps.
fn emit_line(chars: &[PdfChar], ci: usize, bi: usize, li: usize) -> Option<HocrLine> {
    let mut words: Vec<Vec<&PdfChar>> = Vec::new();
    let mut prev: Option<&PdfChar> = None;

    for c in chars {
        if c.ch.is_whitespace() {
            prev = None;
            continue;
        }
        let split = match prev {
            None => true,
            Some(p) => (c.bbox[0] - p.bbox[2]) as f32 > p.font_px * WORD_GAP_RATIO,
        };
        if split {
            words.push(vec![c]);
        } else {
            words.last_mut().unwrap().push(c);
        }
        prev = Some(c);
    }

    let mut out_words = Vec::new();
    for (wi, w) in words.iter().enumerate() {
        let text: String = w.iter().map(|c| c.ch).collect();
        if text.trim().is_empty() {
            continue;
        }
        out_words.push(HocrWord {
            level: "word".to_string(),
            id: format!("word_1_{}_{}_{}_{}", ci + 1, bi + 1, li + 1, wi + 1),
            bbox: union(w.iter().map(|c| HocrBbox(c.bbox))),
            lang: None,
            text,
            // The characters came from the file, they were not recognised, so
            // there is no uncertainty to record.
            wconf: 100,
            dropcap: None,
        });
    }
    if out_words.is_empty() {
        return None;
    }

    let bbox = union(out_words.iter().map(|w| w.bbox));
    let baseline = chars.first().map(|c| c.origin_y).unwrap_or(0.0);
    let size = {
        let mut s: Vec<f32> = chars.iter().filter(|c| !c.ch.is_whitespace()).map(|c| c.font_px).collect();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        s.get(s.len() / 2).copied().unwrap_or(0.0)
    };

    Some(HocrLine {
        level: "line".to_string(),
        id: format!("line_1_{}_{}_{}", ci + 1, bi + 1, li + 1),
        bbox,
        lang: None,
        words: out_words,
        // hOCR records the baseline as slope plus an offset from the box
        // bottom. The text is horizontal by construction, so the slope is zero.
        baseline: Some((0.0, baseline - bbox.bottom() as f32)),
        x_size: Some(size),
        x_descenders: None,
        x_ascenders: None,
    })
}

fn union<I: Iterator<Item = HocrBbox>>(boxes: I) -> HocrBbox {
    let mut out: Option<HocrBbox> = None;
    for b in boxes {
        out = Some(match out {
            None => b,
            Some(a) => HocrBbox([
                a.left().min(b.left()),
                a.top().min(b.top()),
                a.right().max(b.right()),
                a.bottom().max(b.bottom()),
            ]),
        });
    }
    out.unwrap_or(HocrBbox([0, 0, 0, 0]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A character `ch` of `size` px whose baseline origin is at `(x, y)`.
    /// Width is approximated at half the font size, which is close enough for
    /// grouping and keeps the tests readable.
    fn ch(c: char, x: f32, y: f32, size: f32) -> PdfChar {
        let w = size * 0.5;
        PdfChar {
            ch: c,
            bbox: [x as i32, (y - size * 0.7) as i32, (x + w) as i32, (y + size * 0.2) as i32],
            origin_x: x,
            origin_y: y,
            font_px: size,
            generated: false,
            invisible: false,
        }
    }

    /// Lay `text` out on one baseline at `size` px, advancing by the glyph
    /// width. Spaces become real space characters.
    fn line(text: &str, x0: f32, y: f32, size: f32) -> Vec<PdfChar> {
        let mut out = Vec::new();
        let mut x = x0;
        for c in text.chars() {
            out.push(ch(c, x, y, size));
            x += size * 0.55;
        }
        out
    }

    fn geom() -> PageGeometry {
        PageGeometry::whole(1000, 1400)
    }

    fn build_default(chars: &[PdfChar]) -> BuildResult {
        build("side-001", chars, &geom(), &BuildOpts::default())
    }

    fn texts(page: &HocrPage) -> Vec<Vec<String>> {
        page.careas
            .iter()
            .flat_map(|c| c.blocks.iter())
            .map(|b| {
                b.lines
                    .iter()
                    .map(|l| l.words.iter().map(|w| w.text.clone()).collect::<Vec<_>>().join(" "))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn words_split_on_spaces() {
        let r = build_default(&line("one two", 100.0, 200.0, 20.0));
        let words: Vec<String> = r.page.careas[0].blocks[0].lines[0]
            .words
            .iter()
            .map(|w| w.text.clone())
            .collect();
        assert_eq!(words, vec!["one", "two"]);
    }

    #[test]
    fn words_split_on_a_wide_gap_with_no_space_character() {
        // Some PDFs position each word and emit no space at all.
        let mut chars = line("one", 100.0, 200.0, 20.0);
        chars.extend(line("two", 400.0, 200.0, 20.0));
        let r = build_default(&chars);
        let words: Vec<String> = r.page.careas[0].blocks[0].lines[0]
            .words
            .iter()
            .map(|w| w.text.clone())
            .collect();
        assert_eq!(words, vec!["one", "two"]);
    }

    #[test]
    fn generated_spaces_separate_words_without_being_emitted() {
        let mut chars = line("one", 100.0, 200.0, 20.0);
        let mut gap = ch(' ', 134.0, 200.0, 20.0);
        gap.generated = true;
        chars.push(gap);
        chars.extend(line("two", 145.0, 200.0, 20.0));

        let r = build_default(&chars);
        let line0 = &r.page.careas[0].blocks[0].lines[0];
        assert_eq!(line0.words.len(), 2);
        assert!(line0.words.iter().all(|w| !w.text.contains(' ')));
    }

    #[test]
    fn separate_baselines_become_separate_lines() {
        let mut chars = line("first line", 100.0, 200.0, 20.0);
        chars.extend(line("second line", 100.0, 224.0, 20.0));
        let r = build_default(&chars);
        assert_eq!(r.page.careas[0].blocks[0].lines.len(), 2);
    }

    #[test]
    fn a_wide_vertical_gap_starts_a_new_paragraph() {
        let mut chars = line("first para line one", 100.0, 200.0, 20.0);
        chars.extend(line("first para line two", 100.0, 224.0, 20.0));
        // Three line-heights down: a paragraph break.
        chars.extend(line("second para here", 100.0, 320.0, 20.0));

        let r = build_default(&chars);
        let blocks = texts(&r.page);
        assert_eq!(blocks.len(), 2, "got {blocks:?}");
        assert_eq!(blocks[0].len(), 2);
        assert_eq!(blocks[1].len(), 1);
    }

    #[test]
    fn an_indented_line_starts_a_new_paragraph() {
        let mut chars = line("flush left line one", 100.0, 200.0, 20.0);
        chars.extend(line("flush left line two", 100.0, 224.0, 20.0));
        // Normal advance, but indented: the classic paragraph opening.
        chars.extend(line("indented opener here", 140.0, 248.0, 20.0));

        let r = build_default(&chars);
        assert_eq!(texts(&r.page).len(), 2);
    }

    #[test]
    fn a_central_gutter_splits_into_two_careas() {
        let mut chars = Vec::new();
        for i in 0..6 {
            let y = 200.0 + i as f32 * 24.0;
            chars.extend(line("left column text", 100.0, y, 20.0));
            chars.extend(line("right column text", 560.0, y, 20.0));
        }
        let r = build_default(&chars);
        assert_eq!(r.page.careas.len(), 2, "expected two columns");

        // Reading order must not interleave the columns.
        let first: String = r.page.careas[0].blocks[0].lines[0]
            .words
            .iter()
            .map(|w| w.text.clone())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(first, "left column text");
    }

    #[test]
    fn a_single_column_page_is_not_split() {
        let mut chars = Vec::new();
        for i in 0..8 {
            chars.extend(line("an ordinary single column of body text", 100.0, 200.0 + i as f32 * 24.0, 20.0));
        }
        let r = build_default(&chars);
        assert_eq!(r.page.careas.len(), 1);
    }

    #[test]
    fn a_spanning_headline_does_not_hide_the_gutter() {
        let mut chars = Vec::new();
        // A banner headline crossing the whole width, at 2.5x body size.
        chars.extend(line("BANNER HEADLINE ACROSS", 100.0, 150.0, 50.0));
        for i in 0..6 {
            let y = 260.0 + i as f32 * 24.0;
            chars.extend(line("left column text", 100.0, y, 20.0));
            chars.extend(line("right column text", 560.0, y, 20.0));
        }
        let r = build_default(&chars);
        assert_eq!(r.page.careas.len(), 2, "the headline should not mask the gutter");
    }

    #[test]
    fn a_page_number_is_not_promoted_to_a_column() {
        let mut chars = Vec::new();
        for i in 0..8 {
            chars.extend(line("an ordinary single column of body text", 100.0, 200.0 + i as f32 * 24.0, 20.0));
        }
        // A lone folio out in the margin.
        chars.extend(line("42", 900.0, 1300.0, 20.0));
        let r = build_default(&chars);
        assert_eq!(r.page.careas.len(), 1, "a folio is not a column");
    }

    #[test]
    fn a_lone_oversized_capital_is_taken_as_a_dropcap() {
        let mut chars = vec![ch('W', 100.0, 260.0, 60.0)];
        chars.extend(line("hen the morning came", 170.0, 215.0, 20.0));
        chars.extend(line("under a white mist of", 170.0, 239.0, 20.0));

        let r = build_default(&chars);
        assert_eq!(r.dropcaps.len(), 1);
        assert_eq!(r.dropcaps[0].text, "W");
        // ...and it is gone from the body text.
        let joined = texts(&r.page).concat().join(" ");
        assert!(joined.starts_with("hen"), "got {joined:?}");
    }

    #[test]
    fn a_run_of_large_characters_is_a_heading_not_a_dropcap() {
        let mut chars = line("CHAPTER ONE", 100.0, 200.0, 50.0);
        chars.extend(line("and the body text follows here", 100.0, 300.0, 20.0));
        chars.extend(line("over several ordinary lines", 100.0, 324.0, 20.0));

        let r = build_default(&chars);
        assert!(r.dropcaps.is_empty(), "a heading is not a dropcap");
        let joined = texts(&r.page).concat().join(" ");
        assert!(joined.contains("CHAPTER ONE"), "the heading must survive: {joined:?}");
    }

    #[test]
    fn ignoring_dropcaps_drops_them_entirely() {
        let mut chars = vec![ch('W', 100.0, 260.0, 60.0)];
        chars.extend(line("hen the morning came", 170.0, 215.0, 20.0));

        let r = build("side-001", &chars, &geom(), &BuildOpts { ignore_dropcaps: true });
        assert!(r.dropcaps.is_empty());
        let joined = texts(&r.page).concat().join(" ");
        assert!(!joined.contains('W'), "got {joined:?}");
    }

    #[test]
    fn characters_inside_a_hint_are_dropped() {
        let mut chars = line("keep this text", 100.0, 200.0, 20.0);
        chars.extend(line("drop this text", 100.0, 600.0, 20.0));

        let mut g = geom();
        g.exclude.push([50, 550, 500, 650]);
        let r = build("side-001", &chars, &g, &BuildOpts::default());

        let joined = texts(&r.page).concat().join(" ");
        assert!(joined.contains("keep this text"));
        assert!(!joined.contains("drop"), "got {joined:?}");
        assert!(r.excluded > 0);
    }

    #[test]
    fn characters_outside_the_crop_are_dropped() {
        let mut chars = line("inside the crop", 300.0, 400.0, 20.0);
        chars.extend(line("out in the margin", 300.0, 60.0, 20.0));

        let mut g = geom();
        g.keep = [200, 200, 800, 1200];
        let r = build("side-001", &chars, &g, &BuildOpts::default());

        let joined = texts(&r.page).concat().join(" ");
        assert!(joined.contains("inside the crop"));
        assert!(!joined.contains("margin"), "got {joined:?}");
    }

    #[test]
    fn an_empty_page_yields_an_empty_hocr_page() {
        let r = build_default(&[]);
        assert!(r.page.careas.is_empty());
        assert_eq!(r.page.page_id, "side-001");
    }

    #[test]
    fn words_carry_full_confidence_and_tesseract_shaped_ids() {
        let r = build_default(&line("one two", 100.0, 200.0, 20.0));
        let w = &r.page.careas[0].blocks[0].lines[0].words[0];
        assert_eq!(w.wconf, 100);
        assert!(w.id.starts_with("word_1_"), "got {}", w.id);
        assert!(r.page.careas[0].id.starts_with("block_1_"));
        assert!(r.page.careas[0].blocks[0].id.starts_with("par_1_"));
        assert!(r.page.careas[0].blocks[0].lines[0].id.starts_with("line_1_"));
    }

    #[test]
    fn bboxes_nest_from_word_up_to_carea() {
        let mut chars = line("first line here", 100.0, 200.0, 20.0);
        chars.extend(line("second line here", 100.0, 224.0, 20.0));
        let r = build_default(&chars);

        let carea = &r.page.careas[0];
        for block in &carea.blocks {
            assert!(block.bbox.left() >= carea.bbox.left());
            assert!(block.bbox.right() <= carea.bbox.right());
            for l in &block.lines {
                assert!(l.bbox.top() >= block.bbox.top());
                assert!(l.bbox.bottom() <= block.bbox.bottom());
                for w in &l.words {
                    assert!(w.bbox.left() >= l.bbox.left());
                    assert!(w.bbox.right() <= l.bbox.right());
                }
            }
        }
    }

    #[test]
    fn the_baseline_offset_is_measured_from_the_box_bottom() {
        let r = build_default(&line("text", 100.0, 200.0, 20.0));
        let l = &r.page.careas[0].blocks[0].lines[0];
        let (slope, offset) = l.baseline.unwrap();
        assert_eq!(slope, 0.0);
        // Descenders put the box bottom below the baseline, so the offset is
        // negative, as in Tesseract's own output.
        assert!(offset <= 0.0, "got {offset}");
        assert!((200.0 - (l.bbox.bottom() as f32 + offset)).abs() < 0.001);
    }
}
