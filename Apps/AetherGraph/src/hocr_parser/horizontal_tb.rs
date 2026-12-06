//! Grouping boxes into the columns of a page, for a caller that has to decide which of
//! them belong together.
//!
//! The name records the assumption the whole module is built on: text flows top to bottom
//! in horizontal lines — CSS `writing-mode: horizontal-tb`, which covers left-to-right
//! and right-to-left alike, since both set horizontal lines that stack downwards. A
//! vertically-set book would need the mirrored module, and naming this one after the mode
//! rather than after "columns" is what leaves room for that without renaming anything.
//!
//! Three things shaped the algorithm, all learned from the scans in this repository:
//!
//! 1. **Single-linkage on horizontal overlap alone does not work.** On the three-column
//!    contents page `other-project/prolog-5`, `block_1_3` is a heading spanning the first
//!    two columns (x 96–1291, across columns at 95–790 and 800–1386). Linked naively, it
//!    chains those two columns into one. Nor does a page-fraction test catch it: it is
//!    63% of the page's span, well under anything one would call page-wide.
//! 2. **So the ordinary boxes vote, and the wide ones are placed afterwards** — the
//!    approach [`crate::pdf::hocr::split_columns`] already takes for PDF column
//!    detection, where only body-sized characters vote for a gutter. A box wider than
//!    `span_ratio` times the median is held back, the rest are clustered, and it then
//!    joins the one column it covers or, if it covers two, becomes a *band*.
//! 3. **A cluster is not necessarily mergeable.** On that same page the spanning heading
//!    sits *between* the first column's careas in document order, so the column cannot be
//!    merged in one operation. That is not a defect in the clustering: a column
//!    interrupted by a page-wide heading genuinely is two areas in reading order. Each
//!    cluster therefore reports whether it is contiguous and what is in the way.
//!
//! Thresholds were swept over all 24 multi-carea pages in the repository's two sample
//! projects. The results are identical for `min_x_overlap` anywhere in 0.4–0.6 and for
//! `span_ratio` in 1.4–1.6; at 2.0 five bands are absorbed into columns. The defaults sit
//! in the middle of the stable range.
//!
//! The input is `(id, bbox)` pairs, so this serves careas, blocks, lines or words. It
//! knows nothing of typography: a body leading can be passed in to express gaps as a
//! multiple of it, and that is the only thing here that is not pure geometry.

use crate::hocr_parser::{HocrBbox, HocrPage};

/// What kind of area a cluster turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HorizontalTbKind {
    /// An ordinary column of the page.
    Column,
    /// Boxes that span more than one column: a running head, a page-wide heading, a
    /// footer. Collected together so that one of them crossing the page cannot chain
    /// every column into a single cluster.
    Band,
    /// A column too thin to be one: a folio number out in the margin, or a sliver of
    /// scanning edge the recogniser mistook for text.
    Narrow,
}

impl HorizontalTbKind {
    pub fn name(self) -> &'static str {
        match self {
            HorizontalTbKind::Column => "column",
            HorizontalTbKind::Band => "band",
            HorizontalTbKind::Narrow => "narrow",
        }
    }
}

/// How the clustering is tuned. See the module doc for where the defaults come from.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct HorizontalTbOptions {
    /// A box wider than this many times the median width does not vote for a column; it
    /// is placed afterwards and may turn out to be a band.
    pub span_ratio: f32,
    /// Two voters join the same cluster when their horizontal overlap is at least this
    /// fraction of the *narrower* one's width.
    ///
    /// Normalising by the narrower one is deliberate: a short first or last paragraph
    /// sits inside its column and must join it, which a symmetric measure would push
    /// out. Once the wide boxes are held back, all this threshold has to survive is a
    /// carea whose box bleeds a few percent into the gutter.
    pub min_x_overlap: f32,
    /// A held-back box belongs to a column when it covers at least this fraction of it.
    /// Covering two or more makes it a band.
    pub band_x_overlap: f32,
    /// A cluster whose horizontal extent is under this fraction of the whole span is
    /// reported as [`HorizontalTbKind::Narrow`] rather than as a column.
    pub narrow_ratio: f32,
}

impl Default for HorizontalTbOptions {
    fn default() -> Self {
        Self {
            span_ratio: 1.6,
            min_x_overlap: 0.5,
            // Borrowed from MIN_COLUMN_SHARE in crate::pdf::hocr, which draws the same
            // line for the same reason: across the sample projects every sliver is at
            // most 4% of the span and every real column at least 25%.
            band_x_overlap: 0.5,
            narrow_ratio: 0.12,
        }
    }
}

/// The geometry between two boxes that sit one above the other in a cluster.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct HorizontalTbGap {
    /// Vertical distance in pixels, from the bottom of the upper box to the top of the
    /// lower one. Negative when the two overlap vertically.
    pub gap_px: i32,
    /// `gap_px` as a multiple of the body leading, when one was supplied.
    pub gap_leading: Option<f32>,
    /// Horizontal overlap as a fraction of the narrower box's width: 1.0 for one box
    /// directly above the other, 0.0 for boxes side by side.
    pub x_overlap: f32,
    /// Difference in left edge. Near zero means the two line up on the left, which is
    /// strong evidence of one column: columns are set to a measure, and separate areas
    /// rarely agree by accident.
    pub left_delta: i32,
    /// Difference in right edge.
    pub right_delta: i32,
}

/// One group of boxes that share horizontal space.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct HorizontalTbCluster {
    /// `bands`, or `cluster1`, `cluster2`, … in the order returned.
    pub label: String,
    /// The whole cluster on one line, for a reader who wants the shape before the
    /// numbers. Derived from the fields below; nothing should parse it.
    pub summary: String,
    pub kind: HorizontalTbKind,
    /// The members' ids, top to bottom.
    pub ids: Vec<String>,
    /// Union of the members' boxes.
    pub bbox: HocrBbox,
    /// Whether the members occupy an unbroken run of the input order. Since the input is
    /// in document order, this is what decides whether they can be merged.
    pub contiguous: bool,
    /// The ids that sit between the members in the input order. Empty when contiguous.
    pub between: Vec<String>,
    /// One per consecutive pair: `gaps[i]` lies between `ids[i]` and `ids[i + 1]`.
    pub gaps: Vec<HorizontalTbGap>,
}

/// Every carea's id and box, in document order: the input [`cluster`] wants.
pub fn carea_items(page: &HocrPage) -> Vec<(&str, HocrBbox)> {
    page.careas
        .iter()
        .map(|c| (c.id.as_str(), c.bbox))
        .collect()
}

/// Group boxes into the page's columns, with the vertical gaps inside each.
///
/// `items` **must** be in document order. `contiguous` and `between` are defined against
/// the input's own positions, so a caller that sorted the input first would get
/// confident nonsense out of them.
///
/// `body_leading` is only used to express gaps as a multiple of it; pass `None` and the
/// gaps are reported in pixels alone.
pub fn cluster(
    items: &[(&str, HocrBbox)],
    body_leading: Option<f32>,
    opts: &HorizontalTbOptions,
) -> Vec<HorizontalTbCluster> {
    if items.is_empty() {
        return vec![];
    }

    let widths: Vec<i32> = items.iter().map(|(_, b)| b.width()).collect();
    let median_width = median(&widths);
    let span_left = items.iter().map(|(_, b)| b.left()).min().unwrap_or(0);
    let span_right = items.iter().map(|(_, b)| b.right()).max().unwrap_or(0);
    let span = (span_right - span_left).max(1);

    // A median of zero means every box is degenerate; let everything vote rather than
    // holding all of it back.
    let voter_limit = opts.span_ratio * median_width as f32;
    let (voters, held_back): (Vec<usize>, Vec<usize>) = (0..items.len())
        .partition(|&i| median_width == 0 || widths[i] as f32 <= voter_limit);

    let mut groups = link(items, &voters, opts.min_x_overlap);
    let mut bands: Vec<usize> = Vec::new();

    for i in held_back {
        let bbox = items[i].1;
        let covered: Vec<usize> = groups
            .iter()
            .enumerate()
            .filter(|(_, g)| covers(bbox, x_range(items, g), opts.band_x_overlap))
            .map(|(gi, _)| gi)
            .collect();

        match covered.len() {
            // Covers no column: either there are none, or this box sits apart from all
            // of them. Either way it is an area of its own, not a band -- a band is a
            // box that spans columns, and this one spans nothing.
            0 => groups.push(vec![i]),
            1 => groups[covered[0]].push(i),
            // Spans two columns or more, which is exactly what a band is.
            _ => bands.push(i),
        }
    }

    // Columns left to right, each cluster's members top to bottom. Ties fall back to the
    // input position, so the output is fully determined by the input.
    groups.sort_by_key(|g| {
        let (left, _) = x_range(items, g);
        let top = g.iter().map(|&i| items[i].1.top()).min().unwrap_or(0);
        (left, top, g.iter().copied().min().unwrap_or(0))
    });

    let mut out: Vec<HorizontalTbCluster> = Vec::new();

    // Bands first: a band is usually the reason a column below it comes back in two
    // runs, so meeting it before the columns explains what follows.
    if !bands.is_empty() {
        out.push(build(items, &bands, HorizontalTbKind::Band, body_leading));
    }
    for g in &groups {
        let (left, right) = x_range(items, g);
        let kind = if ((right - left) as f32) < opts.narrow_ratio * span as f32 {
            HorizontalTbKind::Narrow
        } else {
            HorizontalTbKind::Column
        };
        out.push(build(items, g, kind, body_leading));
    }

    let mut n = 0;
    for c in &mut out {
        c.label = if c.kind == HorizontalTbKind::Band {
            "bands".to_string()
        } else {
            n += 1;
            format!("cluster{n}")
        };
        c.summary = summarise(&c.label, &c.ids, &c.gaps, c.contiguous);
    }

    out
}

// ── INTERNALS ────────────────────────────────────────────────────────────────

/// Single-linkage over the voters by horizontal overlap. O(n²) on purpose: n is tens of
/// boxes, and a union-find here would buy nothing and read worse.
fn link(items: &[(&str, HocrBbox)], voters: &[usize], min_overlap: f32) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut placed: Vec<bool> = vec![false; voters.len()];

    for start in 0..voters.len() {
        if placed[start] {
            continue;
        }
        let mut group = vec![voters[start]];
        placed[start] = true;
        let mut frontier = vec![voters[start]];

        while let Some(current) = frontier.pop() {
            for (k, &candidate) in voters.iter().enumerate() {
                if placed[k] {
                    continue;
                }
                if overlap_ratio(items[current].1, items[candidate].1) >= min_overlap {
                    placed[k] = true;
                    group.push(candidate);
                    frontier.push(candidate);
                }
            }
        }
        groups.push(group);
    }
    groups
}

/// Horizontal overlap as a fraction of the narrower box's width.
///
/// A zero-width box gives 0.0 rather than a NaN. That is reachable: a carea whose blocks
/// were all removed keeps `HocrBbox::empty()`, and such a box should cluster alone rather
/// than poison every comparison it takes part in.
fn overlap_ratio(a: HocrBbox, b: HocrBbox) -> f32 {
    let narrower = std::cmp::min(a.width(), b.width());
    if narrower <= 0 {
        return 0.0;
    }
    a.x_overlap(b) as f32 / narrower as f32
}

/// Does `bbox` cover at least `ratio` of the column spanning `left..right`?
fn covers(bbox: HocrBbox, (left, right): (i32, i32), ratio: f32) -> bool {
    let overlap = (std::cmp::min(bbox.right(), right) - std::cmp::max(bbox.left(), left)).max(0);
    let narrower = std::cmp::min(bbox.width(), right - left);
    if narrower <= 0 {
        return false;
    }
    overlap as f32 / narrower as f32 >= ratio
}

fn x_range(items: &[(&str, HocrBbox)], group: &[usize]) -> (i32, i32) {
    let left = group.iter().map(|&i| items[i].1.left()).min().unwrap_or(0);
    let right = group.iter().map(|&i| items[i].1.right()).max().unwrap_or(0);
    (left, right)
}

fn build(
    items: &[(&str, HocrBbox)],
    group: &[usize],
    kind: HorizontalTbKind,
    body_leading: Option<f32>,
) -> HorizontalTbCluster {
    let mut members: Vec<usize> = group.to_vec();
    members.sort_by_key(|&i| (items[i].1.top(), items[i].1.left(), i));

    let gaps = members
        .windows(2)
        .map(|w| {
            let (above, below) = (items[w[0]].1, items[w[1]].1);
            let gap_px = above.y_gap_to(below);
            HorizontalTbGap {
                gap_px,
                gap_leading: body_leading
                    .filter(|l| *l > 0.0)
                    .map(|l| round2(gap_px as f32 / l)),
                x_overlap: round2(overlap_ratio(above, below)),
                left_delta: below.left() - above.left(),
                right_delta: below.right() - above.right(),
            }
        })
        .collect();

    let mut positions: Vec<usize> = members.clone();
    positions.sort_unstable();
    let first = positions[0];
    let last = positions[positions.len() - 1];
    let between: Vec<String> = (first..=last)
        .filter(|i| !positions.contains(i))
        .map(|i| items[i].0.to_string())
        .collect();

    HorizontalTbCluster {
        // Filled in by the caller, which is the only place that knows the output order.
        label: String::new(),
        summary: String::new(),
        kind,
        ids: members.iter().map(|&i| items[i].0.to_string()).collect(),
        bbox: HocrBbox::union_all(
            &members.iter().map(|&i| items[i].1).collect::<Vec<HocrBbox>>(),
        )
        .unwrap_or_else(HocrBbox::empty),
        contiguous: between.is_empty(),
        between,
        gaps,
    }
}

/// `cluster1: block_1_1 <1.2x> block_1_3 <1.1x> block_1_6`
///
/// The figure between two ids is the vertical gap as a multiple of the body leading,
/// because that is the unit the decision actually turns on — a gap of one line means one
/// column that the recogniser cut in two, eight lines means two areas. Where no leading
/// was supplied the figure is in pixels and says so, rather than quietly changing units.
fn summarise(label: &str, ids: &[String], gaps: &[HorizontalTbGap], contiguous: bool) -> String {
    let mut line = format!("{label}:");
    for (i, id) in ids.iter().enumerate() {
        if i > 0 {
            line.push_str(&format!(" <{}>", render_gap(&gaps[i - 1])));
        }
        line.push(' ');
        line.push_str(id);
    }
    if !contiguous {
        line.push_str("  (not contiguous)");
    }
    line
}

fn render_gap(gap: &HorizontalTbGap) -> String {
    match gap.gap_leading {
        Some(rel) if gap.gap_px < 0 => format!("overlap-{:.1}x", rel.abs()),
        Some(rel) => format!("{rel:.1}x"),
        None if gap.gap_px < 0 => format!("overlap-{}px", gap.gap_px.abs()),
        None => format!("{}px", gap.gap_px),
    }
}

fn median(values: &[i32]) -> i32 {
    if values.is_empty() {
        return 0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    sorted[sorted.len() / 2]
}

fn round2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}
