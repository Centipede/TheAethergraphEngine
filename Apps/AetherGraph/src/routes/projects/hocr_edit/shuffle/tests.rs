use super::*;
use crate::hocr_parser::{HocrBbox, HocrWord};

// ── HELPERS ──────────────────────────────────────────────────────────────────

/// The engine with cleanup left on, which is what all but the last few of these want.
///
/// Shadows the engine's own `shuffle`, so a test that cares about `keep_empty` calls
/// `super::shuffle` with the flag and every other one reads as the job it is doing.
fn shuffle(
    page: &mut HocrPage,
    kind: ContainerKind,
    entries: &[Entry],
) -> Result<Shuffle, String> {
    super::shuffle(page, kind, entries, false)
}

/// An entry naming a container to leave where it is.
fn keep(id: &str) -> Entry {
    Entry {
        id: Some(id.to_string()),
        children: None,
    }
}

/// An entry rebuilding an existing container to hold exactly these children.
fn holds(id: &str, children: &[&str]) -> Entry {
    Entry {
        id: Some(id.to_string()),
        children: Some(children.iter().map(|c| c.to_string()).collect()),
    }
}

/// An entry asking for a container the page does not have yet.
fn mint(children: &[&str]) -> Entry {
    Entry {
        id: None,
        children: Some(children.iter().map(|c| c.to_string()).collect()),
    }
}

fn word(id: &str, text: &str, left: i32, right: i32) -> HocrWord {
    HocrWord {
        level: "word".to_string(),
        id: id.to_string(),
        text: text.to_string(),
        wconf: 90,
        bbox: HocrBbox::new(left, 100, right, 140),
        ..HocrWord::default()
    }
}

fn line(id: &str, top: i32, words: Vec<HocrWord>) -> HocrLine {
    HocrLine {
        level: "line".to_string(),
        id: id.to_string(),
        bbox: HocrBbox::new(100, top, 900, top + 40),
        baseline: Some((0.0, -5.0)),
        x_size: Some(48.0),
        words,
        ..HocrLine::default()
    }
}

/// A line with one word in it, which is enough for everything but a word shuffle.
fn text_line(id: &str, top: i32) -> HocrLine {
    line(id, top, vec![word(&format!("w_{id}"), "lorem", 100, 400)])
}

fn block(id: &str, lines: Vec<HocrLine>) -> HocrBlock {
    let mut b = fresh_block(id);
    b.lines = lines;
    b.rebuild_bbox();
    b
}

fn carea(id: &str, blocks: Vec<HocrBlock>) -> HocrCarea {
    let mut c = fresh_carea(id);
    c.blocks = blocks;
    c.rebuild_bbox();
    c
}

fn page(careas: Vec<HocrCarea>) -> HocrPage {
    HocrPage {
        level: "page".to_string(),
        page_id: "side-011".to_string(),
        bbox: HocrBbox::new(0, 0, 2000, 3000),
        careas,
        unknowns: vec![],
    }
}

/// One carea, two blocks: `par_1_7` with three lines and `par_1_9` with two.
///
/// The arrangement in the planning issue, which is the case every other one is a variation
/// of: two blocks the recogniser cut apart where the book has one paragraph.
fn two_blocks() -> HocrPage {
    page(vec![carea(
        "block_1_1",
        vec![
            block(
                "par_1_7",
                vec![
                    text_line("line_1_3", 100),
                    text_line("line_1_4", 150),
                    text_line("line_1_5", 200),
                ],
            ),
            block(
                "par_1_9",
                vec![text_line("line_1_22", 250), text_line("line_1_23", 300)],
            ),
        ],
    )])
}

fn block_ids(page: &HocrPage, carea: usize) -> Vec<String> {
    page.careas[carea]
        .blocks
        .iter()
        .map(|b| b.id.clone())
        .collect()
}

fn line_ids(block: &HocrBlock) -> Vec<String> {
    block.lines.iter().map(|l| l.id.clone()).collect()
}

fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

// ── THE ARRANGEMENT AS DECLARED ──────────────────────────────────────────────

#[test]
fn lines_move_into_a_reused_block_and_the_emptied_one_is_dissolved() {
    let mut p = two_blocks();

    let out = shuffle(
        &mut p,
        ContainerKind::Block,
        &[holds(
            "par_1_7",
            &["line_1_3", "line_1_4", "line_1_5", "line_1_22", "line_1_23"],
        )],
    )
    .expect("the two halves of one paragraph can be declared as one block");

    assert_eq!(block_ids(&p, 0), ids(&["par_1_7"]));
    assert_eq!(
        line_ids(&p.careas[0].blocks[0]),
        ids(&["line_1_3", "line_1_4", "line_1_5", "line_1_22", "line_1_23"]),
        "the lines are in the order the arrangement put them"
    );
    assert_eq!(
        out.dissolved,
        ids(&["par_1_9"]),
        "par_1_9 was opened by naming its lines and never named again, so it is gone"
    );
    assert_eq!(out.moved, ids(&["line_1_22", "line_1_23"]));
    assert!(out.changed);
    assert!(
        out.warnings.iter().any(|w| w.contains("par_1_9")),
        "{:?}",
        out.warnings
    );
}

#[test]
fn what_moves_is_unchanged_by_the_move() {
    let mut p = two_blocks();
    let before = p.careas[0].blocks[1].lines[0].clone();

    shuffle(
        &mut p,
        ContainerKind::Block,
        &[holds(
            "par_1_7",
            &["line_1_3", "line_1_4", "line_1_5", "line_1_22", "line_1_23"],
        )],
    )
    .expect("a shuffle moves content between frames");

    let after = &p.careas[0].blocks[0].lines[3];
    assert_eq!(after.id, before.id);
    assert_eq!(after.bbox.0, before.bbox.0, "a line keeps the box it was read at");
    assert_eq!(after.baseline, before.baseline);
    assert_eq!(after.x_size, before.x_size);
    assert_eq!(after.words[0].text, before.words[0].text);
    assert_eq!(after.words[0].wconf, before.words[0].wconf);
    assert_eq!(after.words[0].bbox.0, before.words[0].bbox.0);
}

#[test]
fn a_full_listing_is_taken_exactly_as_written() {
    // The planners' own example: b2 and b3 swap places and trade lines in one call.
    let mut p = page(vec![carea(
        "block_1_1",
        vec![
            block("b1", vec![text_line("l1", 100)]),
            block("b2", vec![text_line("l2", 150), text_line("l3", 200)]),
            block("b3", vec![text_line("l4", 250)]),
            block("b4", vec![text_line("l5", 300)]),
        ],
    )]);

    let out = shuffle(
        &mut p,
        ContainerKind::Block,
        &[
            keep("b1"),
            holds("b3", &["l4", "l3"]),
            holds("b2", &["l2"]),
            keep("b4"),
        ],
    )
    .expect("a listing of every sibling is the order, whatever order they were in");

    assert_eq!(block_ids(&p, 0), ids(&["b1", "b3", "b2", "b4"]));
    assert_eq!(line_ids(&p.careas[0].blocks[1]), ids(&["l4", "l3"]));
    assert_eq!(line_ids(&p.careas[0].blocks[2]), ids(&["l2"]));
    assert!(out.dissolved.is_empty(), "{:?}", out.dissolved);
    assert_eq!(
        out.containers.len(),
        4,
        "the answer reports the whole sequence, untouched siblings included"
    );
}

#[test]
fn a_short_arrangement_lands_where_the_first_reused_id_was() {
    let mut p = page(vec![carea(
        "block_1_1",
        vec![
            block("b1", vec![text_line("l1", 100)]),
            block("b2", vec![text_line("l2", 150)]),
            block("b3", vec![text_line("l3", 200)]),
            block("b4", vec![text_line("l4", 250)]),
        ],
    )]);

    // b2 and b4 are rebuilt as one; b3 sits between them and is not mentioned.
    let out = shuffle(&mut p, ContainerKind::Block, &[holds("b2", &["l2", "l4"])])
        .expect("a partial arrangement places itself at the first id it reuses");

    assert_eq!(
        block_ids(&p, 0),
        ids(&["b1", "b2", "b3"]),
        "the rebuilt block stays where b2 was, and b3 closes up behind it"
    );
    assert_eq!(line_ids(&p.careas[0].blocks[1]), ids(&["l2", "l4"]));
    assert_eq!(out.dissolved, ids(&["b4"]));
}

#[test]
fn an_arrangement_of_only_minted_containers_lands_where_the_first_one_opened_was() {
    let mut p = two_blocks();

    let out = shuffle(
        &mut p,
        ContainerKind::Block,
        &[
            mint(&["line_1_3", "line_1_4"]),
            mint(&["line_1_5", "line_1_22", "line_1_23"]),
        ],
    )
    .expect("a page may be re-cut into blocks that did not exist before");

    assert_eq!(out.minted.len(), 2, "{:?}", out.minted);
    assert_eq!(block_ids(&p, 0), out.minted, "both land where par_1_7 was");
    assert_eq!(out.dissolved, ids(&["par_1_7", "par_1_9"]));
    assert!(
        out.minted.iter().all(|id| id.starts_with("par_1_")),
        "a minted id follows the page's own numbering: {:?}",
        out.minted
    );
    assert_ne!(out.minted[0], out.minted[1], "and two of them do not collide");
}

#[test]
fn an_emptied_container_is_how_one_is_dissolved() {
    let mut p = two_blocks();

    let out = shuffle(
        &mut p,
        ContainerKind::Block,
        &[
            holds(
                "par_1_7",
                &["line_1_3", "line_1_4", "line_1_5", "line_1_22", "line_1_23"],
            ),
            holds("par_1_9", &[]),
        ],
    )
    .expect("naming the emptied container says out loud what the permutation implies");

    assert_eq!(block_ids(&p, 0), ids(&["par_1_7"]));
    assert_eq!(out.dissolved, ids(&["par_1_9"]));
}

// ── WHAT IT REFUSES ──────────────────────────────────────────────────────────

#[test]
fn a_child_left_out_refuses_the_whole_call() {
    let mut p = two_blocks();
    let before = format!("{:?}", p.careas);

    let err = shuffle(
        &mut p,
        ContainerKind::Block,
        // line_1_23 is par_1_9's too, and goes unmentioned.
        &[holds("par_1_7", &["line_1_3", "line_1_4", "line_1_5", "line_1_22"])],
    )
    .expect_err("a shuffle may not quietly drop a line");

    assert!(err.contains("line_1_23"), "{err}");
    assert!(err.contains("par_1_9"), "{err}");
    assert_eq!(format!("{:?}", p.careas), before, "and the page is untouched");
}

#[test]
fn a_child_in_two_containers_at_once_is_refused() {
    let mut p = two_blocks();

    let err = shuffle(
        &mut p,
        ContainerKind::Block,
        &[
            holds("par_1_7", &["line_1_3", "line_1_4", "line_1_5", "line_1_22"]),
            holds("par_1_9", &["line_1_22", "line_1_23"]),
        ],
    )
    .expect_err("a line sits in one block");

    assert!(err.contains("line_1_22"), "{err}");
}

#[test]
fn a_container_both_kept_and_opened_is_refused() {
    let mut p = two_blocks();

    let err = shuffle(
        &mut p,
        ContainerKind::Block,
        &[holds("par_1_7", &["line_1_3", "line_1_4", "line_1_5", "line_1_22"]), keep("par_1_9")],
    )
    .expect_err("par_1_9 cannot be left alone and taken from in the same breath");

    assert!(err.contains("par_1_9"), "{err}");
}

#[test]
fn an_id_the_page_does_not_have_is_refused_rather_than_created() {
    let mut p = two_blocks();

    let err = shuffle(
        &mut p,
        ContainerKind::Block,
        &[holds("par_new_1", &["line_1_22", "line_1_23"])],
    )
    .expect_err("ids are minted by the page, not invented by the caller");

    assert!(err.contains("par_new_1"), "{err}");
    assert!(err.contains("minted"), "{err}");
}

#[test]
fn an_id_of_the_wrong_tier_is_refused() {
    let mut p = two_blocks();

    let err = shuffle(
        &mut p,
        ContainerKind::Block,
        &[holds("par_1_7", &["par_1_9"])],
    )
    .expect_err("blocks hold lines, not blocks");

    assert!(err.contains("par_1_9"), "{err}");
    assert!(err.contains("not a line"), "{err}");
}

#[test]
fn an_arrangement_that_moves_nothing_is_refused_and_says_where_to_go() {
    let mut p = two_blocks();

    let err = shuffle(
        &mut p,
        ContainerKind::Block,
        &[keep("par_1_9"), keep("par_1_7")],
    )
    .expect_err("reordering blocks is a carea's arrangement, not a block's");

    assert!(err.contains("'carea'"), "{err}");
}

#[test]
fn an_arrangement_spanning_two_parents_is_refused() {
    let mut p = page(vec![
        carea("block_1_1", vec![block("par_1_1", vec![text_line("line_1_1", 100)])]),
        carea("block_1_2", vec![block("par_1_2", vec![text_line("line_1_2", 200)])]),
    ]);

    let err = shuffle(
        &mut p,
        ContainerKind::Block,
        &[holds("par_1_1", &["line_1_1", "line_1_2"])],
    )
    .expect_err("one arrangement is one parent's children in their new order");

    assert!(err.contains("block_1_1") && err.contains("block_1_2"), "{err}");
    assert!(err.contains("carea"), "{err}");
}

#[test]
fn an_empty_arrangement_is_refused() {
    let mut p = two_blocks();
    assert!(shuffle(&mut p, ContainerKind::Block, &[]).is_err());
}

#[test]
fn an_entry_that_says_nothing_is_refused() {
    let mut p = two_blocks();

    let err = shuffle(
        &mut p,
        ContainerKind::Block,
        &[Entry { id: None, children: None }],
    )
    .expect_err("an entry with neither an id nor a list does nothing");

    assert!(err.contains("lines"), "{err}");
}

// ── WHAT A REUSED ID KEEPS ───────────────────────────────────────────────────

#[test]
fn a_rebuilt_block_keeps_what_was_assigned_to_it_and_drops_what_was_derived() {
    let mut p = two_blocks();
    {
        let b = &mut p.careas[0].blocks[0];
        b.kind = HocrBlockKind::Chapter;
        b.lang = Some("dan".to_string());
        b.in_section_pf = Some("ch1.main.sec2".to_string());
        // The operator's own decision about this paragraph's edge, taken in the UI.
        b.hints.break_from_preceding = Evidence::Assigned(false);
        // And a verdict the analyser worked out from the lines it had.
        b.hints.test_y_advance = Evidence::Determined(true);
        b.metrics = Some(crate::hocr_parser::HocrBlockMetrics {
            x_indent: 12,
            x_dedent: 0,
            y_advance: Some(50),
            y_reverse: None,
            has_final_hyphen: false,
        });
    }

    shuffle(
        &mut p,
        ContainerKind::Block,
        &[holds(
            "par_1_7",
            &["line_1_3", "line_1_4", "line_1_5", "line_1_22", "line_1_23"],
        )],
    )
    .expect("a block that keeps its id keeps its identity");

    let b = &p.careas[0].blocks[0];
    assert_eq!(b.kind, HocrBlockKind::Chapter, "the heading level is the operator's");
    assert_eq!(b.lang.as_deref(), Some("dan"));
    assert_eq!(b.in_section_pf.as_deref(), Some("ch1.main.sec2"));
    assert_eq!(
        b.hints.break_from_preceding,
        Evidence::Assigned(false),
        "an assigned verdict is manual work and is not overwritten"
    );
    assert_eq!(
        b.hints.test_y_advance,
        Evidence::Untested,
        "a derived verdict was read off other lines and is cleared"
    );
    assert!(b.metrics.is_none(), "metrics are recomputed, never carried");
}

#[test]
fn a_rebuilt_carea_keeps_its_flow_and_layout_and_a_minted_one_says_it_has_none() {
    let mut p = page(vec![
        carea("block_1_1", vec![block("par_1_1", vec![text_line("line_1_1", 100)])]),
        carea("block_1_2", vec![block("par_1_2", vec![text_line("line_1_2", 200)])]),
    ]);
    for c in p.careas.iter_mut() {
        c.flow = Some("body".to_string());
        c.layout = Some("left-column".to_string());
    }

    let out = shuffle(
        &mut p,
        ContainerKind::Carea,
        &[holds("block_1_1", &["par_1_1"]), mint(&["par_1_2"])],
    )
    .expect("blocks move between careas at the carea tier");

    assert_eq!(p.careas[0].flow.as_deref(), Some("body"));
    assert_eq!(p.careas[0].layout.as_deref(), Some("left-column"));
    assert_eq!(p.careas[1].flow, None, "a minted carea is assigned nothing");
    assert_eq!(out.dissolved, ids(&["block_1_2"]));
    assert!(
        out.warnings.iter().any(|w| w.contains("no flow")),
        "{:?}",
        out.warnings
    );
}

// ── BOXES ────────────────────────────────────────────────────────────────────

#[test]
fn a_container_is_reboxed_from_what_it_ends_up_holding() {
    let mut p = two_blocks();

    let out = shuffle(
        &mut p,
        ContainerKind::Block,
        &[holds(
            "par_1_7",
            &["line_1_3", "line_1_4", "line_1_5", "line_1_22", "line_1_23"],
        )],
    )
    .expect("a block's box is the union of its lines");

    // line_1_3 starts at 100 and line_1_23 ends at 340.
    assert_eq!(p.careas[0].blocks[0].bbox.0, [100, 100, 900, 340]);
    assert_eq!(out.containers[0].bbox, [100, 100, 900, 340]);
    assert_eq!(
        p.careas[0].bbox.0,
        [100, 100, 900, 340],
        "and the carea's box follows its blocks"
    );
}

#[test]
fn an_image_block_may_not_be_rebuilt_but_rides_along_as_a_child() {
    let mut p = two_blocks();
    let mut image = fresh_block("par_1_8");
    image.kind = HocrBlockKind::Image;
    // Drawn by hand, and nothing inside it to derive it from again.
    image.bbox = HocrBbox::new(120, 400, 880, 900);
    p.careas[0].blocks.push(image);

    let err = shuffle(
        &mut p,
        ContainerKind::Block,
        &[holds("par_1_8", &["line_1_22"])],
    )
    .expect_err("an image block holds no lines");
    assert!(err.contains("par_1_8"), "{err}");

    // At the tier above it is an ordinary child, and its drawn box survives the move.
    let out = shuffle(
        &mut p,
        ContainerKind::Carea,
        &[mint(&["par_1_7", "par_1_8", "par_1_9"])],
    )
    .expect("an image block is a block like any other when careas are being filled");

    let moved_image = p.careas[0]
        .blocks
        .iter()
        .find(|b| b.id == "par_1_8")
        .expect("it moved with the rest");
    assert_eq!(moved_image.bbox.0, [120, 400, 880, 900]);
    assert_eq!(p.careas[0].bbox.0[3], 900, "the carea's box takes it in");
    assert!(out.changed);
}

// ── THE OTHER TIERS ──────────────────────────────────────────────────────────

#[test]
fn words_move_between_lines() {
    let mut p = page(vec![carea(
        "block_1_1",
        vec![block(
            "par_1_1",
            vec![
                line("line_1_1", 100, vec![word("word_1_1", "Moskva", 100, 300)]),
                line(
                    "line_1_2",
                    150,
                    vec![
                        word("word_1_2", "er", 100, 200),
                        word("word_1_3", "staten", 210, 500),
                    ],
                ),
            ],
        )],
    )]);

    let out = shuffle(
        &mut p,
        ContainerKind::Line,
        &[holds("line_1_1", &["word_1_1", "word_1_2"]), holds("line_1_2", &["word_1_3"])],
    )
    .expect("a word the recogniser put on the wrong row can be moved to the right one");

    let lines = &p.careas[0].blocks[0].lines;
    assert_eq!(
        lines[0].words.iter().map(|w| w.text.clone()).collect::<Vec<_>>(),
        vec!["Moskva", "er"]
    );
    assert_eq!(lines[1].words.len(), 1);
    assert_eq!(
        lines[0].bbox.0,
        [100, 100, 300, 140],
        "the line is reboxed around the words it ends up with"
    );
    assert_eq!(out.moved, ids(&["word_1_2"]));
}

#[test]
fn careas_are_reordered_at_the_page_tier() {
    let mut p = page(vec![
        carea("block_1_1", vec![block("par_1_1", vec![text_line("line_1_1", 100)])]),
        carea("block_1_2", vec![block("par_1_2", vec![text_line("line_1_2", 200)])]),
        carea("block_1_3", vec![block("par_1_3", vec![text_line("line_1_3", 300)])]),
    ]);

    let out = shuffle(
        &mut p,
        ContainerKind::Page,
        &[keep("block_1_2"), keep("block_1_1"), keep("block_1_3")],
    )
    .expect("the reading order of a page's careas is the page's own arrangement");

    assert_eq!(
        p.careas.iter().map(|c| c.id.clone()).collect::<Vec<_>>(),
        ids(&["block_1_2", "block_1_1", "block_1_3"])
    );
    assert!(out.dissolved.is_empty() && out.minted.is_empty());
    assert!(out.changed);
    assert_eq!(
        p.careas[0].blocks[0].id, "par_1_2",
        "and each carea brought its blocks with it"
    );
}

#[test]
fn the_page_tier_insists_on_the_whole_list() {
    let mut p = page(vec![
        carea("block_1_1", vec![block("par_1_1", vec![text_line("line_1_1", 100)])]),
        carea("block_1_2", vec![block("par_1_2", vec![text_line("line_1_2", 200)])]),
    ]);

    let err = shuffle(&mut p, ContainerKind::Page, &[keep("block_1_2")])
        .expect_err("a partial list has no insertion point to key on at the page tier");

    assert!(err.contains("block_1_1"), "{err}");
}

#[test]
fn the_page_tier_refuses_a_list_of_blocks() {
    let mut p = two_blocks();

    let err = shuffle(
        &mut p,
        ContainerKind::Page,
        &[holds("block_1_1", &["par_1_9", "par_1_7"])],
    )
    .expect_err("filling careas is the carea tier's arrangement");

    assert!(err.contains("'carea'"), "{err}");
}

// ── NOTHING TO DO ────────────────────────────────────────────────────────────

#[test]
fn an_arrangement_that_describes_the_page_as_it_is_changes_nothing() {
    let mut p = two_blocks();

    let out = shuffle(
        &mut p,
        ContainerKind::Block,
        &[
            holds("par_1_7", &["line_1_3", "line_1_4", "line_1_5"]),
            holds("par_1_9", &["line_1_22", "line_1_23"]),
        ],
    )
    .expect("restating the page is allowed; it just does not write");

    assert!(!out.changed, "so the caller's has_edits is not flipped for nothing");
    assert!(out.moved.is_empty());
    assert!(out.dissolved.is_empty());
}

// ── FRAMES HELD OPEN ─────────────────────────────────────────────────────────
//
// Tesseract emits blocks with a good box and nothing in them, and a page being prepared
// for a rescan wants exactly that: a frame in the right place. Everywhere else an emptied
// container is one the page has finished with, so holding one open is asked for by name.

/// `two_blocks` with a third block that has the box of a paragraph and no lines in it.
fn with_an_empty_block() -> HocrPage {
    let mut p = two_blocks();
    let mut hollow = fresh_block("par_1_8");
    hollow.bbox = HocrBbox::new(120, 400, 880, 700);
    p.careas[0].blocks.push(hollow);
    p.careas[0].rebuild_bbox();
    p
}

#[test]
fn an_untouched_empty_block_keeps_the_box_it_came_with() {
    let mut p = with_an_empty_block();

    shuffle(
        &mut p,
        ContainerKind::Block,
        &[
            holds(
                "par_1_7",
                &["line_1_3", "line_1_4", "line_1_5", "line_1_22", "line_1_23"],
            ),
            keep("par_1_8"),
        ],
    )
    .expect("an empty block is a sibling like any other");

    let hollow = &p.careas[0].blocks[1];
    assert_eq!(hollow.id, "par_1_8");
    assert_eq!(
        hollow.bbox.0,
        [120, 400, 880, 700],
        "there is nothing inside to measure, so the box it was given stands"
    );
}

#[test]
fn emptying_a_block_dissolves_it_unless_the_frame_is_asked_for() {
    let arrangement = || {
        vec![
            holds("par_1_7", &["line_1_3", "line_1_4", "line_1_5"]),
            // The two lines move into a third block; par_1_9's frame is left behind.
            holds("par_1_9", &[]),
            mint(&["line_1_22", "line_1_23"]),
        ]
    };

    let mut dissolving = two_blocks();
    let out = super::shuffle(&mut dissolving, ContainerKind::Block, &arrangement(), false)
        .expect("the ordinary case");
    assert_eq!(out.dissolved, ids(&["par_1_9"]));
    assert_eq!(block_ids(&dissolving, 0).len(), 2);

    let mut keeping = two_blocks();
    let box_before = keeping.careas[0].blocks[1].bbox.0;
    let out = super::shuffle(&mut keeping, ContainerKind::Block, &arrangement(), true)
        .expect("a frame held open for a rescan");

    assert!(out.dissolved.is_empty(), "{:?}", out.dissolved);
    let kept = keeping.careas[0]
        .blocks
        .iter()
        .find(|b| b.id == "par_1_9")
        .expect("par_1_9 is still on the page");
    assert!(kept.lines.is_empty());
    assert_eq!(
        kept.bbox.0, box_before,
        "and it keeps the box it had, which is the whole of what it is now"
    );
    assert!(
        out.warnings.iter().any(|w| w.contains("par_1_9") && w.contains("keep_empty")),
        "{:?}",
        out.warnings
    );
}

#[test]
fn an_empty_block_can_be_moved_into_a_carea_of_its_own() {
    // The rescan case end to end: the hollow block is separated from the text around it
    // so that a rescan can be aimed at it, and its box has to survive the journey.
    let mut p = with_an_empty_block();

    let out = super::shuffle(
        &mut p,
        ContainerKind::Carea,
        &[holds("block_1_1", &["par_1_7", "par_1_9"]), mint(&["par_1_8"])],
        false,
    )
    .expect("a block with no lines is still a block");

    assert_eq!(p.careas.len(), 2);
    let own = &p.careas[1];
    assert_eq!(own.blocks.len(), 1);
    assert_eq!(own.blocks[0].id, "par_1_8");
    assert_eq!(own.blocks[0].bbox.0, [120, 400, 880, 700]);
    assert_eq!(
        own.bbox.0,
        [120, 400, 880, 700],
        "and the carea around it takes that box for its own"
    );
    assert_eq!(out.minted.len(), 1);
}

#[test]
fn an_emptied_carea_can_be_held_open_too() {
    let mut p = page(vec![
        carea("block_1_1", vec![block("par_1_1", vec![text_line("line_1_1", 100)])]),
        carea("block_1_2", vec![block("par_1_2", vec![text_line("line_1_2", 200)])]),
    ]);
    p.careas[1].layout = Some("right-column".to_string());
    let box_before = p.careas[1].bbox.0;

    super::shuffle(
        &mut p,
        ContainerKind::Carea,
        &[holds("block_1_1", &["par_1_1", "par_1_2"]), holds("block_1_2", &[])],
        true,
    )
    .expect("an empty carea is a region of the page with nothing assigned to it yet");

    assert_eq!(p.careas.len(), 2);
    assert!(p.careas[1].blocks.is_empty());
    assert_eq!(p.careas[1].bbox.0, box_before);
    assert_eq!(
        p.careas[1].layout.as_deref(),
        Some("right-column"),
        "a container that survives keeps what was assigned to it"
    );
}

#[test]
fn keep_empty_does_not_conjure_a_container_out_of_nothing() {
    let mut p = two_blocks();

    let err = super::shuffle(&mut p, ContainerKind::Block, &[mint(&[])], true)
        .expect_err("there is no box to keep for a block that never existed");

    assert!(err.contains("keep_empty"), "{err}");
}
