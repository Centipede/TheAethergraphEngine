//! Tests for [`crate::hocr_parser::horizontal_tb`].
//!
//! Built from `(id, bbox)` tuples rather than hOCR fixtures, because that is literally
//! the function's input. The last test in the file is the one that matters most: the real
//! carea boxes of a three-column contents page out of the sample projects, which is where
//! every threshold in the module came from.

use crate::hocr_parser::HocrBbox;
use crate::hocr_parser::horizontal_tb::{
    HorizontalTbCluster, HorizontalTbKind, HorizontalTbOptions, cluster,
};

/// `(id, left, top, right, bottom)` in the order a page would hand them over.
fn boxes(rows: &[(&'static str, i32, i32, i32, i32)]) -> Vec<(&'static str, HocrBbox)> {
    rows.iter()
        .map(|(id, l, t, r, b)| (*id, HocrBbox::new(*l, *t, *r, *b)))
        .collect()
}

fn summaries(clusters: &[HorizontalTbCluster]) -> Vec<&str> {
    clusters.iter().map(|c| c.summary.as_str()).collect()
}

fn kinds(clusters: &[HorizontalTbCluster]) -> Vec<&'static str> {
    clusters.iter().map(|c| c.kind.name()).collect()
}

/// A plain two-column page: three careas down the left, two down the right.
fn two_columns() -> Vec<(&'static str, HocrBbox)> {
    boxes(&[
        ("l1", 100, 200, 900, 500),
        ("l2", 100, 560, 900, 800),
        ("l3", 100, 860, 900, 1200),
        ("r1", 1100, 200, 1900, 700),
        ("r2", 1100, 760, 1900, 1200),
    ])
}

// ── CLUSTERING ───────────────────────────────────────────────────────────────

#[test]
fn two_columns_come_back_as_two_clusters_ordered_left_to_right() {
    let items = two_columns();
    let out = cluster(&items, None, &HorizontalTbOptions::default());

    assert_eq!(out.len(), 2);
    assert_eq!(kinds(&out), vec!["column", "column"]);
    assert_eq!(out[0].ids, vec!["l1", "l2", "l3"]);
    assert_eq!(out[1].ids, vec!["r1", "r2"]);
    assert_eq!(out[0].label, "cluster1");
    assert_eq!(out[1].label, "cluster2");
}

#[test]
fn a_column_cut_into_three_careas_reports_the_gap_between_each() {
    let items = two_columns();
    let out = cluster(&items, Some(50.0), &HorizontalTbOptions::default());

    // 560 - 500 = 60, and 860 - 800 = 60; against a 50px leading that is 1.2 of a line.
    assert_eq!(
        summaries(&out)[0],
        "cluster1: l1 <1.2x> l2 <1.2x> l3"
    );
    assert_eq!(out[0].gaps.len(), 2);
    assert_eq!(out[0].gaps[0].gap_px, 60);
    assert_eq!(out[0].gaps[0].gap_leading, Some(1.2));
    // Flush left and right, which is the other half of the "one column" evidence.
    assert_eq!(out[0].gaps[0].left_delta, 0);
    assert_eq!(out[0].gaps[0].right_delta, 0);
    assert_eq!(out[0].gaps[0].x_overlap, 1.0);
}

#[test]
fn a_page_wide_band_does_not_chain_the_columns_together() {
    // The heading spans both columns. Linked naively it would make the page one cluster.
    let mut items = two_columns();
    items.insert(3, ("band", HocrBbox::new(100, 1260, 1900, 1340)));

    let out = cluster(&items, None, &HorizontalTbOptions::default());

    assert_eq!(kinds(&out), vec!["band", "column", "column"]);
    assert_eq!(out[0].ids, vec!["band"]);
    assert_eq!(out[0].label, "bands");
    assert_eq!(out[1].ids, vec!["l1", "l2", "l3"]);
    assert_eq!(out[2].ids, vec!["r1", "r2"]);
}

#[test]
fn a_single_column_page_has_no_band_even_though_one_box_is_much_the_widest() {
    // With one column there is nothing to keep apart, so the wide box simply joins it.
    let items = boxes(&[
        ("wide", 100, 200, 1900, 600),
        ("a", 700, 700, 1300, 900),
        ("b", 700, 960, 1300, 1200),
    ]);
    let out = cluster(&items, None, &HorizontalTbOptions::default());

    assert_eq!(out.len(), 1);
    assert_eq!(kinds(&out), vec!["column"]);
    assert_eq!(out[0].ids, vec!["wide", "a", "b"]);
}

#[test]
fn careas_that_merely_bleed_into_the_gutter_stay_in_their_own_columns() {
    // l2's box pokes 80px past the gutter into the right column -- about 10% of the
    // narrower box. The default threshold has to survive exactly this.
    let items = boxes(&[
        ("l1", 100, 200, 900, 500),
        ("l2", 100, 560, 1180, 800),
        ("r1", 1100, 200, 1900, 700),
    ]);
    let out = cluster(&items, None, &HorizontalTbOptions::default());

    assert_eq!(out.len(), 2);
    assert_eq!(out[0].ids, vec!["l1", "l2"]);
    assert_eq!(out[1].ids, vec!["r1"]);
}

#[test]
fn a_tighter_overlap_ratio_links_what_the_default_keeps_apart() {
    // Two boxes sharing a third of the narrower one: apart by default, together at 0.3.
    let items = boxes(&[("a", 100, 200, 700, 400), ("b", 500, 500, 1100, 700)]);

    let apart = cluster(&items, None, &HorizontalTbOptions::default());
    assert_eq!(apart.len(), 2);

    let together = cluster(
        &items,
        None,
        &HorizontalTbOptions {
            min_x_overlap: 0.3,
            ..HorizontalTbOptions::default()
        },
    );
    assert_eq!(together.len(), 1);
    assert_eq!(together[0].ids, vec!["a", "b"]);
}

// ── CONTIGUITY ───────────────────────────────────────────────────────────────

#[test]
fn members_interleaved_in_document_order_report_what_sits_between_them() {
    // The right column's carea is emitted between the left column's two: the left
    // column is a real cluster but cannot be merged in one operation.
    let items = boxes(&[
        ("l1", 100, 200, 900, 500),
        ("r1", 1100, 200, 1900, 700),
        ("l2", 100, 560, 900, 800),
    ]);
    let out = cluster(&items, None, &HorizontalTbOptions::default());

    assert_eq!(out[0].ids, vec!["l1", "l2"]);
    assert!(!out[0].contiguous);
    assert_eq!(out[0].between, vec!["r1"]);
    assert_eq!(summaries(&out)[0], "cluster1: l1 <60px> l2  (not contiguous)");

    // The single-member cluster has nothing between anything.
    assert!(out[1].contiguous);
    assert!(out[1].between.is_empty());
}

#[test]
fn a_cluster_whose_members_run_unbroken_is_contiguous() {
    let items = two_columns();
    let out = cluster(&items, None, &HorizontalTbOptions::default());

    assert!(out.iter().all(|c| c.contiguous));
    assert!(out.iter().all(|c| c.between.is_empty()));
}

// ── GAPS ─────────────────────────────────────────────────────────────────────

#[test]
fn boxes_that_overlap_vertically_report_a_negative_gap() {
    let items = boxes(&[("a", 100, 200, 900, 600), ("b", 100, 580, 900, 900)]);
    let out = cluster(&items, Some(50.0), &HorizontalTbOptions::default());

    assert_eq!(out[0].gaps[0].gap_px, -20);
    assert_eq!(out[0].gaps[0].gap_leading, Some(-0.4));
    assert_eq!(summaries(&out)[0], "cluster1: a <overlap-0.4x> b");
}

#[test]
fn gaps_fall_back_to_pixels_when_the_page_has_no_body_leading() {
    // A page of single-line blocks has no leading to measure against. Say px rather
    // than quietly substituting a line height, which is a smaller number.
    let items = two_columns();
    let out = cluster(&items, None, &HorizontalTbOptions::default());

    assert_eq!(out[0].gaps[0].gap_leading, None);
    assert_eq!(summaries(&out)[0], "cluster1: l1 <60px> l2 <60px> l3");
}

#[test]
fn edge_deltas_say_which_side_a_member_sticks_out_on() {
    let items = boxes(&[("a", 100, 200, 900, 400), ("b", 140, 500, 880, 700)]);
    let out = cluster(&items, None, &HorizontalTbOptions::default());

    assert_eq!(out[0].gaps[0].left_delta, 40);
    assert_eq!(out[0].gaps[0].right_delta, -20);
}

// ── EDGES ────────────────────────────────────────────────────────────────────

#[test]
fn a_sliver_at_the_page_edge_is_labelled_narrow_rather_than_a_column() {
    // A folio number out in the margin is its own area, and reporting it as a column
    // would invite an agent to treat it as one.
    let mut items = two_columns();
    items.push(("folio", HocrBbox::new(1960, 2800, 2000, 2840)));

    let out = cluster(&items, None, &HorizontalTbOptions::default());

    assert_eq!(kinds(&out), vec!["column", "column", "narrow"]);
    assert_eq!(out[2].ids, vec!["folio"]);
}

#[test]
fn a_box_with_an_empty_bbox_clusters_alone_rather_than_producing_a_nan() {
    // A carea whose blocks were all removed keeps HocrBbox::empty().
    let items = boxes(&[("a", 100, 200, 900, 500), ("empty", 0, 0, 0, 0)]);
    let out = cluster(&items, None, &HorizontalTbOptions::default());

    assert_eq!(out.len(), 2);
    assert!(out.iter().all(|c| c.gaps.iter().all(|g| g.x_overlap.is_finite())));
}

#[test]
fn no_boxes_yields_no_clusters_and_one_box_yields_one() {
    assert!(cluster(&[], None, &HorizontalTbOptions::default()).is_empty());

    let items = boxes(&[("only", 100, 200, 900, 500)]);
    let out = cluster(&items, None, &HorizontalTbOptions::default());
    assert_eq!(out.len(), 1);
    assert!(out[0].gaps.is_empty());
    assert!(out[0].contiguous);
    assert_eq!(summaries(&out), vec!["cluster1: only"]);
}

#[test]
fn clusters_and_their_members_come_back_in_a_determined_order() {
    // Identical boxes must still produce a stable answer, so the tie-breaks fall back
    // to the input position.
    let items = boxes(&[
        ("a", 100, 200, 900, 400),
        ("b", 100, 200, 900, 400),
        ("c", 100, 200, 900, 400),
    ]);
    let once = cluster(&items, None, &HorizontalTbOptions::default());
    let twice = cluster(&items, None, &HorizontalTbOptions::default());

    assert_eq!(once, twice);
    assert_eq!(once[0].ids, vec!["a", "b", "c"]);
}

// ── A REAL PAGE ──────────────────────────────────────────────────────────────

/// The 25 carea boxes of `other-project/prolog-5`, a three-column contents page, taken
/// from its `original.html`. Document order, exactly as the recogniser emitted them.
///
/// This page is the reason the module works the way it does. `block_1_3` is a heading
/// spanning the first two columns, so a naive single-linkage chains them together; and
/// because it sits in the middle of the first column's run, that column legitimately
/// cannot be merged in one go.
fn prolog_5() -> Vec<(&'static str, HocrBbox)> {
    boxes(&[
        ("block_1_1", 98, 197, 559, 289),
        ("block_1_2", 95, 338, 782, 387),
        ("block_1_3", 96, 393, 1291, 441),
        ("block_1_4", 96, 452, 790, 490),
        ("block_1_5", 98, 622, 351, 660),
        ("block_1_6", 99, 717, 516, 813),
        ("block_1_7", 99, 974, 469, 1010),
        ("block_1_8", 102, 1153, 362, 1190),
        ("block_1_9", 102, 1269, 670, 1545),
        ("block_1_10", 103, 1675, 557, 1713),
        ("block_1_11", 103, 1792, 616, 2244),
        ("block_1_12", 110, 2372, 458, 2411),
        ("block_1_13", 112, 2486, 597, 2768),
        ("block_1_14", 800, 621, 1268, 712),
        ("block_1_15", 803, 775, 1361, 825),
        ("block_1_16", 801, 881, 1239, 1148),
        ("block_1_17", 806, 1262, 1128, 1309),
        ("block_1_18", 803, 1364, 1353, 1986),
        ("block_1_19", 814, 2090, 1354, 2187),
        ("block_1_20", 814, 2250, 1386, 2751),
        ("block_1_21", 1416, 617, 1838, 723),
        ("block_1_22", 1419, 855, 1968, 951),
        ("block_1_23", 1419, 1026, 1911, 1525),
        ("block_1_24", 1430, 1665, 2001, 1769),
        ("block_1_25", 1430, 1844, 2003, 2750),
    ])
}

#[test]
fn a_real_three_column_page_comes_back_as_three_columns_and_one_band() {
    let items = prolog_5();
    let out = cluster(&items, Some(57.0), &HorizontalTbOptions::default());

    assert_eq!(kinds(&out), vec!["band", "column", "column", "column"]);

    // The spanning heading, held apart from the columns it crosses.
    assert_eq!(out[0].ids, vec!["block_1_3"]);
    assert_eq!(out[0].bbox, HocrBbox::new(96, 393, 1291, 441));

    assert_eq!(out[1].bbox.left(), 95);
    assert_eq!(out[1].bbox.right(), 790);
    assert_eq!(out[2].bbox.left(), 800);
    assert_eq!(out[2].bbox.right(), 1386);
    assert_eq!(out[3].bbox.left(), 1416);
    assert_eq!(out[3].bbox.right(), 2003);

    assert_eq!(out[2].ids.len(), 7);
    assert_eq!(out[3].ids.len(), 5);
}

#[test]
fn the_heading_spanning_a_real_pages_first_column_makes_it_not_contiguous() {
    let items = prolog_5();
    let out = cluster(&items, Some(57.0), &HorizontalTbOptions::default());

    let first = &out[1];
    assert_eq!(first.ids.len(), 12);
    assert!(!first.contiguous);
    // The heading is what is in the way, and it is the only thing in the way.
    assert_eq!(first.between, vec!["block_1_3"]);

    // The other two columns are untouched by it and merge in one go.
    assert!(out[2].contiguous);
    assert!(out[3].contiguous);
}

#[test]
fn a_real_pages_gaps_separate_its_entries_from_its_headings() {
    let items = prolog_5();
    let out = cluster(&items, Some(57.0), &HorizontalTbOptions::default());

    // The middle column of the contents, where a heading gap is about twice an entry
    // gap and every one of them is far short of a column break.
    assert_eq!(
        summaries(&out)[2],
        "cluster2: block_1_14 <1.1x> block_1_15 <1.0x> block_1_16 <2.0x> \
         block_1_17 <1.0x> block_1_18 <1.8x> block_1_19 <1.1x> block_1_20"
    );
}
