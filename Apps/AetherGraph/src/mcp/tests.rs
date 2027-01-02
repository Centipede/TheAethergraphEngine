use super::dto::{self, ProjectList};
use super::features;
use super::pages::{self, ResolveError};
use crate::hocr_parser::{
    HocrBbox, HocrBlock, HocrBlockKind, HocrCarea, HocrLine, HocrPage, HocrWord,
};
use crate::routes::projects::models::{
    Author, CropEdges, EditorPalette, Hint, HintType, Page, PageDb, PixelRect, Project, Section,
    SectionKind,
};
use crate::routes::projects::storage;
use rmcp::handler::server::wrapper::Parameters;
use time::Month;

// ── HELPERS ──────────────────────────────────────────────────────────────────

/// `Project` derives neither `Default` nor `Clone`, so build one from scratch.
fn project(machine_name: &str, name: &str) -> Project {
    Project {
        name: name.to_string(),
        machine_name: machine_name.to_string(),
        abbrev: None,
        description: None,
        authors: vec![],
        published: None,
        ocr_language: None,
        flows: vec![],
        layouts: vec![],
        processing: None,
        editor_palette: EditorPalette::default(),
        levels: vec![],
    }
}

fn codes(list: &ProjectList) -> Vec<&str> {
    list.projects
        .iter()
        .map(|p| p.machine_name.as_str())
        .collect()
}

fn page(scan: &str, name: &str) -> Page {
    Page {
        scan: scan.to_string(),
        name: name.to_string(),
        ..Page::default()
    }
}

fn word(text: &str, conf: i32) -> HocrWord {
    HocrWord {
        level: "word".to_string(),
        id: format!("word_{text}"),
        text: text.to_string(),
        wconf: conf,
        ..HocrWord::default()
    }
}

/// A line whose baseline sits `baseline_offset` below the bottom of its bbox.
fn line(id: &str, top: i32, bottom: i32, x_size: Option<f32>, words: Vec<HocrWord>) -> HocrLine {
    HocrLine {
        level: "line".to_string(),
        id: id.to_string(),
        bbox: HocrBbox::new(100, top, 900, bottom),
        baseline: Some((0.0, -5.0)),
        x_size,
        words,
        ..HocrLine::default()
    }
}

fn block(id: &str, left: i32, right: i32, lines: Vec<HocrLine>) -> HocrBlock {
    let top = lines.first().map(|l| l.bbox.top()).unwrap_or(0);
    let bottom = lines.last().map(|l| l.bbox.bottom()).unwrap_or(0);
    HocrBlock {
        level: "block".to_string(),
        id: id.to_string(),
        bbox: HocrBbox::new(left, top, right, bottom),
        lang: None,
        hints: Default::default(),
        metrics: None, in_section_pf: None,
        kind: HocrBlockKind::Paragraph,
        lines,
    }
}

fn carea(id: &str, left: i32, right: i32, blocks: Vec<HocrBlock>) -> HocrCarea {
    let top = blocks.first().map(|b| b.bbox.top()).unwrap_or(0);
    let bottom = blocks.last().map(|b| b.bbox.bottom()).unwrap_or(0);
    HocrCarea {
        level: "carea".to_string(),
        id: id.to_string(),
        bbox: HocrBbox::new(left, top, right, bottom),
        flow: None,
        layout: None,
        blocks,
        unknowns: vec![],
    }
}

fn hocr_page(careas: Vec<HocrCarea>) -> HocrPage {
    HocrPage {
        level: "page".to_string(),
        page_id: "page_1".to_string(),
        bbox: HocrBbox::new(0, 0, 2000, 3000),
        careas,
        unknowns: vec![],
    }
}

/// A block of `n` lines whose baselines are `spacing` apart.
fn paragraph(id: &str, first_top: i32, n: usize, spacing: i32, x_size: f32) -> HocrBlock {
    let lines = (0..n)
        .map(|i| {
            let top = first_top + spacing * i as i32;
            line(
                &format!("{id}_l{i}"),
                top,
                top + 40,
                Some(x_size),
                vec![word("lorem", 90)],
            )
        })
        .collect();
    block(id, 100, 900, lines)
}

// ── PROJECT MAPPING ──────────────────────────────────────────────────────────

#[test]
fn summaries_are_sorted_by_machine_name() {
    // read_projects yields fs::read_dir order, which is not stable; the tool must be.
    let list = dto::summarise(vec![
        project("zeta-book", "Zeta"),
        project("alpha-book", "Alpha"),
        project("mid-book", "Mid"),
    ]);

    assert_eq!(codes(&list), vec!["alpha-book", "mid-book", "zeta-book"]);
}

#[test]
fn optional_fields_survive_as_none() {
    let list = dto::summarise(vec![project("bare-book", "Bare")]);
    let p = &list.projects[0];

    assert_eq!(p.machine_name, "bare-book");
    assert_eq!(p.name, "Bare");
    assert_eq!(p.abbrev, None);
    assert_eq!(p.description, None);
    assert_eq!(p.published, None);
    assert_eq!(p.ocr_language, None);
    assert!(p.authors.is_empty());
}

#[test]
fn blank_strings_are_reported_as_absent() {
    // Clearing a field in the UI leaves description = "" in project.toml; "no
    // description" and "empty description" should not look different to an agent.
    let mut p = project("blank-book", "Blank");
    p.description = Some("   ".to_string());
    p.abbrev = Some(String::new());

    let list = dto::summarise(vec![p]);

    assert_eq!(list.projects[0].description, None);
    assert_eq!(list.projects[0].abbrev, None);
}

#[test]
fn published_date_is_formatted_as_iso() {
    // Must match the optional_date serde helper in models.rs, zero-padding included.
    let mut p = project("leviathan", "Leviathan");
    p.published = Some(time::Date::from_calendar_date(1651, Month::April, 5).unwrap());

    let list = dto::summarise(vec![p]);

    assert_eq!(list.projects[0].published.as_deref(), Some("1651-04-05"));
}

#[test]
fn abbrev_is_carried_through_but_is_not_the_identifier() {
    let mut p = project("hobbes-leviathan", "Leviathan");
    p.abbrev = Some("LEV".to_string());

    let list = dto::summarise(vec![p]);

    assert_eq!(list.projects[0].abbrev.as_deref(), Some("LEV"));
    assert_eq!(list.projects[0].machine_name, "hobbes-leviathan");
}

#[test]
fn authors_are_reduced_to_full_names() {
    let mut p = project("two-authors", "Two Authors");
    p.authors = vec![
        Author {
            full_name: "Thomas Hobbes".to_string(),
            abbrev: "TH".to_string(),
        },
        Author {
            full_name: "John Locke".to_string(),
            abbrev: "JL".to_string(),
        },
    ];

    let list = dto::summarise(vec![p]);

    assert_eq!(
        list.projects[0].authors,
        vec!["Thomas Hobbes", "John Locke"]
    );
}

#[test]
fn empty_instance_yields_an_empty_list_not_an_error() {
    let list = dto::summarise(vec![]);
    assert!(list.projects.is_empty());
}

#[test]
fn serialises_as_an_object_with_a_projects_array() {
    // MCP requires structuredContent to be a top-level object, hence ProjectList.
    let list = dto::summarise(vec![project("alpha-book", "Alpha")]);
    let json = serde_json::to_value(&list).unwrap();

    assert!(json.is_object());
    assert!(json["projects"].is_array());
    assert_eq!(json["projects"][0]["machine_name"], "alpha-book");
}

// ── PAGE RESOLUTION ──────────────────────────────────────────────────────────

#[test]
fn page_resolves_by_scan_stem() {
    let db = vec![page("prolog-5.jpg", "vi"), page("side-011.jpg", "11")];
    let r = pages::resolve_page(&db, "prolog-5").unwrap();
    assert_eq!(r.stem, "prolog-5");
    assert_eq!(r.name, "vi");
}

#[test]
fn page_resolves_by_roman_printed_name() {
    // other-project's front matter is numbered ii..ix, so names are not numbers.
    let db = vec![page("prolog-5.jpg", "vi"), page("prolog-6.jpg", "vii")];
    let r = pages::resolve_page(&db, "vi").unwrap();
    assert_eq!(r.stem, "prolog-5");
    assert_eq!(r.scan, "prolog-5.jpg");
}

#[test]
fn printed_name_does_not_have_to_match_the_stem_number() {
    // test-project: printed page 11 is side-012.jpg. Resolving "11" by name must not be
    // mistaken for the stem side-011.
    let db = vec![page("side-011.jpg", "10"), page("side-012.jpg", "11")];

    assert_eq!(pages::resolve_page(&db, "11").unwrap().stem, "side-012");
    assert_eq!(pages::resolve_page(&db, "side-011").unwrap().name, "10");
}

#[test]
fn printed_name_lookup_ignores_case_and_padding() {
    let db = vec![page("prolog-5.jpg", "vi")];
    assert_eq!(pages::resolve_page(&db, " VI ").unwrap().stem, "prolog-5");
}

#[test]
fn a_stem_wins_over_a_printed_name() {
    // A page printed as "side-011" must not shadow the real side-011 scan.
    let db = vec![page("side-011.jpg", "7"), page("side-099.jpg", "side-011")];
    assert_eq!(pages::resolve_page(&db, "side-011").unwrap().name, "7");
}

#[test]
fn duplicate_printed_names_are_reported_as_ambiguous() {
    let db = vec![page("side-001.jpg", "1"), page("side-001b.jpg", "1")];
    match pages::resolve_page(&db, "1") {
        Err(ResolveError::Ambiguous { stems, .. }) => {
            assert_eq!(stems, vec!["side-001", "side-001b"]);
        }
        other => panic!("expected Ambiguous, got {other:?}"),
    }
}

#[test]
fn unknown_page_explains_both_addressing_schemes() {
    let db = vec![page("prolog-5.jpg", "vi")];
    let err = pages::resolve_page(&db, "nope").unwrap_err();
    let msg = err.message();
    assert!(msg.contains("nope"));
    assert!(msg.contains("stem"), "should mention stems: {msg}");
    assert!(msg.contains("printed"), "should mention printed name: {msg}");
}

// ── IMAGE SCALING ────────────────────────────────────────────────────────────

#[test]
fn scaling_preserves_aspect_ratio() {
    let (w, h) = pages::fit_to_long_edge(2000, 3000, 1400).unwrap();
    assert_eq!(h, 1400);
    assert_eq!(w, 933); // 2000 * 1400/3000
}

#[test]
fn scaling_never_upscales() {
    assert_eq!(pages::fit_to_long_edge(800, 600, 1400), None);
}

#[test]
fn scaling_is_capped() {
    // A request above MAX_SCALE is clamped, not honoured.
    let (_, h) = pages::fit_to_long_edge(3000, 9000, 100_000).unwrap();
    assert_eq!(h, pages::MAX_SCALE);
}

// ── MODE VALIDATION ──────────────────────────────────────────────────────────

#[test]
fn folio_modes_are_validated_against_real_routes() {
    assert_eq!(pages::validate_mode("edit").unwrap(), "edit");
    assert_eq!(pages::validate_mode(" Bridge ").unwrap(), "bridge");

    let err = pages::validate_mode("codex").unwrap_err();
    assert!(err.contains("codex"));
    assert!(err.contains("edit"), "should list valid modes: {err}");
}

// ── TEXT FEATURES ────────────────────────────────────────────────────────────

#[test]
fn all_caps_detects_the_heading_convention() {
    assert!(features::all_caps("II - NOBODY HOME"));
    assert!(features::all_caps("FORORD"));
    assert!(!features::all_caps("Defining politics"));
    assert!(!features::all_caps("What is Politics?"));
}

#[test]
fn digits_alone_are_not_all_caps() {
    // A bare folio number must not be read as a heading.
    assert!(!features::all_caps("1533"));
    assert!(!features::all_caps("  "));
}

#[test]
fn block_text_joins_words_across_lines() {
    let b = block(
        "b1",
        100,
        900,
        vec![
            line("l1", 100, 140, Some(48.0), vec![word("Motiver", 90), word("i", 88)]),
            line("l2", 150, 190, Some(48.0), vec![word("historie", 91)]),
        ],
    );
    assert_eq!(features::block_text(&b), "Motiver i historie");
}

#[test]
fn mean_confidence_averages_words() {
    let b = block(
        "b1",
        100,
        900,
        vec![line("l1", 100, 140, None, vec![word("a", 80), word("b", 90)])],
    );
    assert_eq!(features::mean_confidence(&b), Some(85.0));

    let empty = block("b2", 100, 900, vec![]);
    assert_eq!(features::mean_confidence(&empty), None);
}

// ── LEADING ──────────────────────────────────────────────────────────────────

#[test]
fn single_line_block_has_no_leading() {
    // The common case for headings, and the honest limitation of this measure.
    let b = paragraph("b1", 100, 1, 60, 48.0);
    assert_eq!(features::block_leading(&b), None);
}

#[test]
fn leading_is_the_median_baseline_gap_inside_a_block() {
    let b = paragraph("b1", 100, 4, 60, 48.0);
    assert_eq!(features::block_leading(&b), Some(60.0));
}

#[test]
fn body_leading_is_weighted_by_line_count() {
    // One two-line heading at 200px leading against a ten-line paragraph at 60px must
    // not drag the page reference upward: pooling raw gaps weights by line count, so the
    // paragraph's 9 gaps outvote the heading's 1.
    let page = hocr_page(vec![carea(
        "c1",
        100,
        900,
        vec![
            paragraph("heading", 100, 2, 200, 90.0),
            paragraph("body", 600, 10, 60, 48.0),
        ],
    )]);

    assert_eq!(features::body_leading(&page), Some(60.0));
}

#[test]
fn leading_ignores_non_positive_gaps() {
    // Lines grouped across a column break are not in reading order relative to each
    // other; such a pair carries no leading information and must be dropped, not
    // averaged in as a negative.
    let b = block(
        "b1",
        100,
        900,
        vec![
            line("l1", 1000, 1040, Some(48.0), vec![word("second", 90)]),
            line("l2", 100, 140, Some(48.0), vec![word("column", 90)]),
        ],
    );
    assert_eq!(features::block_leading(&b), None);
}

// ── GEOMETRY ─────────────────────────────────────────────────────────────────

#[test]
fn gap_above_is_none_for_the_first_block_in_a_carea() {
    let c = carea(
        "c1",
        100,
        900,
        vec![paragraph("b1", 100, 2, 60, 48.0), paragraph("b2", 400, 2, 60, 48.0)],
    );

    assert_eq!(features::gap_above(&c, 0, Some(60.0)), None);
    assert!(features::gap_above(&c, 1, Some(60.0)).is_some());
}

#[test]
fn gaps_never_cross_careas_so_columns_cannot_go_negative() {
    // The TOC case: column two starts high up the page again. If gap_above looked at the
    // previous carea, the first block of each later column would report a large negative
    // gap. Measured per carea, every gap stays sane.
    let page = hocr_page(vec![
        carea(
            "c1",
            100,
            700,
            vec![paragraph("a1", 200, 3, 60, 48.0), paragraph("a2", 600, 3, 60, 48.0)],
        ),
        carea(
            "c2",
            800,
            1400,
            vec![paragraph("b1", 200, 3, 60, 48.0), paragraph("b2", 600, 3, 60, 48.0)],
        ),
    ]);
    let stats = features::page_stats(&page);

    for c in &page.careas {
        for i in 0..c.blocks.len() {
            if let Some(gap) = features::gap_above(c, i, stats.body_leading) {
                assert!(gap >= 0.0, "negative gap in {} block {i}: {gap}", c.id);
            }
        }
    }
}

#[test]
fn centered_is_high_for_a_centred_block_and_low_for_a_flush_one() {
    let c = carea("c1", 0, 1000, vec![paragraph("b", 100, 1, 60, 48.0)]);

    let centred = block("mid", 400, 600, vec![line("l", 100, 140, None, vec![])]);
    let flush = block("left", 0, 200, vec![line("l", 100, 140, None, vec![])]);

    assert!(features::centered(&centred, &c).unwrap() > 0.99);
    assert!(features::centered(&flush, &c).unwrap() < 0.3);
}

#[test]
fn indent_is_measured_from_the_column_edge() {
    let page = hocr_page(vec![carea(
        "c1",
        100,
        900,
        vec![block(
            "b1",
            160,
            900,
            vec![line("l", 100, 140, Some(48.0), vec![word("x", 90)])],
        )],
    )]);
    let stats = features::page_stats(&page);
    let f = features::block_features(&page.careas[0], 0, &stats).unwrap();

    assert_eq!(f.indent, 60);
}

#[test]
fn a_display_heading_stands_out_on_size_ratios() {
    // Both measures separate large display type confidently; this is the case they
    // handle. They are NOT expected to separate near-body-size headings, which is why
    // the tool description tells the agent to confirm against the scan.
    let page = hocr_page(vec![carea(
        "c1",
        100,
        900,
        vec![
            block(
                "title",
                100,
                900,
                vec![line("t", 100, 300, Some(106.0), vec![word("INDHOLD", 92)])],
            ),
            paragraph("body", 400, 8, 60, 48.0),
        ],
    )]);
    let stats = features::page_stats(&page);

    let title = features::block_features(&page.careas[0], 0, &stats).unwrap();
    let body = features::block_features(&page.careas[0], 1, &stats).unwrap();

    assert!(title.rel_line_height.unwrap() > 1.8);
    assert!(body.rel_line_height.unwrap() < 1.2);
    assert!(title.rel_x_size.unwrap() > 1.8);
}

#[test]
fn missing_baseline_does_not_break_ratios() {
    let mut l = line("l", 100, 140, Some(48.0), vec![word("x", 90)]);
    l.baseline = None;
    let page = hocr_page(vec![carea("c1", 100, 900, vec![block("b", 100, 900, vec![l])])]);
    let stats = features::page_stats(&page);
    let f = features::block_features(&page.careas[0], 0, &stats).unwrap();

    assert_eq!(f.rel_ascent, None);
    assert!(f.rel_line_height.is_some());
}

// ── RUNNING HEADERS ──────────────────────────────────────────────────────────

fn page_with_header(header: &str, body: &str) -> HocrPage {
    hocr_page(vec![carea(
        "c1",
        100,
        900,
        vec![
            block(
                "hdr",
                100,
                900,
                vec![line("h", 60, 100, Some(40.0), vec![word(header, 90)])],
            ),
            block(
                "bdy",
                100,
                900,
                vec![line("b", 1400, 1440, Some(48.0), vec![word(body, 90)])],
            ),
        ],
    )])
}

#[test]
fn a_running_header_is_detected_across_pages() {
    let page = page_with_header("Ruslandshistorie", "Kiev");
    let neighbours = vec![
        page_with_header("Ruslandshistorie", "Novgorod"),
        page_with_header("Ruslandshistorie", "Moskva"),
    ];

    let repeats = features::repeating_block_ids(&page, &neighbours);

    assert!(repeats.contains("hdr"), "header should repeat");
    assert!(!repeats.contains("bdy"), "body text should not repeat");
}

#[test]
fn a_header_carrying_a_page_number_still_matches() {
    // Digits are stripped before comparison, because the folio number is the one part of
    // a running header guaranteed to differ page to page.
    let page = page_with_header("98 Ruslandshistorie", "Kiev");
    let neighbours = vec![page_with_header("99 Ruslandshistorie", "Novgorod")];

    assert!(features::repeating_block_ids(&page, &neighbours).contains("hdr"));
}

#[test]
fn a_bare_folio_number_is_not_flagged_as_a_header() {
    // Normalises to nothing, so it is skipped rather than matching every other number.
    let page = page_with_header("98", "Kiev");
    let neighbours = vec![page_with_header("99", "Novgorod")];

    assert!(features::repeating_block_ids(&page, &neighbours).is_empty());
}

#[test]
fn the_same_text_elsewhere_on_the_page_does_not_count_as_repeating() {
    // A chapter title in the body of one page and at the head of another is not a
    // running header; position has to agree too.
    let page = page_with_header("Kiev-Rusland", "x");
    let mut neighbour = page_with_header("zzz", "x");
    neighbour.careas[0].blocks[1].lines[0].words[0].text = "Kiev-Rusland".to_string();

    assert!(features::repeating_block_ids(&page, &[neighbour]).is_empty());
}

// ── PAGE VIEW ────────────────────────────────────────────────────────────────

#[test]
fn page_view_echoes_both_page_names_and_keeps_scan_coordinates() {
    let page = hocr_page(vec![carea(
        "c1",
        100,
        900,
        vec![paragraph("b1", 200, 3, 60, 48.0)],
    )]);
    let page_ref = pages::PageRef {
        stem: "prolog-5".to_string(),
        name: "vi".to_string(),
        scan: "prolog-5.jpg".to_string(),
    };

    let view = dto::page_view(
        "other-project",
        &page_ref,
        false,
        &page,
        CropEdges::default(),
        &[],
        &[],
        false,
        false,
    );

    assert_eq!(view.stem, "prolog-5");
    assert_eq!(view.name, "vi");
    assert_eq!(view.page_bbox, [0, 0, 2000, 3000]);

    let b = &view.careas[0].blocks[0];
    assert_eq!(b.kind, "paragraph");
    assert_eq!(b.line_count, 3);
    assert_eq!(b.bbox, [100, 200, 900, 360]);
}

/// What the agent is told about the regions it cannot read.
///
/// The complaint this answers is "there is obviously a picture here and get_page shows
/// nothing". Every kind is reported, garbage included: a hole in the list is harder to
/// reason from than a complete account.
#[test]
fn page_view_reports_every_hint_the_user_marked() {
    let page = hocr_page(vec![carea(
        "c1",
        100,
        900,
        vec![paragraph("b1", 200, 3, 60, 48.0)],
    )]);
    let page_ref = pages::PageRef {
        stem: "prolog-5".to_string(),
        name: "vi".to_string(),
        scan: "prolog-5.jpg".to_string(),
    };

    let hint = |hint_type, left, top, right, bottom| Hint {
        hint_type,
        area: PixelRect { left, top, right, bottom },
    };
    let hints = vec![
        hint(HintType::DropCap { letter: "V".to_string() }, 100, 200, 160, 260),
        hint(HintType::Image, 300, 400, 700, 800),
        hint(HintType::Callout, 1000, 200, 1400, 600),
        hint(HintType::Garbage, 1500, 2800, 1600, 2900),
        hint(HintType::Box, 200, 1000, 1800, 1600),
    ];

    let view = dto::page_view(
        "book",
        &page_ref,
        false,
        &page,
        CropEdges::default(),
        &hints,
        &[],
        false,
        false,
    );

    let kinds: Vec<&str> = view.hints.iter().map(|h| h.kind.as_str()).collect();
    assert_eq!(kinds, vec!["dropcap", "image", "callout", "garbage", "box"]);

    // The letter is the one thing a dropcap can still tell the agent about its text.
    assert_eq!(view.hints[0].letter.as_deref(), Some("V"));
    assert!(view.hints[1].letter.is_none());

    // Scan pixels, the same space as every other box in the view.
    assert_eq!(view.hints[4].area, [200, 1000, 1800, 1600]);
}

#[test]
fn every_block_kind_round_trips_through_its_json_name() {
    // The agent sets types by these names, so json_name and from_json_name must agree
    // for all of them.
    for kind in HocrBlockKind::ALL {
        let name = kind.json_name();
        assert_eq!(
            HocrBlockKind::from_json_name(name),
            Some(kind),
            "round trip failed for {name}"
        );
    }
}

// ── CAREA CLUSTERS ───────────────────────────────────────────────────────────

/// The agent-facing view of a page, with no filesystem in the way.
fn view_of(page: &HocrPage) -> dto::PageView {
    let page_ref = pages::PageRef {
        stem: "side-011".to_string(),
        name: "11".to_string(),
        scan: "side-011.jpg".to_string(),
    };
    dto::page_view(
        "book",
        &page_ref,
        false,
        page,
        CropEdges::default(),
        &[],
        &[],
        false,
        false,
    )
}

#[test]
fn page_view_reports_the_carea_clusters_an_agent_merges_from() {
    // The left column cut in two, the right column whole: the commonest thing on a page
    // and the reason this field exists.
    let page = hocr_page(vec![
        carea("block_1_1", 100, 900, vec![paragraph("par_1_1", 200, 3, 60, 48.0)]),
        carea("block_1_2", 100, 900, vec![paragraph("par_1_2", 420, 3, 60, 48.0)]),
        carea("block_1_3", 1100, 1900, vec![paragraph("par_1_3", 200, 6, 60, 48.0)]),
    ]);

    let view = view_of(&page);

    assert_eq!(view.carea_clusters.len(), 2);
    let left = &view.carea_clusters[0];
    assert_eq!(left.label, "cluster1");
    assert_eq!(left.kind, "column");
    assert_eq!(left.carea_ids, vec!["block_1_1", "block_1_2"]);
    assert!(left.contiguous, "they can be merged in one operation");
    assert!(left.between.is_empty());
    assert_eq!(left.gaps.len(), 1);
    // Flush left and right, one line's leading apart: one column, not two areas.
    assert_eq!(left.gaps[0].left_delta, 0);
    assert_eq!(left.gaps[0].right_delta, 0);
    assert_eq!(left.gaps[0].x_overlap, 1.0);
    assert_eq!(left.gaps[0].gap_leading, Some(1.0));

    assert_eq!(view.carea_clusters[1].carea_ids, vec!["block_1_3"]);
}

#[test]
fn a_band_is_reported_apart_from_the_columns_it_crosses() {
    let page = hocr_page(vec![
        carea("band", 100, 1900, vec![paragraph("par_0", 100, 1, 60, 48.0)]),
        carea("left", 100, 900, vec![paragraph("par_1", 300, 3, 60, 48.0)]),
        carea("right", 1100, 1900, vec![paragraph("par_2", 300, 3, 60, 48.0)]),
    ]);

    let view = view_of(&page);

    let labels: Vec<&str> = view
        .carea_clusters
        .iter()
        .map(|c| c.label.as_str())
        .collect();
    assert_eq!(labels, vec!["bands", "cluster1", "cluster2"]);
    assert_eq!(view.carea_clusters[0].kind, "band");
    assert_eq!(view.carea_clusters[0].carea_ids, vec!["band"]);
    // Without the band held apart, these two would be one cluster.
    assert_eq!(view.carea_clusters[1].carea_ids, vec!["left"]);
    assert_eq!(view.carea_clusters[2].carea_ids, vec!["right"]);
}

#[test]
fn a_cluster_interrupted_in_document_order_says_so_in_its_summary() {
    // The right column's carea was emitted between the left column's two, so the left
    // column cannot be merged without reordering the page. The summary has to carry
    // that, since it is the one line an agent may read on its own.
    let page = hocr_page(vec![
        carea("left_top", 100, 900, vec![paragraph("par_1", 200, 3, 60, 48.0)]),
        carea("right", 1100, 1900, vec![paragraph("par_2", 200, 3, 60, 48.0)]),
        carea("left_bottom", 100, 900, vec![paragraph("par_3", 500, 3, 60, 48.0)]),
    ]);

    let view = view_of(&page);
    let left = &view.carea_clusters[0];

    assert_eq!(left.carea_ids, vec!["left_top", "left_bottom"]);
    assert!(!left.contiguous);
    assert_eq!(left.between, vec!["right"]);
    assert!(
        left.summary.contains("not contiguous"),
        "the one-line form must not hide it: {}",
        left.summary
    );
}

// ── HEADING MATCHING ─────────────────────────────────────────────────────────

use super::headings::{self, Action, MatchOpts};

/// A line of real words, so the matcher has something to compare.
fn text_line(id: &str, top: i32, text: &str) -> HocrLine {
    let words = text.split_whitespace().enumerate().map(|(i, w)| HocrWord {
        level: "word".to_string(),
        id: format!("{id}_w{i}"),
        text: w.to_string(),
        wconf: 92,
        ..HocrWord::default()
    });
    HocrLine {
        level: "line".to_string(),
        id: id.to_string(),
        bbox: HocrBbox::new(100, top, 900, top + 40),
        baseline: Some((0.0, -5.0)),
        x_size: Some(48.0),
        words: words.collect(),
        ..HocrLine::default()
    }
}

/// A block whose lines are the given strings, one per line.
fn text_block(id: &str, first_top: i32, texts: &[&str]) -> HocrBlock {
    let lines = texts
        .iter()
        .enumerate()
        .map(|(i, t)| text_line(&format!("{id}_l{i}"), first_top + 60 * i as i32, t))
        .collect();
    block(id, 100, 900, lines)
}

fn opts() -> MatchOpts {
    MatchOpts::default()
}

#[test]
fn normalise_folds_case_and_punctuation_but_keeps_digits_and_danish_letters() {
    assert_eq!(headings::normalise("Kiev-staten — dannelse"), "kiev staten dannelse");
    assert_eq!(headings::normalise("»Landet med byerne«"), "landet med byerne");
    // The digits in a heading like this are the most distinctive thing about it.
    assert_eq!(headings::normalise("Rusland i 1600-tallet"), "rusland i 1600 tallet");
    assert_eq!(headings::normalise("Nomader og grækere"), "nomader og grækere");
}

#[test]
fn the_trailing_folio_number_is_stripped_but_an_interior_one_is_not() {
    assert_eq!(headings::strip_trailing_folio("scenen 11"), "scenen");
    assert_eq!(headings::strip_trailing_folio("krise 1533 47 126"), "krise 1533 47");
    // A heading that is only a number keeps it; stripping would match everything.
    assert_eq!(headings::strip_trailing_folio("1905"), "1905");
}

#[test]
fn joining_lines_undoes_hyphenation_at_the_line_break() {
    let joined = headings::join_lines(&[
        "Novgorods selvstændig-".to_string(),
        "hed og fald".to_string(),
    ]);
    assert_eq!(joined, "Novgorods selvstændighed og fald");

    let plain = headings::join_lines(&["Nomader og".to_string(), "grækere".to_string()]);
    assert_eq!(plain, "Nomader og grækere");
}

#[test]
fn an_ocr_error_costs_a_little_but_does_not_lose_the_match() {
    // This book really does have "fålske" where it means "falske".
    let score = headings::similarity("den fålske dmitrij", "den falske dmitrij");
    assert!(score > 0.9, "one bad character should not hide a match: {score}");
    assert!(headings::similarity("geografi", "statskup") < 0.55);
}

#[test]
fn containment_is_fuzzy_so_a_prefix_does_not_defeat_it() {
    // A hard `contains` test would fail on the misread "econornic".
    let score = headings::containment(
        "chapter 4 macro econornic institutions",
        "macro economic institutions",
    );
    assert!(score > 0.9, "fuzzy containment should still find it: {score}");
}

#[test]
fn a_heading_set_over_two_lines_beats_either_line_alone() {
    let page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![text_block("par_1_1", 100, &["Nomader og", "grækere"])],
    )]);

    let found = headings::scan_page(&page, "Nomader og grækere 15", &opts());
    let best = found.first().expect("a match");
    assert_eq!(best.line_ids, vec!["par_1_1_l0", "par_1_1_l1"]);
    assert!(best.score > 0.95);
    // Both lines are the whole block, so it only needs retyping.
    assert_eq!(best.action, Action::Retype);
}

#[test]
fn a_run_over_two_whole_blocks_reports_both_and_asks_for_a_merge() {
    let page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![
            text_block("par_1_1", 100, &["Moskva-staten"]),
            text_block("par_1_2", 200, &["1242-1598"]),
        ],
    )]);

    let found = headings::scan_page(&page, "Moskva-staten 1242-1598", &opts());
    let best = found.first().expect("a match");
    assert_eq!(best.block_ids, vec!["par_1_1", "par_1_2"]);
    assert_eq!(best.action, Action::MergeBlocks);
}

#[test]
fn a_heading_glued_to_its_body_text_is_reported_as_needing_a_split() {
    let page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![text_block(
            "par_1_1",
            100,
            &[
                "Scenen",
                "Det russiske landskab er fladt",
                "og uden naturlige grænser",
            ],
        )],
    )]);

    let found = headings::scan_page(&page, "Scenen", &opts());
    let best = found.first().expect("a match");
    assert_eq!(best.action, Action::SplitNeeded);
    assert_eq!(best.line_ids, vec!["par_1_1_l0"]);
    // The agent is told what else is in the way, so it can explain the miss.
    assert_eq!(best.sibling_line_ids, vec!["par_1_1_l1", "par_1_1_l2"]);
}

#[test]
fn a_window_never_spans_two_careas() {
    // Two columns. "Mongoler og" ends one, "litauere" starts the other; joining them
    // across the column break would be a reading order no human would accept.
    let page = hocr_page(vec![
        carea("block_1_1", 100, 900, vec![text_block("par_1_1", 100, &["Mongoler og"])]),
        carea("block_1_2", 1000, 1900, vec![text_block("par_1_2", 100, &["litauere"])]),
    ]);

    let found = headings::scan_page(&page, "Mongoler og litauere", &opts());
    assert!(
        found.iter().all(|c| c.block_ids.len() == 1),
        "no candidate may join blocks from different careas"
    );
}

#[test]
fn ignore_leading_lets_a_spoken_guideline_strip_the_books_own_prefix() {
    let page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![text_block("par_1_1", 100, &["Kapitel 4", "Geografi"])],
    )]);

    let mut o = opts();
    o.ignore_leading = vec!["Kapitel".to_string()];
    o.max_lines = 3;

    let found = headings::scan_page(&page, "Geografi", &o);
    let best = found.first().expect("a match");
    assert_eq!(best.prefix_ignored.as_deref(), Some("kapitel 4"));
    assert!(best.score > 0.95);
    assert_eq!(best.line_ids.len(), 2, "the prefix line is part of the heading");
}

#[test]
fn overlapping_readings_of_the_same_place_collapse_to_the_best_one() {
    let page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![text_block("par_1_1", 100, &["Geografi"])],
    )]);

    let found = headings::scan_page(&page, "Geografi", &opts());
    assert_eq!(found.len(), 1, "one place on the page is one candidate");
}

#[test]
fn nothing_resembling_the_target_returns_no_candidates_rather_than_an_error() {
    let page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![text_block("par_1_1", 100, &["Opritjnina"])],
    )]);

    let found = headings::scan_page(&page, "Fredsslutning med Sverige og Polen", &opts());
    assert!(found.is_empty());

    let (verdict, advice) = headings::verdict(&found);
    assert_eq!(verdict, "none");
    assert!(!advice.is_empty(), "a miss must say what to try next");
}

#[test]
fn one_clear_winner_is_unique_and_two_alike_are_ambiguous() {
    let clear = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![
            text_block("par_1_1", 100, &["Kirken"]),
            text_block("par_1_2", 300, &["Statskup"]),
        ],
    )]);
    let (verdict, _) = headings::verdict(&headings::scan_page(&clear, "Kirken", &opts()));
    assert_eq!(verdict, "unique");

    // The same heading twice on one page: a running header and the real thing.
    let twice = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![
            text_block("par_1_1", 100, &["Novgorod"]),
            text_block("par_1_2", 900, &["Novgorod"]),
        ],
    )]);
    let (verdict, advice) = headings::verdict(&headings::scan_page(&twice, "Novgorod", &opts()));
    assert_eq!(verdict, "ambiguous");
    assert!(advice.contains("get_block_image"), "say how to settle it");
}

#[test]
fn a_unique_match_that_needs_splitting_says_so_instead_of_telling_you_to_mark_it() {
    let page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![text_block(
            "par_1_1",
            100,
            &["Hungersnød", "Vinteren 1601 var den koldeste"],
        )],
    )]);

    let found = headings::scan_page(&page, "Hungersnød", &opts());
    let (verdict, advice) = headings::verdict(&found);
    assert_eq!(verdict, "unique");
    assert!(advice.contains("refuses"), "the advice must not say to mark it");
}

// ── AGAINST REAL OCR OUTPUT ──────────────────────────────────────────────────

/// Lifted from `projects/other-project/pages/hocr/side-012/edited.html`: the "Geografi"
/// heading and the paragraph under it, with the real ids, bboxes and `x_size` values.
///
/// Synthetic pages cannot show what Tesseract actually produces — the `x_size` of the
/// heading (52) against the body (45) is the whole reason heading level cannot be ranked
/// by size, and the Danish text is what the normaliser has to survive.
const REAL_HOCR: &str = r#"<!DOCTYPE html>
<html><body>
<div class="ocr_page" id="side-012" title="bbox 0 0 2148 2990">
<div class="ocr_carea" id="block_1_2" title="bbox 1116 1387 2012 2211; flow main">
<p class="ocr_par" id="par_1_8" title="bbox 1123 1387 1327 1438" lang="dan"><span class="ocr_line" id="line_1_66" title="bbox 1123 1387 1327 1438; baseline -0.005 -10; x_size 52; x_descenders 11; x_ascenders 10"><span class="ocrx_word" id="word_1_393" title="bbox 1123 1387 1327 1438; x_wconf 95">Geografi</span>
</span>
</p>
<p class="ocr_par" id="par_1_9" title="bbox 1116 1487 2012 1600" lang="dan"><span class="ocr_line" id="line_1_67" title="bbox 1124 1487 2009 1532; baseline -0.002 -11; x_size 45; x_descenders 11; x_ascenders 12"><span class="ocrx_word" id="word_1_394" title="bbox 1124 1487 1300 1532; x_wconf 94">Det</span>
<span class="ocrx_word" id="word_1_395" title="bbox 1320 1487 1500 1532; x_wconf 94">russiske</span>
<span class="ocrx_word" id="word_1_396" title="bbox 1520 1487 1800 1532; x_wconf 94">landskab</span>
</span>
<span class="ocr_line" id="line_1_68" title="bbox 1124 1545 2009 1590; baseline -0.002 -11; x_size 45; x_descenders 11; x_ascenders 12"><span class="ocrx_word" id="word_1_397" title="bbox 1124 1545 1300 1590; x_wconf 94">er</span>
<span class="ocrx_word" id="word_1_398" title="bbox 1320 1545 1600 1590; x_wconf 94">fladt</span>
</span>
</p>
</div>
</div>
</body></html>"#;

#[test]
fn a_real_heading_from_the_book_is_found_and_needs_only_retyping() {
    let page = crate::hocr_parser::parse(REAL_HOCR, crate::hocr_parser::ParserConfig::default())
        .expect("the fixture parses");

    let found = headings::scan_page(&page, "Geografi 12", &opts());
    let best = found.first().expect("Geografi is on this page");

    assert_eq!(best.block_ids, vec!["par_1_8"]);
    assert_eq!(best.line_ids, vec!["line_1_66"]);
    assert_eq!(best.text, "Geografi");
    assert_eq!(best.action, Action::Retype);
    assert!(best.score > 0.99, "an exact heading should score ~1.0: {}", best.score);

    // The body paragraph below must not be mistaken for the heading.
    assert!(found.iter().all(|c| !c.block_ids.contains(&"par_1_9".to_string())));

    let (verdict, _) = headings::verdict(&found);
    assert_eq!(verdict, "unique");
}

#[test]
fn the_size_features_cannot_tell_the_heading_from_the_body_but_the_match_can() {
    let page = crate::hocr_parser::parse(REAL_HOCR, crate::hocr_parser::ParserConfig::default())
        .expect("the fixture parses");

    // 52 against 45 is a 15% difference -- within the noise of one font, which is why
    // this tool matches text rather than ranking sizes.
    let heading = page.careas[0].blocks[0].lines[0].x_size.unwrap();
    let body = page.careas[0].blocks[1].lines[0].x_size.unwrap();
    assert!((heading / body) < 1.2, "sizes are too close to rank levels by");
}

// ── THE WRITE PATH ───────────────────────────────────────────────────────────

use crate::routes::projects::hocr_edit;
use crate::routes::projects::structure_sync;

#[test]
fn merging_two_blocks_into_a_heading_keeps_every_line_and_records_a_headline() {
    let mut page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![
            text_block("par_1_1", 100, &["Moskva-staten"]),
            text_block("par_1_2", 200, &["1242-1598"]),
            text_block("par_1_3", 400, &["Mongolerne kom fra øst"]),
        ],
    )]);

    let id = hocr_edit::merge_and_retype(
        &mut page,
        &["par_1_1".to_string(), "par_1_2".to_string()],
        HocrBlockKind::Part,
    )
    .expect("consecutive blocks merge");

    assert_eq!(id, "par_1_1");
    assert_eq!(page.careas[0].blocks.len(), 2, "two blocks became one");

    let merged = &page.careas[0].blocks[0];
    assert_eq!(merged.kind, HocrBlockKind::Part);
    assert_eq!(features::block_text(merged), "Moskva-staten 1242-1598");
    // Lines must survive the merge: per-line x_size is how typography is read, and
    // merge_lines would have collapsed these into one.
    assert_eq!(merged.lines.len(), 2);

    let headlines = structure_sync::page_headlines(&page, "49");
    assert_eq!(headlines.headlines.len(), 1);
    assert_eq!(headlines.headlines[0].block_id, "par_1_1");
    // The level reaches the structure database too, not just the block id.
    assert_eq!(headlines.headlines[0].kind, SectionKind::Part);
}

#[test]
fn blocks_that_are_not_consecutive_are_refused_rather_than_silently_reordered() {
    let mut page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![
            text_block("par_1_1", 100, &["Statskup"]),
            text_block("par_1_2", 200, &["Noget helt andet"]),
            text_block("par_1_3", 300, &["Opritjnina"]),
        ],
    )]);

    let err = hocr_edit::merge_and_retype(
        &mut page,
        &["par_1_1".to_string(), "par_1_3".to_string()],
        HocrBlockKind::Section,
    )
    .expect_err("par_1_2 sits between them");
    assert!(err.contains("consecutive"), "the error must say why: {err}");
    // Naming the block in the way is what lets an agent correct itself; the raw
    // (carea, block) indices merge_blocks reports mean nothing to a caller.
    assert!(err.contains("par_1_2"), "the error must name what is in the way: {err}");
    assert!(!err.contains("(0,"), "no internal indices in an agent-facing error: {err}");
}

#[test]
fn only_blocks_can_be_retyped_and_the_error_says_what_was_passed_instead() {
    let page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![text_block("par_1_1", 100, &["Geografi"])],
    )]);

    let err = hocr_edit::resolve_blocks(&page, &["block_1_1".to_string()])
        .map(|_| ())
        .expect_err("a carea is not a block");
    assert!(err.contains("not a block"));

    let err = hocr_edit::resolve_blocks(&page, &["par_9_9".to_string()])
        .map(|_| ())
        .expect_err("no such id");
    assert!(err.contains("No element"));
}

#[test]
fn a_single_block_needs_no_merge_and_is_simply_retyped() {
    let mut page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![text_block("par_1_1", 100, &["Scenen"])],
    )]);

    let id = hocr_edit::merge_and_retype(
        &mut page,
        &["par_1_1".to_string()],
        HocrBlockKind::Chapter,
    )
    .expect("one block is enough");

    assert_eq!(id, "par_1_1");
    assert_eq!(page.careas[0].blocks[0].kind, HocrBlockKind::Chapter);
}

#[test]
fn a_body_line_that_merely_mentions_the_word_does_not_score_as_the_heading() {
    // Taken from a real run against other-project: page 11 carries the line "geografi
    // på den ene side og menneskets" in its body text, and the heading "Geografi" is on
    // page 12. Containment alone scored the body line 1.000, because the word really is
    // inside it, and the true heading had to share first place with it.
    let page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![
            text_block("par_1_1", 100, &["geografi på den ene side og menneskets"]),
            text_block("par_1_2", 300, &["Geografi"]),
        ],
    )]);

    let found = headings::scan_page(&page, "Geografi 12", &opts());
    let best = found.first().expect("the real heading");
    assert_eq!(best.block_ids, vec!["par_1_2"]);
    assert_eq!(best.action, Action::Retype);

    let body = found.iter().find(|c| c.block_ids == vec!["par_1_1"]);
    if let Some(body) = body {
        assert!(
            body.score < best.score - 0.08,
            "the body line must not be a serious rival: {} vs {}",
            body.score,
            best.score
        );
    }

    let (verdict, _) = headings::verdict(&found);
    assert_eq!(verdict, "unique", "one heading on the page means one answer");
}

#[test]
fn a_books_own_numbering_in_front_of_a_title_still_scores_as_a_match() {
    // The other side of the same coin: surplus text is penalised, but a heading that
    // carries its own number must stay findable even when ignore_leading was not given.
    let page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![text_block("par_1_1", 100, &["4 Macro economic institutions"])],
    )]);

    let found = headings::scan_page(&page, "Macro economic institutions", &opts());
    let best = found.first().expect("the heading, numbered as the book sets it");
    assert_eq!(best.block_ids, vec!["par_1_1"]);
    assert!(best.score > 0.82, "a short prefix must not sink it: {}", best.score);
}

// ── LAYOUTS ──────────────────────────────────────────────────────────────────

/// Minimal scratch projects directory, removed on drop.
///
/// Same shape as the one in `structure_sync::tests`: a dev-dependency on tempfile buys
/// too little to be worth adding.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "aethergraph-mcp-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Scratch(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn layout(name: &str, description: Option<&str>) -> crate::hocr_parser::LayoutSchema {
    crate::hocr_parser::LayoutSchema {
        name: name.to_string(),
        description: description.map(|d| d.to_string()),
        color: None,
    }
}

fn flow(name: &str, description: Option<&str>) -> crate::hocr_parser::FlowSchema {
    crate::hocr_parser::FlowSchema {
        name: name.to_string(),
        description: description.map(|d| d.to_string()),
        is_default: false,
        color: None,
    }
}

/// A two-column page, neither column assigned to a layout yet.
fn two_column_hocr() -> HocrPage {
    hocr_page(vec![
        carea("block_1_1", 100, 900, vec![paragraph("par_1_1", 200, 3, 60, 48.0)]),
        carea("block_1_2", 1100, 1900, vec![paragraph("par_1_2", 200, 3, 60, 48.0)]),
    ])
}

/// Write a one-page project to disk and return state pointed at it.
///
/// The page is written as `original.html`, so a tool that writes produces `edited.html`
/// beside it and the two can be told apart.
fn scratch_project(
    scratch: &Scratch,
    layouts: Vec<crate::hocr_parser::LayoutSchema>,
    page: &HocrPage,
) -> crate::state::AppState {
    scratch_project_with_flows(scratch, layouts, vec![], page)
}

/// [`scratch_project`] for the flow tools, which need the project to declare flows as
/// well. The layout tests outnumber these by a long way, so they keep the short name.
fn scratch_project_with_flows(
    scratch: &Scratch,
    layouts: Vec<crate::hocr_parser::LayoutSchema>,
    flows: Vec<crate::hocr_parser::FlowSchema>,
    page: &HocrPage,
) -> crate::state::AppState {
    let projects_dir = scratch.0.clone();
    let mut proj = project("book", "A Book");
    proj.layouts = layouts;
    proj.flows = flows;
    storage::write_project(&projects_dir, "book", &proj).unwrap();

    let db = PageDb {
        pages: vec![Page {
            index: 0,
            name: "11".to_string(),
            scan: "side-011.jpg".to_string(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let pagedb = storage::pagedb_path(&projects_dir, "book");
    std::fs::create_dir_all(pagedb.parent().unwrap()).unwrap();
    storage::save_page_db(&pagedb, &db).unwrap();

    storage::save_hocr_original(&projects_dir, "book", "side-011.jpg", &page.to_hocr_html())
        .unwrap();

    crate::state::AppState::for_tests(projects_dir)
}

/// One carea, assigned on its own: the shape most of these tests want.
fn assignment(carea_id: &str, layout: &str) -> super::LayoutAssignment {
    group(&[carea_id], layout, false)
}

/// A group of careas, optionally merged into one.
fn group(carea_ids: &[&str], layout: &str, merge: bool) -> super::LayoutAssignment {
    super::LayoutAssignment {
        carea_ids: carea_ids.iter().map(|id| id.to_string()).collect(),
        layout: layout.to_string(),
        merge: Some(merge),
    }
}

fn assign_args(assignments: Vec<super::LayoutAssignment>, reassign: Option<bool>) -> super::AssignLayoutsArgs {
    super::AssignLayoutsArgs {
        machine_name: "book".to_string(),
        page: "side-011".to_string(),
        assignments,
        reassign,
    }
}

/// One carea, assigned to a flow on its own.
fn flow_assignment(carea_id: &str, flow: &str) -> super::FlowAssignment {
    flow_group(&[carea_id], flow, false)
}

/// A group of careas sharing a flow, optionally merged into one.
fn flow_group(carea_ids: &[&str], flow: &str, merge: bool) -> super::FlowAssignment {
    super::FlowAssignment {
        carea_ids: carea_ids.iter().map(|id| id.to_string()).collect(),
        flow: flow.to_string(),
        merge: Some(merge),
    }
}

fn flow_assign_args(
    assignments: Vec<super::FlowAssignment>,
    reassign: Option<bool>,
) -> super::AssignFlowsArgs {
    super::AssignFlowsArgs {
        machine_name: "book".to_string(),
        page: "side-011".to_string(),
        assignments,
        reassign,
    }
}

/// A two-column page whose left column the recogniser cut in two: the shape a merge is
/// for. Document order runs down the left column, then the right.
fn split_column_hocr() -> HocrPage {
    hocr_page(vec![
        carea("block_1_1", 100, 900, vec![paragraph("par_1_1", 200, 3, 60, 48.0)]),
        carea("block_1_2", 100, 900, vec![paragraph("par_1_2", 420, 3, 60, 48.0)]),
        carea("block_1_3", 1100, 1900, vec![paragraph("par_1_3", 200, 6, 60, 48.0)]),
    ])
}

/// Which careas are left on the page, by id and in document order.
fn careas_on_disk(state: &crate::state::AppState) -> Vec<String> {
    let path = storage::hocr_active_path(&state.projects_dir, "book", "side-011").unwrap();
    let html = std::fs::read_to_string(path).unwrap();
    let page = crate::hocr_parser::parse(&html, crate::hocr_parser::ParserConfig::default())
        .expect("the page we just wrote");
    page.careas.into_iter().map(|c| c.id).collect()
}

/// Has anything been written? `scratch_project` writes only `original.html`, so an
/// `edited.html` appearing is proof a tool wrote.
fn has_been_written(state: &crate::state::AppState) -> bool {
    storage::has_edits(&state.projects_dir, "book", "side-011.jpg")
}

/// The layout each carea carries, as it stands on disk.
fn layouts_on_disk(state: &crate::state::AppState) -> Vec<Option<String>> {
    let path = storage::hocr_active_path(&state.projects_dir, "book", "side-011").unwrap();
    let html = std::fs::read_to_string(path).unwrap();
    let page = crate::hocr_parser::parse(&html, crate::hocr_parser::ParserConfig::default())
        .expect("the page we just wrote");
    page.careas.into_iter().map(|c| c.layout).collect()
}

/// The flow each carea carries, as it stands on disk.
fn flows_on_disk(state: &crate::state::AppState) -> Vec<Option<String>> {
    let path = storage::hocr_active_path(&state.projects_dir, "book", "side-011").unwrap();
    let html = std::fs::read_to_string(path).unwrap();
    let page = crate::hocr_parser::parse(&html, crate::hocr_parser::ParserConfig::default())
        .expect("the page we just wrote");
    page.careas.into_iter().map(|c| c.flow).collect()
}

#[test]
fn get_project_hands_the_agent_each_layouts_description() {
    let mut proj = project("book", "A Book");
    proj.layouts = vec![
        layout("column1", Some("the left column of the text block")),
        // Clearing the field in the UI leaves "" behind rather than removing the key.
        layout("column2", Some("   ")),
        layout("left_margin", None),
    ];

    let detail = dto::detail(proj, 1, 1);

    assert_eq!(detail.layouts.len(), 3);
    assert_eq!(detail.layouts[0].name, "column1");
    assert_eq!(
        detail.layouts[0].description.as_deref(),
        Some("the left column of the text block")
    );
    assert_eq!(
        detail.layouts[1].description, None,
        "a blank description must look the same as none, or the agent treats whitespace \
         as an area description"
    );
    assert_eq!(detail.layouts[2].description, None);
}

#[test]
fn a_page_reports_its_crop_rectangle_so_position_is_judged_against_the_printed_page() {
    let page = two_column_hocr();
    let page_ref = pages::PageRef {
        stem: "side-011".to_string(),
        name: "11".to_string(),
        scan: "side-011.jpg".to_string(),
    };

    let uncropped = dto::page_view(
        "book",
        &page_ref,
        false,
        &page,
        CropEdges::default(),
        &[],
        &[],
        false,
        false,
    );
    assert_eq!(
        uncropped.crop, None,
        "no crop set must stay distinguishable from a crop covering the whole scan"
    );

    let cropped = dto::page_view(
        "book",
        &page_ref,
        false,
        &page,
        CropEdges { left: 50, top: 30, right: 100, bottom: 60 },
        &[],
        &[],
        false,
        false,
    );
    assert_eq!(cropped.page_bbox, [0, 0, 2000, 3000]);
    assert_eq!(
        cropped.crop,
        Some([50, 30, 1900, 2940]),
        "insets must come back as absolute coordinates in the same space as the bboxes"
    );
}

#[test]
fn crop_insets_that_swallow_the_page_report_nothing_rather_than_an_inverted_rectangle() {
    let page = two_column_hocr();
    let page_ref = pages::PageRef {
        stem: "side-011".to_string(),
        name: "11".to_string(),
        scan: "side-011.jpg".to_string(),
    };

    let view = dto::page_view(
        "book",
        &page_ref,
        false,
        &page,
        CropEdges { left: 1500, top: 0, right: 1500, bottom: 0 },
        &[],
        &[],
        false,
        false,
    );

    assert_eq!(view.crop, None);
}

#[tokio::test]
async fn assigning_layouts_writes_them_onto_the_careas() {
    let scratch = Scratch::new("assign");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column")), layout("column2", Some("right column"))],
        &two_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_layouts(Parameters(assign_args(
            vec![
                assignment("block_1_1", "column1"),
                assignment("block_1_2", "column2"),
            ],
            None,
        )))
        .await
        .expect("both careas match a layout")
        .0;

    assert!(result.changed);
    assert_eq!(result.assigned.len(), 2);
    assert!(result.skipped.is_empty());
    assert!(
        result.unassigned_carea_ids.is_empty(),
        "a page with every carea assigned is finished"
    );
    assert_eq!(result.name, "11", "talk to the user in printed page numbers");
    assert_eq!(
        layouts_on_disk(&state),
        vec![Some("column1".to_string()), Some("column2".to_string())]
    );
}

#[tokio::test]
async fn a_carea_left_undecided_comes_back_named_as_unassigned() {
    let scratch = Scratch::new("partial");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column"))],
        &two_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_layouts(Parameters(assign_args(
            vec![assignment("block_1_1", "column1")],
            None,
        )))
        .await
        .expect("assigning one carea is allowed")
        .0;

    assert!(result.changed);
    assert_eq!(result.unassigned_carea_ids, vec!["block_1_2"]);
    assert!(
        result.warnings.iter().any(|w| w.contains("not finished")),
        "the agent must be told the page is not done: {:?}",
        result.warnings
    );
}

#[tokio::test]
async fn an_existing_layout_is_left_alone_by_default() {
    // The user assigns layouts by hand too, so the default must not be able to undo
    // their work. This is the test that matters most in this file.
    let scratch = Scratch::new("keep");
    let mut page = two_column_hocr();
    page.careas[0].layout = Some("left_margin".to_string());
    let state = scratch_project(
        &scratch,
        vec![
            layout("column1", Some("left column")),
            layout("left_margin", Some("marginal notes")),
        ],
        &page,
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_layouts(Parameters(assign_args(
            vec![assignment("block_1_1", "column1")],
            None,
        )))
        .await
        .expect("a clash with an existing layout is reported, not refused")
        .0;

    assert!(!result.changed, "nothing may be written");
    assert!(result.assigned.is_empty());
    assert_eq!(result.skipped.len(), 1);
    assert_eq!(result.skipped[0].carea_id, "block_1_1");
    assert_eq!(result.skipped[0].kept, "left_margin");
    assert_eq!(result.skipped[0].requested.as_deref(), Some("column1"));
    assert_eq!(
        layouts_on_disk(&state)[0],
        Some("left_margin".to_string()),
        "the user's own assignment must survive the run"
    );
}

#[tokio::test]
async fn reassign_replaces_an_existing_layout() {
    let scratch = Scratch::new("reassign");
    let mut page = two_column_hocr();
    page.careas[0].layout = Some("left_margin".to_string());
    let state = scratch_project(
        &scratch,
        vec![
            layout("column1", Some("left column")),
            layout("left_margin", Some("marginal notes")),
        ],
        &page,
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_layouts(Parameters(assign_args(
            vec![assignment("block_1_1", "column1")],
            Some(true),
        )))
        .await
        .expect("the user asked for existing assignments to be changed")
        .0;

    assert!(result.changed);
    assert!(result.skipped.is_empty());
    assert_eq!(layouts_on_disk(&state)[0], Some("column1".to_string()));
}

#[tokio::test]
async fn clearing_an_assigned_carea_also_needs_reassign() {
    let scratch = Scratch::new("clear");
    let mut page = two_column_hocr();
    page.careas[0].layout = Some("column1".to_string());
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column"))],
        &page,
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let kept = mcp
        .assign_layouts(Parameters(assign_args(
            vec![assignment("block_1_1", "")],
            None,
        )))
        .await
        .expect("clearing is reported like any other clash")
        .0;

    assert!(!kept.changed, "clearing is a change like any other");
    assert_eq!(kept.skipped.len(), 1);
    assert_eq!(kept.skipped[0].requested, None);
    assert_eq!(layouts_on_disk(&state)[0], Some("column1".to_string()));

    let cleared = mcp
        .assign_layouts(Parameters(assign_args(
            vec![assignment("block_1_1", "")],
            Some(true),
        )))
        .await
        .expect("with reassign the clear goes through")
        .0;

    assert!(cleared.changed);
    assert_eq!(cleared.assigned[0].layout, None);
    assert_eq!(layouts_on_disk(&state)[0], None);
}

#[tokio::test]
async fn assigning_the_layout_a_carea_already_has_writes_nothing() {
    // A second pass over a page that is already right should look quiet, not contested:
    // the carea is neither changed nor in the way.
    let scratch = Scratch::new("noop");
    let mut page = two_column_hocr();
    page.careas[0].layout = Some("column1".to_string());
    page.careas[1].layout = Some("column2".to_string());
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column")), layout("column2", Some("right column"))],
        &page,
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_layouts(Parameters(assign_args(
            vec![
                assignment("block_1_1", "column1"),
                assignment("block_1_2", "column2"),
            ],
            None,
        )))
        .await
        .expect("re-stating what is already true is not an error")
        .0;

    assert!(!result.changed);
    assert!(result.assigned.is_empty());
    assert!(
        result.skipped.is_empty(),
        "asking for the layout a carea already has is not a clash"
    );
    assert!(result.unassigned_carea_ids.is_empty());
    assert!(
        !storage::hocr_edited_path(&state.projects_dir, "book", "side-011").exists(),
        "a no-op must not create an edited copy, which would make the page read as edited"
    );
}

#[tokio::test]
async fn an_invented_layout_name_is_refused_with_the_real_ones() {
    let scratch = Scratch::new("badname");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column")), layout("column2", Some("right column"))],
        &two_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_layouts(Parameters(assign_args(
            vec![assignment("block_1_1", "middle_column")],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("layout names are the user's own and cannot be invented");

    let message = err.message.to_string();
    assert!(message.contains("middle_column"), "{message}");
    assert!(message.contains("column1"), "name the real ones: {message}");
    assert!(message.contains("column2"), "{message}");
    assert_eq!(
        layouts_on_disk(&state),
        vec![None, None],
        "a refused call must change nothing"
    );
}

#[tokio::test]
async fn one_bad_carea_id_leaves_the_whole_page_untouched() {
    let scratch = Scratch::new("badid");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column")), layout("column2", Some("right column"))],
        &two_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_layouts(Parameters(assign_args(
            vec![
                assignment("block_1_1", "column1"),
                assignment("block_9_9", "column2"),
            ],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("an id that is not on the page is the caller's mistake");

    let message = err.message.to_string();
    assert!(message.contains("block_9_9"), "name the offending id: {message}");
    assert_eq!(
        layouts_on_disk(&state),
        vec![None, None],
        "half a page assigned is worse than none"
    );
}

#[tokio::test]
async fn a_block_id_is_refused_as_not_being_a_carea() {
    let scratch = Scratch::new("blockid");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column"))],
        &two_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_layouts(Parameters(assign_args(
            vec![assignment("par_1_1", "column1")],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("layouts belong to careas, not blocks");

    let message = err.message.to_string();
    assert!(message.contains("par_1_1"), "{message}");
    assert!(message.contains("not a carea"), "{message}");
}

#[tokio::test]
async fn the_same_carea_twice_is_refused_as_ambiguous() {
    let scratch = Scratch::new("dup");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column")), layout("column2", Some("right column"))],
        &two_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_layouts(Parameters(assign_args(
            vec![
                assignment("block_1_1", "column1"),
                assignment("block_1_1", "column2"),
            ],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("two layouts for one carea has no obvious winner");

    assert!(err.message.to_string().contains("block_1_1"));
    assert_eq!(layouts_on_disk(&state), vec![None, None]);
}

#[tokio::test]
async fn a_project_without_layouts_sends_the_agent_back_to_the_user() {
    let scratch = Scratch::new("nolayouts");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_layouts(Parameters(assign_args(
            vec![assignment("block_1_1", "column1")],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("there is nothing to assign careas to");

    let message = err.message.to_string();
    assert!(message.contains("no layouts"), "{message}");
    assert!(
        message.contains("Overview"),
        "say where the user sets them up: {message}"
    );
}

#[tokio::test]
async fn assigning_a_page_points_the_users_view_at_it() {
    let scratch = Scratch::new("focus");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column"))],
        &two_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_layouts(Parameters(assign_args(
            vec![assignment("block_1_1", "column1")],
            None,
        )))
        .await
        .expect("one carea assigned")
        .0;

    let focus = state.agent_focus.read().unwrap().clone().expect("a focus was set");
    assert_eq!(focus.stem, "side-011");
    assert_eq!(
        focus.mode, "assist",
        "assist is the mode built for layout work across pages"
    );
    assert_eq!(result.folio_url, "/projects/book/folios/assist/side-011");
}

#[test]
fn a_layout_description_survives_a_toml_round_trip() {
    // project.toml is TOML, where a plain value may not follow a table inside the same
    // [[layouts]] entry. Declaring description after color would serialise but fail to
    // write, so this guards the field order rather than the serde attributes.
    let mut proj = project("book", "A Book");
    proj.layouts = vec![
        layout("column1", Some("the left column of the text block")),
        layout("column2", None),
    ];

    let text = toml::to_string(&proj).expect("a project with described layouts must save");
    let back: Project = toml::from_str(&text).expect("and load again");

    assert_eq!(
        back.layouts[0].description.as_deref(),
        Some("the left column of the text block")
    );
    assert_eq!(back.layouts[1].description, None);
}

#[test]
fn a_project_toml_written_before_descriptions_existed_still_loads() {
    let text = "\
name = \"A Book\"
machine_name = \"book\"

[[layouts]]
name = \"column1\"

[layouts.color]
base_color = \"#ff0000\"
";

    let proj: Project = toml::from_str(text).expect("old projects must keep opening");

    assert_eq!(proj.layouts[0].name, "column1");
    assert_eq!(proj.layouts[0].description, None);
}

#[test]
fn has_edits_is_about_differing_from_the_ocr_output_not_about_being_unwritten() {
    // Both files it compares are on disk. The name used to say "unsaved", which this
    // pins as wrong: nothing here is pending, and an edited copy identical to the
    // original counts as no edits at all.
    let scratch = Scratch::new("hasedits");
    let state = scratch_project(
        &scratch,
        vec![layout("col1", Some("left column"))],
        &two_column_hocr(),
    );
    let dir = &state.projects_dir;

    assert!(
        !storage::has_edits(dir, "book", "side-011.jpg"),
        "a page straight out of OCR has no edits"
    );

    let original =
        std::fs::read_to_string(storage::hocr_original_path(dir, "book", "side-011.jpg")).unwrap();
    storage::save_hocr_edited(dir, "book", "side-011.jpg", &original).unwrap();
    assert!(
        !storage::has_edits(dir, "book", "side-011.jpg"),
        "an edited copy identical to the original is not an edit, which is what makes \
         restoring a page clear the flag"
    );

    let changed = original.replace("bbox 1100 200 1900 360", "bbox 1100 200 1900 400");
    assert_ne!(changed, original, "the fixture must actually differ");
    storage::save_hocr_edited(dir, "book", "side-011.jpg", &changed).unwrap();
    assert!(
        storage::has_edits(dir, "book", "side-011.jpg"),
        "a page that differs from its OCR output has edits"
    );
}

// ── MERGING WHILE ASSIGNING ──────────────────────────────────────────────────

#[tokio::test]
async fn merging_a_column_leaves_one_carea_carrying_the_layout() {
    let scratch = Scratch::new("merge-column");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column")), layout("column2", Some("right column"))],
        &split_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_layouts(Parameters(assign_args(
            vec![
                group(&["block_1_1", "block_1_2"], "column1", true),
                group(&["block_1_3"], "column2", false),
            ],
            None,
        )))
        .await
        .expect("the two left careas are consecutive")
        .0;

    assert!(result.changed);
    assert_eq!(result.merged.len(), 1);
    let merged = &result.merged[0];
    assert_eq!(merged.carea_id, "block_1_1", "the first in document order survives");
    assert_eq!(merged.merged_from, vec!["block_1_2"]);
    assert_eq!(merged.layout, Some("column1".to_string()));
    assert!(merged.dropped_layouts.is_empty());
    assert!(merged.dropped_flows.is_empty());

    // The merged group reports itself under `merged`, so it must not also show up here.
    assert_eq!(result.assigned.len(), 1);
    assert_eq!(result.assigned[0].carea_id, "block_1_3");

    assert_eq!(careas_on_disk(&state), vec!["block_1_1", "block_1_3"]);
    assert_eq!(
        layouts_on_disk(&state),
        vec![Some("column1".to_string()), Some("column2".to_string())]
    );
    assert!(
        result.unassigned_carea_ids.is_empty(),
        "unassigned is counted after the merge, not before"
    );
}

#[tokio::test]
async fn a_merge_warns_that_the_ids_it_consumed_are_now_stale() {
    let scratch = Scratch::new("merge-stale");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column"))],
        &split_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_layouts(Parameters(assign_args(
            vec![group(&["block_1_1", "block_1_2"], "column1", true)],
            None,
        )))
        .await
        .expect("a consecutive group")
        .0;

    // Stale ids are the way an agent loop goes wrong on this codebase, so the result has
    // to say it out loud rather than leaving it to be inferred from merged_from.
    assert!(
        result.warnings.iter().any(|w| w.contains("stale")),
        "warnings: {:?}",
        result.warnings
    );
}

#[tokio::test]
async fn a_group_that_is_not_consecutive_refuses_the_whole_call_and_names_what_is_between() {
    let scratch = Scratch::new("merge-gap");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column"))],
        &split_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    // block_1_3 is emitted between them, so merging these two would reorder the page.
    let err = mcp
        .assign_layouts(Parameters(assign_args(
            vec![group(&["block_1_1", "block_1_3"], "column1", true)],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("block_1_2 sits between them");

    let message = err.message.to_string();
    assert!(message.contains("consecutive"), "must say why: {message}");
    assert!(
        message.contains("block_1_2"),
        "must name what is in the way, which is what lets an agent correct itself: \
         {message}"
    );
    assert!(!has_been_written(&state), "a refused call writes nothing");
}

#[tokio::test]
async fn one_bad_group_leaves_an_earlier_mergeable_group_untouched() {
    // The atomicity test. The first entry is a perfectly good merge; the second is not.
    // Nothing at all may reach the disk, or the agent is left looking at a page that is
    // half-way through a decision it did not make.
    let scratch = Scratch::new("merge-atomic");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left")), layout("column2", Some("right"))],
        &hocr_page(vec![
            carea("block_1_1", 100, 900, vec![paragraph("par_1_1", 200, 3, 60, 48.0)]),
            carea("block_1_2", 100, 900, vec![paragraph("par_1_2", 420, 3, 60, 48.0)]),
            carea("block_1_3", 1100, 1900, vec![paragraph("par_1_3", 200, 3, 60, 48.0)]),
            carea("block_1_4", 1100, 1900, vec![paragraph("par_1_4", 620, 3, 60, 48.0)]),
        ]),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_layouts(Parameters(assign_args(
            vec![
                group(&["block_1_1", "block_1_2"], "column1", true),
                group(&["block_1_2", "block_1_4"], "column2", true),
            ],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("block_1_2 is claimed twice");

    assert!(err.message.contains("twice"), "{}", err.message);
    assert!(!has_been_written(&state), "the good merge must not have happened");
}

#[tokio::test]
async fn careas_merged_in_one_group_do_not_disturb_a_later_groups_ids() {
    // The index-shift test. Merging the left column removes a carea and shifts every
    // index after it, so the second group must be resolved by id against the page as it
    // stands, not against the indices read at the start.
    let scratch = Scratch::new("merge-shift");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left")), layout("column2", Some("right"))],
        &hocr_page(vec![
            carea("block_1_1", 100, 900, vec![paragraph("par_1_1", 200, 3, 60, 48.0)]),
            carea("block_1_2", 100, 900, vec![paragraph("par_1_2", 420, 3, 60, 48.0)]),
            carea("block_1_3", 1100, 1900, vec![paragraph("par_1_3", 200, 3, 60, 48.0)]),
            carea("block_1_4", 1100, 1900, vec![paragraph("par_1_4", 620, 3, 60, 48.0)]),
        ]),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_layouts(Parameters(assign_args(
            vec![
                group(&["block_1_1", "block_1_2"], "column1", true),
                group(&["block_1_3", "block_1_4"], "column2", true),
            ],
            None,
        )))
        .await
        .expect("both groups are consecutive")
        .0;

    assert_eq!(result.merged.len(), 2);
    assert_eq!(careas_on_disk(&state), vec!["block_1_1", "block_1_3"]);
    assert_eq!(
        layouts_on_disk(&state),
        vec![Some("column1".to_string()), Some("column2".to_string())],
        "the second group's layout landed on the right carea despite the shift"
    );
}

#[tokio::test]
async fn a_member_carrying_a_different_layout_refuses_the_merge_unless_reassign_is_passed() {
    let scratch = Scratch::new("merge-conflict");
    let mut page = split_column_hocr();
    // Somebody — quite possibly the user, by hand — already placed this one elsewhere.
    page.careas[1].layout = Some("column2".to_string());
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left")), layout("column2", Some("right"))],
        &page,
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_layouts(Parameters(assign_args(
            vec![group(&["block_1_1", "block_1_2"], "column1", true)],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("the merge would discard column2");

    let message = err.message.to_string();
    assert!(message.contains("block_1_2"), "{message}");
    assert!(message.contains("column2"), "{message}");
    assert!(!has_been_written(&state));

    // Said explicitly, it goes through, and reports what it threw away.
    let result = mcp
        .assign_layouts(Parameters(assign_args(
            vec![group(&["block_1_1", "block_1_2"], "column1", true)],
            Some(true),
        )))
        .await
        .expect("reassign authorises it")
        .0;

    assert_eq!(result.merged[0].dropped_layouts, vec!["column2"]);
    assert_eq!(careas_on_disk(&state), vec!["block_1_1", "block_1_3"]);
}

#[tokio::test]
async fn members_in_different_flows_refuse_the_merge_unless_reassign_is_passed() {
    let scratch = Scratch::new("merge-flows");
    let mut page = split_column_hocr();
    page.careas[0].flow = Some("main".to_string());
    page.careas[1].flow = Some("notes".to_string());
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left"))],
        &page,
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_layouts(Parameters(assign_args(
            vec![group(&["block_1_1", "block_1_2"], "column1", true)],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("two reading streams are not one area");

    let message = err.message.to_string();
    assert!(message.contains("notes"), "name the flows at stake: {message}");
    assert!(!has_been_written(&state));

    let result = mcp
        .assign_layouts(Parameters(assign_args(
            vec![group(&["block_1_1", "block_1_2"], "column1", true)],
            Some(true),
        )))
        .await
        .expect("reassign authorises it")
        .0;

    // The survivor keeps `main`; `notes` is gone and has to be said out loud.
    assert_eq!(result.merged[0].dropped_flows, vec!["notes"]);
    assert!(
        result.warnings.iter().any(|w| w.contains("notes")),
        "warnings: {:?}",
        result.warnings
    );
}

#[tokio::test]
async fn a_group_without_merge_assigns_the_layout_to_every_carea_in_it() {
    let scratch = Scratch::new("group-no-merge");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column"))],
        &split_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_layouts(Parameters(assign_args(
            vec![group(&["block_1_1", "block_1_2"], "column1", false)],
            None,
        )))
        .await
        .expect("assigning several careas at once is not a merge")
        .0;

    assert!(result.merged.is_empty());
    assert_eq!(result.assigned.len(), 2);
    assert_eq!(
        careas_on_disk(&state),
        vec!["block_1_1", "block_1_2", "block_1_3"],
        "nothing was merged"
    );
}

#[tokio::test]
async fn a_single_carea_group_with_merge_true_is_just_an_assignment() {
    let scratch = Scratch::new("merge-of-one");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column"))],
        &split_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_layouts(Parameters(assign_args(
            vec![group(&["block_1_1"], "column1", true)],
            None,
        )))
        .await
        .expect("one carea has nothing to merge with")
        .0;

    assert!(result.merged.is_empty());
    assert_eq!(result.assigned.len(), 1);
    assert_eq!(careas_on_disk(&state).len(), 3);
}

#[tokio::test]
async fn an_entry_naming_no_careas_is_refused_before_the_page_is_read() {
    let scratch = Scratch::new("empty-group");
    let state = scratch_project(
        &scratch,
        vec![layout("column1", Some("left column"))],
        &split_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_layouts(Parameters(assign_args(
            vec![
                assignment("block_1_1", "column1"),
                group(&[], "column1", false),
            ],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("an entry about no careas says nothing");

    assert!(err.message.contains("no careas"), "{}", err.message);
    assert!(!has_been_written(&state));
}

// ── FLOWS ────────────────────────────────────────────────────────────────────

#[test]
fn get_project_hands_the_agent_each_flows_description() {
    let mut proj = project("book", "A Book");
    proj.flows = vec![
        flow("main", Some("the body text of the page")),
        // Clearing the field in the UI leaves "" behind rather than removing the key.
        flow("notes", Some("   ")),
        flow("captions", None),
    ];

    let detail = dto::detail(proj, 1, 1);

    assert_eq!(detail.flows.len(), 3);
    assert_eq!(detail.flows[0].name, "main");
    assert_eq!(
        detail.flows[0].description.as_deref(),
        Some("the body text of the page")
    );
    assert_eq!(
        detail.flows[1].description, None,
        "a blank description must look the same as none, or the agent treats whitespace \
         as a description of a reading stream"
    );
    assert_eq!(detail.flows[2].description, None);
}

/// The TOML field-order guard.
///
/// `color` serialises as a sub-table inside `[[flows]]` and `[[layouts]]`, and TOML
/// rejects a plain value written after a table, so a description declared below `color`
/// would make `project.toml` unwritable. This test is what catches that, and it is the
/// reason for the ordering comments on both schemas.
#[test]
fn flow_and_layout_descriptions_survive_a_round_trip_through_project_toml() {
    let scratch = Scratch::new("toml-round-trip");
    let projects_dir = scratch.0.clone();
    let mut proj = project("book", "A Book");
    proj.flows = vec![
        flow("main", Some("the body text")),
        flow("notes", None),
    ];
    proj.layouts = vec![layout("column1", Some("the left column"))];
    // A colour on at least one of each, since it is the sub-table that forces the order.
    proj.flows[0].color = Some(crate::hocr_parser::ColorSpecification::default());
    proj.layouts[0].color = Some(crate::hocr_parser::ColorSpecification::default());

    storage::write_project(&projects_dir, "book", &proj).expect("the project must save");
    let read_back = storage::read_project(&projects_dir, "book").expect("and load again");

    assert_eq!(
        read_back.flows[0].description.as_deref(),
        Some("the body text")
    );
    assert_eq!(read_back.flows[1].description, None);
    assert_eq!(
        read_back.layouts[0].description.as_deref(),
        Some("the left column")
    );
}

#[tokio::test]
async fn assigning_flows_writes_them_onto_the_careas() {
    let scratch = Scratch::new("assign-flow");
    let state = scratch_project_with_flows(
        &scratch,
        vec![],
        vec![flow("main", Some("body text")), flow("notes", Some("footnotes"))],
        &two_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![
                flow_assignment("block_1_1", "main"),
                flow_assignment("block_1_2", "notes"),
            ],
            None,
        )))
        .await
        .expect("both careas match a flow")
        .0;

    assert!(result.changed);
    assert_eq!(result.assigned.len(), 2);
    assert!(result.skipped.is_empty());
    assert!(
        result.unassigned_carea_ids.is_empty(),
        "a page with every carea assigned is finished"
    );
    assert_eq!(result.name, "11", "talk to the user in printed page numbers");
    assert_eq!(
        flows_on_disk(&state),
        vec![Some("main".to_string()), Some("notes".to_string())]
    );
}

#[tokio::test]
async fn a_project_with_no_flows_refuses_rather_than_inventing_one() {
    let scratch = Scratch::new("no-flows");
    let state = scratch_project_with_flows(&scratch, vec![], vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![flow_assignment("block_1_1", "main")],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("there is nothing to assign to");

    let message = err.message.to_string();
    assert!(
        message.contains("Overview"),
        "point the agent at where the user sets them up: {message}"
    );
    assert!(!has_been_written(&state));
}

#[tokio::test]
async fn an_unknown_flow_name_refuses_the_whole_call() {
    let scratch = Scratch::new("bad-flow");
    let state = scratch_project_with_flows(
        &scratch,
        vec![],
        vec![flow("main", Some("body text"))],
        &two_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![
                flow_assignment("block_1_1", "main"),
                flow_assignment("block_1_2", "sidebar"),
            ],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("'sidebar' is not one of the user's flows");

    let message = err.message.to_string();
    assert!(message.contains("sidebar"), "{message}");
    assert!(
        message.contains("main"),
        "list what the flows actually are: {message}"
    );
    assert!(
        !has_been_written(&state),
        "the good entry must not have been applied either"
    );
}

#[tokio::test]
async fn a_carea_named_twice_in_flow_assignments_is_refused() {
    let scratch = Scratch::new("flow-twice");
    let state = scratch_project_with_flows(
        &scratch,
        vec![],
        vec![flow("main", Some("body")), flow("notes", Some("footnotes"))],
        &two_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![
                flow_assignment("block_1_1", "main"),
                flow_assignment("block_1_1", "notes"),
            ],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("which flow was meant is unclear");

    assert!(err.message.contains("twice"), "{}", err.message);
    assert!(!has_been_written(&state));
}

#[tokio::test]
async fn an_existing_flow_is_left_alone_by_default() {
    // The user assigns flows by hand with the (W) tool, so the default must not be able
    // to undo their work.
    let scratch = Scratch::new("keep-flow");
    let mut page = two_column_hocr();
    page.careas[0].flow = Some("notes".to_string());
    let state = scratch_project_with_flows(
        &scratch,
        vec![],
        vec![flow("main", Some("body")), flow("notes", Some("footnotes"))],
        &page,
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![flow_assignment("block_1_1", "main")],
            None,
        )))
        .await
        .expect("a clash with an existing flow is reported, not refused")
        .0;

    assert!(!result.changed, "nothing may be written");
    assert!(result.assigned.is_empty());
    assert_eq!(result.skipped.len(), 1);
    assert_eq!(result.skipped[0].carea_id, "block_1_1");
    assert_eq!(result.skipped[0].kept, "notes");
    assert_eq!(result.skipped[0].requested.as_deref(), Some("main"));
    assert_eq!(
        flows_on_disk(&state)[0],
        Some("notes".to_string()),
        "the user's own assignment must survive the run"
    );
}

#[tokio::test]
async fn reassign_overwrites_an_existing_flow() {
    let scratch = Scratch::new("reassign-flow");
    let mut page = two_column_hocr();
    page.careas[0].flow = Some("notes".to_string());
    let state = scratch_project_with_flows(
        &scratch,
        vec![],
        vec![flow("main", Some("body")), flow("notes", Some("footnotes"))],
        &page,
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![flow_assignment("block_1_1", "main")],
            Some(true),
        )))
        .await
        .expect("the user has authorised the overwrite")
        .0;

    assert!(result.changed);
    assert!(result.skipped.is_empty());
    assert_eq!(flows_on_disk(&state)[0], Some("main".to_string()));
}

#[tokio::test]
async fn a_carea_left_undecided_comes_back_named_as_having_no_flow() {
    let scratch = Scratch::new("partial-flow");
    let state = scratch_project_with_flows(
        &scratch,
        vec![],
        vec![flow("main", Some("body text"))],
        &two_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![flow_assignment("block_1_1", "main")],
            None,
        )))
        .await
        .expect("assigning one carea is allowed")
        .0;

    assert!(result.changed);
    assert_eq!(result.unassigned_carea_ids, vec!["block_1_2"]);
    assert!(
        result.warnings.iter().any(|w| w.contains("not finished")),
        "the agent must be told the page is not done: {:?}",
        result.warnings
    );
}

#[tokio::test]
async fn re_running_the_same_flow_assignment_writes_nothing() {
    let scratch = Scratch::new("flow-rerun");
    let state = scratch_project_with_flows(
        &scratch,
        vec![],
        vec![flow("main", Some("body")), flow("notes", Some("footnotes"))],
        &two_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());
    let args = || {
        flow_assign_args(
            vec![
                flow_assignment("block_1_1", "main"),
                flow_assignment("block_1_2", "notes"),
            ],
            None,
        )
    };

    mcp.assign_flows(Parameters(args())).await.expect("first run").0;
    let second = mcp
        .assign_flows(Parameters(args()))
        .await
        .expect("a page that is already right")
        .0;

    assert!(!second.changed);
    assert!(
        second.assigned.is_empty() && second.skipped.is_empty(),
        "asking for the flow a carea already has is neither a change nor a conflict: \
         assigned {:?}, skipped {:?}",
        second.assigned.len(),
        second.skipped.len()
    );
    assert!(
        second.warnings.iter().any(|w| w.contains("not written")),
        "warnings: {:?}",
        second.warnings
    );
}

#[tokio::test]
async fn merging_a_split_stretch_leaves_one_carea_carrying_the_flow() {
    let scratch = Scratch::new("flow-merge");
    let state = scratch_project_with_flows(
        &scratch,
        vec![],
        vec![flow("main", Some("body")), flow("notes", Some("footnotes"))],
        &split_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![
                flow_group(&["block_1_1", "block_1_2"], "main", true),
                flow_assignment("block_1_3", "notes"),
            ],
            None,
        )))
        .await
        .expect("the two left-column careas are consecutive")
        .0;

    assert_eq!(result.merged.len(), 1);
    assert_eq!(result.merged[0].carea_id, "block_1_1");
    assert_eq!(result.merged[0].merged_from, vec!["block_1_2"]);
    assert_eq!(result.merged[0].flow.as_deref(), Some("main"));
    assert_eq!(careas_on_disk(&state), vec!["block_1_1", "block_1_3"]);
    assert_eq!(
        flows_on_disk(&state),
        vec![Some("main".to_string()), Some("notes".to_string())]
    );
    assert!(
        result.warnings.iter().any(|w| w.contains("stale")),
        "the consumed ids must be declared stale: {:?}",
        result.warnings
    );
}

#[tokio::test]
async fn a_flow_group_that_is_not_consecutive_refuses_and_names_what_is_between() {
    let scratch = Scratch::new("flow-merge-gap");
    let state = scratch_project_with_flows(
        &scratch,
        vec![],
        vec![flow("main", Some("body"))],
        &split_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![flow_group(&["block_1_1", "block_1_3"], "main", true)],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("block_1_2 sits between them");

    let message = err.message.to_string();
    assert!(message.contains("consecutive"), "must say why: {message}");
    assert!(
        message.contains("block_1_2"),
        "must name what is in the way, which is what lets an agent correct itself: \
         {message}"
    );
    assert!(!has_been_written(&state), "a refused call writes nothing");
}

#[tokio::test]
async fn members_in_different_layouts_refuse_the_flow_merge_unless_reassign_is_passed() {
    // The mirror of the layout tool's flow guard. A merge keeps only the first carea's
    // id, flow and layout, so the name this tool is NOT setting is the one at risk.
    let scratch = Scratch::new("flow-merge-layouts");
    let mut page = split_column_hocr();
    page.careas[0].layout = Some("column1".to_string());
    page.careas[1].layout = Some("left_margin".to_string());
    let state = scratch_project_with_flows(
        &scratch,
        vec![
            layout("column1", Some("left column")),
            layout("left_margin", Some("marginal notes")),
        ],
        vec![flow("main", Some("body"))],
        &page,
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![flow_group(&["block_1_1", "block_1_2"], "main", true)],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("two areas of the page are not one stretch of one stream");

    let message = err.message.to_string();
    assert!(
        message.contains("left_margin"),
        "name the layouts at stake: {message}"
    );
    assert!(!has_been_written(&state));

    let result = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![flow_group(&["block_1_1", "block_1_2"], "main", true)],
            Some(true),
        )))
        .await
        .expect("reassign authorises it")
        .0;

    // The survivor keeps `column1`; `left_margin` is gone and has to be said out loud.
    assert_eq!(result.merged[0].dropped_layouts, vec!["left_margin"]);
    assert!(
        result.warnings.iter().any(|w| w.contains("left_margin")),
        "warnings: {:?}",
        result.warnings
    );
}

#[tokio::test]
async fn a_flow_merge_of_careas_in_different_flows_is_refused_by_default() {
    let scratch = Scratch::new("flow-merge-clash");
    let mut page = split_column_hocr();
    page.careas[1].flow = Some("notes".to_string());
    let state = scratch_project_with_flows(
        &scratch,
        vec![],
        vec![flow("main", Some("body")), flow("notes", Some("footnotes"))],
        &page,
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![flow_group(&["block_1_1", "block_1_2"], "main", true)],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("merging would discard the flow somebody chose");

    let message = err.message.to_string();
    assert!(message.contains("notes"), "name what is at risk: {message}");
    assert!(!has_been_written(&state));
}

#[tokio::test]
async fn a_flow_group_without_merge_assigns_the_flow_to_every_carea_in_it() {
    let scratch = Scratch::new("flow-group-no-merge");
    let state = scratch_project_with_flows(
        &scratch,
        vec![],
        vec![flow("main", Some("body"))],
        &split_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![flow_group(&["block_1_1", "block_1_2"], "main", false)],
            None,
        )))
        .await
        .expect("assigning several careas at once is not a merge")
        .0;

    assert!(result.merged.is_empty());
    assert_eq!(result.assigned.len(), 2);
    assert_eq!(
        careas_on_disk(&state),
        vec!["block_1_1", "block_1_2", "block_1_3"],
        "nothing was merged"
    );
}

#[tokio::test]
async fn an_empty_flow_name_clears_the_assignment() {
    let scratch = Scratch::new("flow-clear");
    let mut page = two_column_hocr();
    page.careas[0].flow = Some("notes".to_string());
    let state = scratch_project_with_flows(
        &scratch,
        vec![],
        vec![flow("main", Some("body")), flow("notes", Some("footnotes"))],
        &page,
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![flow_assignment("block_1_1", "")],
            Some(true),
        )))
        .await
        .expect("the empty string means 'no flow'")
        .0;

    assert!(result.changed);
    assert_eq!(result.assigned[0].flow, None);
    assert_eq!(flows_on_disk(&state)[0], None);
}

#[tokio::test]
async fn a_flow_entry_naming_no_careas_is_refused_before_the_page_is_read() {
    let scratch = Scratch::new("flow-empty-group");
    let state = scratch_project_with_flows(
        &scratch,
        vec![],
        vec![flow("main", Some("body"))],
        &split_column_hocr(),
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .assign_flows(Parameters(flow_assign_args(
            vec![
                flow_assignment("block_1_1", "main"),
                flow_group(&[], "main", false),
            ],
            None,
        )))
        .await
        .map(|_| ())
        .expect_err("an entry about no careas says nothing");

    assert!(err.message.contains("no careas"), "{}", err.message);
    assert!(!has_been_written(&state));
}

// ── WORD TEXT ────────────────────────────────────────────────────────────────

/// A word carrying everything the recogniser read about it, so a text change can be
/// checked for leaving all of it alone.
fn read_word(id: &str, text: &str, left: i32) -> HocrWord {
    HocrWord {
        level: "word".to_string(),
        id: id.to_string(),
        bbox: HocrBbox::new(left, 100, left + 80, 140),
        lang: Some("dan".to_string()),
        text: text.to_string(),
        wconf: 41,
        dropcap: None,
    }
}

/// A correction that says nothing about confidence, which is what most of these ask.
fn retype(word_id: &str, text: &str) -> hocr_edit::WordTextChange {
    hocr_edit::WordTextChange {
        word_id: word_id.to_string(),
        text: text.to_string(),
        wconf: None,
    }
}

/// A correction that records how sure of it the caller was.
fn retype_at(word_id: &str, text: &str, wconf: i32) -> hocr_edit::WordTextChange {
    hocr_edit::WordTextChange {
        word_id: word_id.to_string(),
        text: text.to_string(),
        wconf: Some(wconf),
    }
}

/// One carea, one block, one line, with the given words.
fn word_page(words: Vec<HocrWord>) -> HocrPage {
    hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![block("par_1_1", 100, 900, vec![line("line_1_1", 100, 140, Some(48.0), words)])],
    )])
}

#[test]
fn changing_a_words_text_leaves_the_recognisers_own_readings_of_it_alone() {
    let mut page = word_page(vec![read_word("word_1_1", "Mosl<va", 100)]);
    let before = page.careas[0].blocks[0].lines[0].words[0].clone();

    let applied = hocr_edit::change_word_text(&mut page, "word_1_1", "Moskva", None)
        .expect("a word's text can be corrected");

    let after = &page.careas[0].blocks[0].lines[0].words[0];
    assert_eq!(after.text, "Moskva");
    assert_eq!(applied.previous_text, "Mosl<va");
    assert!(applied.changed);

    // The box and the language are the recogniser's reading of the pixels, which a
    // corrected spelling does not revise. The confidence is revisable, but only by a
    // caller that says so: this one passed None.
    assert_eq!(after.bbox, before.bbox, "the box must not move");
    assert_eq!(after.wconf, before.wconf, "a caller who said nothing changes nothing");
    assert_eq!(after.lang, before.lang);
    assert_eq!(after.dropcap, before.dropcap);
    assert_eq!(after.id, before.id, "the id must survive a text change");
}

#[test]
fn a_dropcap_is_stored_apart_from_the_text_and_survives_a_correction() {
    let mut word = read_word("word_1_1", "ejen", 100);
    word.dropcap = Some("V".to_string());
    let mut page = word_page(vec![word]);

    hocr_edit::change_word_text(&mut page, "word_1_1", "ejendom", None).expect("the text changes");

    let after = &page.careas[0].blocks[0].lines[0].words[0];
    assert_eq!(after.text, "ejendom");
    assert_eq!(after.dropcap.as_deref(), Some("V"), "the initial is not part of the text");
}

#[test]
fn text_is_trimmed_rather_than_written_with_the_whitespace_around_it() {
    let mut page = word_page(vec![read_word("word_1_1", "Moskva", 100)]);

    hocr_edit::change_word_text(&mut page, "word_1_1", "  Kiev \n", None).expect("the text changes");

    assert_eq!(page.careas[0].blocks[0].lines[0].words[0].text, "Kiev");
}

#[test]
fn a_word_cannot_be_blanked_and_the_refusal_names_the_way_to_remove_it() {
    let mut page = word_page(vec![read_word("word_1_1", "Moskva", 100)]);

    for blank in ["", "   ", "\t\n"] {
        let err = hocr_edit::change_word_text(&mut page, "word_1_1", blank, None)
            .expect_err("a blank word would be invisible but still in the file");
        assert!(err.contains("Remove the word"), "{err}");
    }

    assert_eq!(
        page.careas[0].blocks[0].lines[0].words[0].text, "Moskva",
        "a refused change must leave the word as it was"
    );
}

#[test]
fn only_a_word_can_have_its_text_changed_and_the_error_says_what_was_passed_instead() {
    let mut page = word_page(vec![read_word("word_1_1", "Moskva", 100)]);

    for (id, what) in [("par_1_1", "block"), ("line_1_1", "line"), ("block_1_1", "carea")] {
        let err = hocr_edit::change_word_text(&mut page, id, "Kiev", None)
            .expect_err("only words carry their own text");
        assert!(err.contains("is not a word"), "{err}");
        assert!(err.contains(id), "the error must name the id, got: {err}");
        let _ = what;
    }

    let err = hocr_edit::change_word_text(&mut page, "word_9_9", "Kiev", None)
        .expect_err("an id that is not on the page cannot be changed");
    assert!(err.contains("No element 'word_9_9'"), "{err}");
}

#[test]
fn one_bad_entry_leaves_every_word_in_the_batch_as_it_was() {
    let mut page = word_page(vec![
        read_word("word_1_1", "Mosl<va", 100),
        read_word("word_1_2", "statcn", 200),
    ]);

    let err = hocr_edit::change_word_texts(
        &mut page,
        &[
            retype("word_1_1", "Moskva"),
            retype("word_1_2", "staten"),
            retype("word_9_9", "1242"),
        ],
    )
    .expect_err("an id that is not on the page refuses the whole call");

    assert!(err.contains("Nothing was changed."), "{err}");

    // The two good corrections sat before the bad one in the list, which is exactly the
    // case where a loop without the validation pass would have written half the batch.
    let words = &page.careas[0].blocks[0].lines[0].words;
    assert_eq!(words[0].text, "Mosl<va");
    assert_eq!(words[1].text, "statcn");
}

#[test]
fn a_batch_that_blanks_one_word_changes_none_of_them() {
    let mut page = word_page(vec![
        read_word("word_1_1", "Mosl<va", 100),
        read_word("word_1_2", "statcn", 200),
    ]);

    let err = hocr_edit::change_word_texts(
        &mut page,
        &[
            retype("word_1_1", "Moskva"),
            retype("word_1_2", "  "),
        ],
    )
    .expect_err("a blank word refuses the whole call");

    assert!(err.contains("Remove the word"), "{err}");
    assert_eq!(page.careas[0].blocks[0].lines[0].words[0].text, "Mosl<va");
}

#[test]
fn the_same_word_twice_in_one_batch_is_refused_rather_than_resolved_by_order() {
    let mut page = word_page(vec![read_word("word_1_1", "Mosl<va", 100)]);

    let err = hocr_edit::change_word_texts(
        &mut page,
        &[
            retype("word_1_1", "Moskva"),
            retype("word_1_1", "Kiev"),
        ],
    )
    .expect_err("two texts for one word say nothing about which was meant");

    assert!(err.contains("appears twice"), "{err}");
    assert_eq!(page.careas[0].blocks[0].lines[0].words[0].text, "Mosl<va");
}

#[test]
fn a_whole_pages_corrections_land_in_one_call() {
    let mut page = word_page(vec![
        read_word("word_1_1", "Mosl<va", 100),
        read_word("word_1_2", "statcn", 200),
        read_word("word_1_3", "1242", 300),
    ]);

    let applied = hocr_edit::change_word_texts(
        &mut page,
        &[
            retype("word_1_1", "Moskva"),
            retype("word_1_3", "1243"),
        ],
    )
    .expect("several corrections in one call");

    assert_eq!(applied.len(), 2);
    assert_eq!(applied[0].previous_text, "Mosl<va");
    assert_eq!(applied[1].previous_text, "1242");

    let words = &page.careas[0].blocks[0].lines[0].words;
    assert_eq!(words[0].text, "Moskva");
    assert_eq!(words[1].text, "statcn", "a word nobody mentioned is left alone");
    assert_eq!(words[2].text, "1243");
}

#[test]
fn a_word_that_already_says_it_is_reported_as_unchanged() {
    let mut page = word_page(vec![read_word("word_1_1", "Moskva", 100)]);

    let applied = hocr_edit::change_word_texts(
        &mut page,
        &[retype("word_1_1", "Moskva")],
    )
    .expect("asking for the text it already has is not an error");

    assert!(!applied[0].changed, "nothing changed, so nothing should be written");
}

#[test]
fn a_correction_records_how_sure_of_it_the_caller_was() {
    let mut page = word_page(vec![read_word("word_1_1", "Mosl<va", 100)]);

    let applied = hocr_edit::change_word_text(&mut page, "word_1_1", "Moskva", Some(100))
        .expect("a caller may say how sure of the new text it is");

    let after = &page.careas[0].blocks[0].lines[0].words[0];
    assert_eq!(after.text, "Moskva");
    assert_eq!(after.wconf, 100, "the caller's confidence replaces the recogniser's");
    assert_eq!(applied.previous_wconf, 41, "what Tesseract thought is still reported");
    assert_eq!(applied.wconf, 100);
    assert!(applied.changed);
}

#[test]
fn a_caller_may_record_doubt_rather_than_certainty() {
    let mut page = word_page(vec![read_word("word_1_1", "Mosl<va", 100)]);

    // The point of the parameter: a damaged word read as best anyone can is not the same
    // claim as a word plainly printed, and the file should not say it is.
    hocr_edit::change_word_text(&mut page, "word_1_1", "Moskva", Some(60))
        .expect("a confidence below certainty is a legitimate thing to record");

    assert_eq!(page.careas[0].blocks[0].lines[0].words[0].wconf, 60);
}

#[test]
fn confirming_a_word_that_was_read_correctly_raises_only_its_confidence() {
    let mut page = word_page(vec![read_word("word_1_1", "Moskva", 100)]);

    let applied = hocr_edit::change_word_text(&mut page, "word_1_1", "Moskva", Some(100))
        .expect("retyping a word as what it already says is how it gets confirmed");

    assert_eq!(page.careas[0].blocks[0].lines[0].words[0].text, "Moskva");
    assert_eq!(page.careas[0].blocks[0].lines[0].words[0].wconf, 100);
    assert!(
        applied.changed,
        "the text stood still but the confidence did not, so the page must be written"
    );
}

#[test]
fn the_same_text_at_the_same_confidence_is_reported_as_unchanged() {
    let mut page = word_page(vec![read_word("word_1_1", "Moskva", 100)]);

    let applied = hocr_edit::change_word_text(&mut page, "word_1_1", "Moskva", Some(41))
        .expect("asking for what is already there is not an error");

    assert!(!applied.changed, "nothing moved, so no file should be written");
}

#[test]
fn a_confidence_that_is_not_a_percentage_is_refused_and_the_word_is_left_alone() {
    let mut page = word_page(vec![read_word("word_1_1", "Mosl<va", 100)]);

    for impossible in [101, -1, 1000] {
        let err = hocr_edit::change_word_text(&mut page, "word_1_1", "Moskva", Some(impossible))
            .expect_err("confidence outside 0 to 100 would mean nothing downstream");
        assert!(err.contains("0 to 100"), "{err}");
        assert!(err.contains("word_1_1"), "the error must name the word, got: {err}");
    }

    let word = &page.careas[0].blocks[0].lines[0].words[0];
    assert_eq!(word.text, "Mosl<va", "a refused confidence must not land the text either");
    assert_eq!(word.wconf, 41);

    // Both ends of the range are legitimate: 0 says the reading is a guess.
    for edge in [0, 100] {
        hocr_edit::change_word_text(&mut page, "word_1_1", "Moskva", Some(edge))
            .expect("the ends of the range are inside it");
    }
}

#[test]
fn a_batch_with_one_impossible_confidence_changes_none_of_them() {
    let mut page = word_page(vec![
        read_word("word_1_1", "Mosl<va", 100),
        read_word("word_1_2", "statcn", 200),
    ]);

    let err = hocr_edit::change_word_texts(
        &mut page,
        &[retype_at("word_1_1", "Moskva", 100), retype_at("word_1_2", "staten", 120)],
    )
    .expect_err("one impossible figure refuses the whole call");

    assert!(err.contains("Nothing was changed."), "{err}");
    let words = &page.careas[0].blocks[0].lines[0].words;
    assert_eq!(words[0].text, "Mosl<va", "the good correction sat first and must not land");
    assert_eq!(words[0].wconf, 41);
}

#[test]
fn one_batch_can_hold_words_the_caller_is_sure_of_and_words_it_doubts() {
    let mut page = word_page(vec![
        read_word("word_1_1", "Mosl<va", 100),
        read_word("word_1_2", "statcn", 200),
        read_word("word_1_3", "1242", 300),
    ]);

    let applied = hocr_edit::change_word_texts(
        &mut page,
        &[
            retype_at("word_1_1", "Moskva", 100),
            retype_at("word_1_2", "staten", 55),
            retype("word_1_3", "1243"),
        ],
    )
    .expect("confidence is per word, not per call");

    let words = &page.careas[0].blocks[0].lines[0].words;
    assert_eq!(words[0].wconf, 100);
    assert_eq!(words[1].wconf, 55);
    assert_eq!(words[2].wconf, 41, "a word whose entry said nothing keeps its figure");
    assert_eq!(words[2].text, "1243", "and its text is corrected all the same");
    assert!(applied.iter().all(|a| a.changed));
}

// ── REMOVAL ──────────────────────────────────────────────────────────────────

use hocr_edit::ItemKind;

/// The ids of a removal, as the shortest thing to assert against.
fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

#[test]
fn removing_the_last_word_of_a_line_takes_the_line_with_it() {
    let mut page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![block(
            "par_1_1",
            100,
            900,
            vec![
                line("line_1_1", 100, 140, Some(48.0), vec![read_word("word_1_1", "o", 100)]),
                line("line_1_2", 160, 200, Some(48.0), vec![read_word("word_1_2", "Moskva", 100)]),
            ],
        )],
    )]);

    let out = hocr_edit::remove_items(&mut page, ItemKind::Word, &ids(&["word_1_1"]))
        .expect("a speck the recogniser read as a word can be removed");

    assert_eq!(out.removed, ids(&["word_1_1"]));
    assert_eq!(
        out.cascaded,
        ids(&["line_1_1"]),
        "the emptied line is reported, because the caller never named it"
    );
    assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
    assert!(out.warnings[0].contains("line_1_1"), "{}", out.warnings[0]);

    let lines = &page.careas[0].blocks[0].lines;
    assert_eq!(lines.len(), 1, "the emptied line goes with its last word");
    assert_eq!(lines[0].id, "line_1_2");
}

#[test]
fn a_removal_that_shifts_the_lines_beneath_it_still_removes_the_right_words() {
    // word_1_1 is the only word of the first line, so removing it deletes that line and
    // moves every line after it up one. A loop holding index paths from before the first
    // removal would then delete the wrong word -- or panic.
    let mut page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![block(
            "par_1_1",
            100,
            900,
            vec![
                line("line_1_1", 100, 140, Some(48.0), vec![read_word("word_1_1", "o", 100)]),
                line(
                    "line_1_2",
                    160,
                    200,
                    Some(48.0),
                    vec![read_word("word_1_2", "Moskva", 100), read_word("word_1_3", ".", 200)],
                ),
            ],
        )],
    )]);

    let out = hocr_edit::remove_items(&mut page, ItemKind::Word, &ids(&["word_1_1", "word_1_3"]))
        .expect("both words are removed");

    assert_eq!(out.removed, ids(&["word_1_1", "word_1_3"]), "and in the order asked for");

    let lines = &page.careas[0].blocks[0].lines;
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].words.len(), 1);
    assert_eq!(lines[0].words[0].text, "Moskva", "the surviving word is the right one");
}

#[test]
fn emptying_a_block_removes_the_block_and_the_carea_with_it() {
    let mut page = word_page(vec![read_word("word_1_1", "o", 100)]);

    let out = hocr_edit::remove_items(&mut page, ItemKind::Word, &ids(&["word_1_1"]))
        .expect("the only word on the page can be removed");

    assert_eq!(out.removed, ids(&["word_1_1"]));
    assert_eq!(
        out.cascaded,
        ids(&["block_1_1", "par_1_1", "line_1_1"]),
        "an empty line empties its block, and an empty block its carea -- all three are \
         reported, outermost first, which is how a caller learns it deleted a carea by \
         accident"
    );
    assert!(
        page.careas.is_empty(),
        "and the page is left with nothing on it at all"
    );
}

#[test]
fn removing_every_line_of_a_block_reports_the_block_and_carea_that_went_with_them() {
    let mut page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![block(
            "par_1_1",
            100,
            900,
            vec![
                line("line_1_1", 100, 140, Some(48.0), vec![read_word("word_1_1", "Moskva", 100)]),
                line("line_1_2", 160, 200, Some(48.0), vec![read_word("word_1_2", "staten", 100)]),
            ],
        )],
    )]);

    let out = hocr_edit::remove_items(&mut page, ItemKind::Line, &ids(&["line_1_1", "line_1_2"]))
        .expect("a block's lines can be removed one call at a time");

    assert_eq!(out.removed, ids(&["line_1_1", "line_1_2"]));
    assert_eq!(out.cascaded, ids(&["block_1_1", "par_1_1"]));
    assert!(page.careas.is_empty());
}

#[test]
fn removing_one_of_two_blocks_leaves_the_carea_and_cascades_nothing() {
    let mut page = hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![
            text_block("par_1_1", 100, &["Statskup"]),
            text_block("par_1_2", 300, &["Opritjnina"]),
        ],
    )]);

    let out = hocr_edit::remove_items(&mut page, ItemKind::Block, &ids(&["par_1_1"]))
        .expect("a rule or a margin number can be dropped without touching its neighbour");

    assert_eq!(out.removed, ids(&["par_1_1"]));
    assert!(out.cascaded.is_empty(), "{:?}", out.cascaded);
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert_eq!(page.careas.len(), 1);
    assert_eq!(page.careas[0].blocks.len(), 1);
    assert_eq!(page.careas[0].blocks[0].id, "par_1_2");
}

#[test]
fn what_was_inside_a_removed_element_is_not_reported_as_having_cascaded() {
    // Removing a carea takes its blocks, lines and words with it, and a caller that asked
    // for the carea knows that. Only what went from ABOVE the tier removed is news, so a
    // carea removal never cascades at all -- there is nothing above it but the page.
    let mut page = hocr_page(vec![
        carea("block_1_1", 100, 900, vec![text_block("par_1_1", 100, &["Statskup"])]),
        carea("block_1_2", 1100, 1900, vec![text_block("par_1_2", 100, &["Opritjnina"])]),
    ]);

    let out = hocr_edit::remove_items(&mut page, ItemKind::Carea, &ids(&["block_1_1"]))
        .expect("a running header the user has agreed to drop");

    assert_eq!(out.removed, ids(&["block_1_1"]));
    assert!(
        out.cascaded.is_empty(),
        "the carea's own blocks and words are not a cascade: {:?}",
        out.cascaded
    );
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert_eq!(page.careas.len(), 1);
    assert_eq!(page.careas[0].id, "block_1_2");
}

#[test]
fn an_id_of_another_tier_refuses_the_whole_call_and_says_what_it_actually_is() {
    let mut page = word_page(vec![
        read_word("word_1_1", "Moskva", 100),
        read_word("word_1_2", "staten", 200),
    ]);

    let err = hocr_edit::remove_items(&mut page, ItemKind::Word, &ids(&["word_1_1", "par_1_1"]))
        .expect_err("a block id must not delete a block through a word removal");

    assert!(err.contains("is not a word"), "{err}");
    assert!(err.contains("it is a block"), "naming what it is saves a round trip: {err}");
    assert!(err.contains("Nothing was removed."), "{err}");
    assert_eq!(
        page.careas[0].blocks[0].lines[0].words.len(),
        2,
        "the word named before the bad id must still be there"
    );
}

#[test]
fn an_id_that_is_on_no_tier_at_all_is_refused_the_same_way() {
    let mut page = word_page(vec![read_word("word_1_1", "Moskva", 100)]);

    let err = hocr_edit::remove_items(&mut page, ItemKind::Word, &ids(&["word_9_9"]))
        .expect_err("an id read from another page, or from before a rescan");

    assert!(err.contains("No element 'word_9_9'"), "{err}");
    assert!(err.contains("Nothing was removed."), "{err}");
    assert_eq!(page.careas[0].blocks[0].lines[0].words.len(), 1);
}

#[test]
fn the_same_id_twice_in_one_removal_is_quietly_the_same_as_once() {
    let mut page = word_page(vec![
        read_word("word_1_1", "Moskva", 100),
        read_word("word_1_2", "staten", 200),
    ]);

    let out = hocr_edit::remove_items(&mut page, ItemKind::Word, &ids(&["word_1_1", "word_1_1"]))
        .expect("a repeated id is not a contradiction, unlike a repeated text change");

    assert_eq!(out.removed, ids(&["word_1_1"]), "and it is reported once");
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert_eq!(page.careas[0].blocks[0].lines[0].words.len(), 1);
}

#[test]
fn removing_nothing_at_all_is_refused_at_every_tier() {
    let mut page = word_page(vec![read_word("word_1_1", "Moskva", 100)]);
    for kind in ItemKind::ALL {
        let err = hocr_edit::remove_items(&mut page, kind, &[])
            .expect_err("an empty list is a mistake, not a no-op");
        assert!(err.contains(kind.as_str()), "the refusal says which tier: {err}");
    }
    assert!(hocr_edit::change_word_texts(&mut page, &[]).is_err());
}

#[test]
fn every_tier_a_caller_can_name_round_trips() {
    for kind in ItemKind::ALL {
        assert_eq!(ItemKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(ItemKind::parse("careas"), None, "the plural is not the name");
    assert_eq!(ItemKind::parse("paragraph"), None);
}

#[tokio::test]
async fn a_tier_nobody_has_is_refused_with_the_four_that_exist() {
    let scratch = Scratch::new("remove-kind");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state.clone());

    // Not expect_err: the success type is an rmcp::Json, which carries no Debug.
    let Err(err) = mcp
        .remove_items(Parameters(super::RemoveItemsArgs {
            machine_name: "book".to_string(),
            page: "11".to_string(),
            kind: "paragraph".to_string(),
            item_ids: ids(&["par_1_1"]),
        }))
        .await
    else {
        panic!("hOCR has no tier called a paragraph, whatever else does");
    };

    let message = format!("{err}");
    for tier in ["carea", "block", "line", "word"] {
        assert!(message.contains(tier), "the refusal lists {tier}: {message}");
    }
    assert!(
        !has_been_written(&state),
        "a tier that does not exist must not write the page"
    );
}

#[tokio::test]
async fn removing_a_carea_through_the_tool_writes_the_page_and_reports_the_tier() {
    let scratch = Scratch::new("remove-carea");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .remove_items(Parameters(super::RemoveItemsArgs {
            machine_name: "book".to_string(),
            page: "11".to_string(),
            kind: "carea".to_string(),
            item_ids: ids(&["block_1_2"]),
        }))
        .await
        .expect("the right-hand column, which the user has agreed is not the book's text")
        .0;

    assert_eq!(result.kind, "carea");
    assert_eq!(result.removed, ids(&["block_1_2"]));
    assert!(result.changed);
    assert_eq!(
        careas_on_disk(&state),
        ids(&["block_1_1"]),
        "the write went through persist, so the page on disk is the page reported"
    );
}

// ── WORK ITEMS ───────────────────────────────────────────────────────────────

/// An `add_work_items` entry, as the simplest useful case: a page item.
fn work_entry(kind: &str, page: Option<&str>, ids: &[&str]) -> super::NewWorkItemArgs {
    super::NewWorkItemArgs {
        kind: kind.to_string(),
        title: format!("A {kind} item"),
        body: None,
        scope: None,
        page: page.map(|p| p.to_string()),
        section: None,
        element_ids: if ids.is_empty() {
            None
        } else {
            Some(ids.iter().map(|id| id.to_string()).collect())
        },
        excerpt: None,
        audience: None,
    }
}

fn add_args(items: Vec<super::NewWorkItemArgs>) -> super::AddWorkItemsArgs {
    super::AddWorkItemsArgs {
        machine_name: "book".to_string(),
        items,
        agent_label: Some("Claude".to_string()),
    }
}

fn list_args(status: Option<&str>) -> super::ListWorkItemsArgs {
    super::ListWorkItemsArgs {
        machine_name: "book".to_string(),
        status: status.map(|s| s.to_string()),
        scope: None,
        page: None,
        kind: None,
        audience: None,
        limit: None,
    }
}

/// The work-item file as it stands on disk.
fn worknotes_on_disk(state: &crate::state::AppState) -> crate::routes::projects::models::WorkNotes {
    crate::routes::projects::worknotes::try_load(&state.project_worknotes_path("book")).unwrap()
}

#[tokio::test]
async fn filing_work_items_writes_them_into_the_projects_metadata() {
    let scratch = Scratch::new("work-add");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .add_work_items(Parameters(add_args(vec![
            work_entry("note", None, &[]),
            work_entry("fix_hocr", Some("side-011"), &["par_1_1"]),
        ])))
        .await
        .expect("a note and a page item")
        .0;

    assert_eq!(result.created.len(), 2);
    assert_eq!(result.created[0].id, "wi-1");
    assert_eq!(result.created[0].scope, "book", "a note naming no page is about the book");
    assert_eq!(result.created[1].scope, "page", "naming a page implies page scope");
    assert_eq!(result.created[1].page.as_deref(), Some("side-011"));
    assert_eq!(
        result.created[1].page_name.as_deref(),
        Some("11"),
        "the printed name is what the user will say"
    );
    assert_eq!(result.created[1].author_label.as_deref(), Some("Claude"));
    assert_eq!(result.open_total, 2);

    let db = worknotes_on_disk(&state);
    assert_eq!(db.items.len(), 2);
    assert!(
        state.project_worknotes_path("book").ends_with("metadata/worknotes.json"),
        "work items live beside the project's other metadata"
    );
}

#[tokio::test]
async fn the_printed_page_name_may_be_used_to_file_an_item() {
    // An agent that has been talking to the user in printed page numbers must
    // not have to translate before filing, but what gets stored is the stem.
    let scratch = Scratch::new("work-printed");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .add_work_items(Parameters(add_args(vec![work_entry("rescan", Some("11"), &[])])))
        .await
        .expect("page 11 is side-011")
        .0;

    assert_eq!(result.created[0].page.as_deref(), Some("side-011"));
}

#[tokio::test]
async fn an_item_naming_element_ids_without_an_excerpt_is_warned_about() {
    let scratch = Scratch::new("work-excerpt");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state);

    let result = mcp
        .add_work_items(Parameters(add_args(vec![work_entry(
            "fix_hocr",
            Some("side-011"),
            &["par_1_1"],
        )])))
        .await
        .expect("filed")
        .0;

    assert!(
        result.warnings.iter().any(|w| w.contains("excerpt")),
        "ids go stale, so an item without an excerpt can become unusable: {:?}",
        result.warnings
    );
}

#[tokio::test]
async fn one_bad_entry_files_none_of_the_batch() {
    // Filing is the tail end of a long sweep. A half-written queue would leave
    // the agent unable to tell what it had already reported.
    let scratch = Scratch::new("work-batch");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .add_work_items(Parameters(add_args(vec![
            work_entry("note", None, &[]),
            work_entry("rescan", Some("no-such-page"), &[]),
        ])))
        .await
        .map(|_| ())
        .expect_err("the second entry names a page that does not exist");

    assert!(err.message.contains("Item 2"), "{}", err.message);
    assert!(err.message.contains("NOTHING was filed"), "{}", err.message);
    assert!(
        !state.project_worknotes_path("book").exists(),
        "a refused batch must not even create the file"
    );
}

#[tokio::test]
async fn an_unknown_kind_is_refused_with_the_real_ones() {
    let scratch = Scratch::new("work-kind");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state);

    let err = mcp
        .add_work_items(Parameters(add_args(vec![work_entry("todo", None, &[])])))
        .await
        .map(|_| ())
        .expect_err("there is no such kind");

    assert!(err.message.contains("interpret_word"), "{}", err.message);
    assert!(err.message.contains("fix_hocr"), "{}", err.message);
}

#[tokio::test]
async fn listing_shows_open_items_by_default_and_filters_as_asked() {
    let scratch = Scratch::new("work-list");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state.clone());

    mcp.add_work_items(Parameters(add_args(vec![
        work_entry("note", None, &[]),
        work_entry("rescan", Some("side-011"), &[]),
        super::NewWorkItemArgs {
            audience: Some("agent".to_string()),
            ..work_entry("note", None, &[])
        },
    ])))
    .await
    .unwrap();

    mcp.complete_work_item(Parameters(super::CompleteWorkItemArgs {
        machine_name: "book".to_string(),
        item_id: "wi-1".to_string(),
        note: Some("Dealt with.".to_string()),
        reopen: None,
        agent_label: None,
    }))
    .await
    .unwrap();

    let open = mcp.list_work_items(Parameters(list_args(None))).await.unwrap().0;
    assert_eq!(open.matched, 2, "the closed item is out of the queue by default");
    assert_eq!(open.open_total, 2);
    assert_eq!(open.open_for_agent, 1, "one item is waiting on an agent");

    let all = mcp.list_work_items(Parameters(list_args(Some("all")))).await.unwrap().0;
    assert_eq!(all.matched, 3);

    let done = mcp.list_work_items(Parameters(list_args(Some("done")))).await.unwrap().0;
    assert_eq!(done.matched, 1);
    assert_eq!(done.items[0].id, "wi-1");

    let for_agent = mcp
        .list_work_items(Parameters(super::ListWorkItemsArgs {
            audience: Some("agent".to_string()),
            ..list_args(Some("all"))
        }))
        .await
        .unwrap()
        .0;
    assert_eq!(for_agent.matched, 1);
    assert_eq!(for_agent.items[0].id, "wi-3");

    // By page, given as the printed name the user would have said.
    let on_page = mcp
        .list_work_items(Parameters(super::ListWorkItemsArgs {
            page: Some("11".to_string()),
            ..list_args(Some("all"))
        }))
        .await
        .unwrap()
        .0;
    assert_eq!(on_page.matched, 1);
    assert_eq!(on_page.items[0].kind, "rescan");
}

#[tokio::test]
async fn completing_an_item_closes_it_and_keeps_the_note() {
    let scratch = Scratch::new("work-complete");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state.clone());

    mcp.add_work_items(Parameters(add_args(vec![work_entry("note", None, &[])])))
        .await
        .unwrap();

    let result = mcp
        .complete_work_item(Parameters(super::CompleteWorkItemArgs {
            machine_name: "book".to_string(),
            item_id: "wi-1".to_string(),
            note: Some("  Rescanned at 600 dpi.  ".to_string()),
            reopen: None,
            agent_label: Some("Claude".to_string()),
        }))
        .await
        .expect("closed")
        .0;

    assert_eq!(result.item.status, "done");
    assert_eq!(
        result.item.closed_by.as_deref(),
        Some("agent"),
        "who closed it stays visible"
    );
    assert_eq!(result.item.replies.len(), 1);
    assert_eq!(result.item.replies[0].text, "Rescanned at 600 dpi.");

    // One write, not two: the status and the note land together.
    let stored = worknotes_on_disk(&state);
    assert_eq!(stored.items[0].replies.len(), 1);

    let reopened = mcp
        .complete_work_item(Parameters(super::CompleteWorkItemArgs {
            machine_name: "book".to_string(),
            item_id: "wi-1".to_string(),
            note: None,
            reopen: Some(true),
            agent_label: None,
        }))
        .await
        .unwrap()
        .0;

    assert_eq!(reopened.item.status, "open");
    assert_eq!(reopened.item.closed_by, None);
}

#[tokio::test]
async fn closing_an_interpret_word_item_with_no_answer_is_warned_about() {
    // The whole point of the item was to get a reading from the user. Closing
    // it unanswered means somebody is about to trust a word nobody confirmed.
    let scratch = Scratch::new("work-unanswered");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state);

    mcp.add_work_items(Parameters(add_args(vec![work_entry(
        "interpret_word",
        Some("side-011"),
        &["word_lorem"],
    )])))
    .await
    .unwrap();

    let result = mcp
        .complete_work_item(Parameters(super::CompleteWorkItemArgs {
            machine_name: "book".to_string(),
            item_id: "wi-1".to_string(),
            note: None,
            reopen: None,
            agent_label: None,
        }))
        .await
        .unwrap()
        .0;

    assert!(
        result.warnings.iter().any(|w| w.contains("no answer")),
        "{:?}",
        result.warnings
    );
}

#[tokio::test]
async fn updating_touches_only_the_fields_given() {
    let scratch = Scratch::new("work-update");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state.clone());

    mcp.add_work_items(Parameters(add_args(vec![super::NewWorkItemArgs {
        body: Some("The block boundary sits a line too low.".to_string()),
        ..work_entry("fix_hocr", Some("side-011"), &["par_1_1"])
    }])))
    .await
    .unwrap();

    let result = mcp
        .update_work_item(Parameters(super::UpdateWorkItemArgs {
            machine_name: "book".to_string(),
            item_id: "wi-1".to_string(),
            title: None,
            body: None,
            excerpt: Some("…hvilket ikke kan bestrides.".to_string()),
            element_ids: None,
            audience: None,
        }))
        .await
        .expect("the excerpt it should have carried")
        .0;

    assert_eq!(
        result.item.excerpt.as_deref(),
        Some("…hvilket ikke kan bestrides.")
    );
    assert_eq!(
        result.item.body.as_deref(),
        Some("The block boundary sits a line too low."),
        "a field not named must be left alone"
    );
    assert_eq!(
        result.item.element_ids,
        vec!["par_1_1".to_string()],
        "and so must the ids"
    );
    assert_eq!(result.item.page.as_deref(), Some("side-011"), "and the page");
}

#[tokio::test]
async fn re_pointing_an_items_ids_keeps_its_page() {
    // The use this exists for: a page was reworked, the ids were renumbered,
    // and the item needs aiming at the blocks that are there now.
    let scratch = Scratch::new("work-repoint");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state);

    mcp.add_work_items(Parameters(add_args(vec![work_entry(
        "fix_hocr",
        Some("side-011"),
        &["par_1_1"],
    )])))
    .await
    .unwrap();

    let result = mcp
        .update_work_item(Parameters(super::UpdateWorkItemArgs {
            machine_name: "book".to_string(),
            item_id: "wi-1".to_string(),
            title: None,
            body: None,
            excerpt: None,
            element_ids: Some(vec!["par_1_2".to_string()]),
            audience: None,
        }))
        .await
        .unwrap()
        .0;

    assert_eq!(result.item.element_ids, vec!["par_1_2".to_string()]);
    assert_eq!(result.item.page.as_deref(), Some("side-011"));
    assert_eq!(result.item.scope, "page");
}

#[tokio::test]
async fn an_update_that_names_nothing_is_refused() {
    let scratch = Scratch::new("work-noop");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state);

    mcp.add_work_items(Parameters(add_args(vec![work_entry("note", None, &[])])))
        .await
        .unwrap();

    let err = mcp
        .update_work_item(Parameters(super::UpdateWorkItemArgs {
            machine_name: "book".to_string(),
            item_id: "wi-1".to_string(),
            title: None,
            body: None,
            excerpt: None,
            element_ids: None,
            audience: None,
        }))
        .await
        .map(|_| ())
        .expect_err("nothing to do");

    assert!(err.message.contains("at least one"), "{}", err.message);
}

#[tokio::test]
async fn deleting_hands_back_every_field_of_the_item() {
    // There is no history on work items, so this answer is the only copy and
    // the only way back from a deletion that should not have happened.
    let scratch = Scratch::new("work-delete");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state.clone());

    mcp.add_work_items(Parameters(add_args(vec![super::NewWorkItemArgs {
        title: "Paragraph runs into the footnote".to_string(),
        body: Some("Lines 3 and 4 belong to the footnote flow.".to_string()),
        excerpt: Some("…Se noten nedenfor.".to_string()),
        ..work_entry("fix_hocr", Some("side-011"), &["par_1_1", "par_1_2"])
    }])))
    .await
    .unwrap();

    let result = mcp
        .delete_work_item(Parameters(super::DeleteWorkItemArgs {
            machine_name: "book".to_string(),
            item_id: "wi-1".to_string(),
        }))
        .await
        .expect("deleted")
        .0;

    let gone = &result.deleted;
    assert_eq!(gone.title, "Paragraph runs into the footnote");
    assert_eq!(
        gone.body.as_deref(),
        Some("Lines 3 and 4 belong to the footnote flow.")
    );
    assert_eq!(gone.excerpt.as_deref(), Some("…Se noten nedenfor."));
    assert_eq!(gone.element_ids, vec!["par_1_1".to_string(), "par_1_2".to_string()]);
    assert_eq!(gone.page.as_deref(), Some("side-011"));
    assert_eq!(gone.kind, "fix_hocr");
    assert!(
        result.warnings.iter().any(|w| w.contains("only way back")),
        "{:?}",
        result.warnings
    );

    assert!(worknotes_on_disk(&state).items.is_empty());
}

#[tokio::test]
async fn an_unknown_item_id_is_refused_with_where_the_real_ones_come_from() {
    let scratch = Scratch::new("work-missing");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state);

    let err = mcp
        .reply_to_work_item(Parameters(super::ReplyWorkItemArgs {
            machine_name: "book".to_string(),
            item_id: "wi-99".to_string(),
            text: "Done".to_string(),
            agent_label: None,
        }))
        .await
        .map(|_| ())
        .expect_err("no such item");

    assert!(err.message.contains("list_work_items"), "{}", err.message);
}

#[tokio::test]
async fn a_reply_reads_back_from_the_queue() {
    // How an interpret_word answer reaches the agent: the user replies in the
    // interface, and the next list_work_items carries it.
    let scratch = Scratch::new("work-reply");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state.clone());

    mcp.add_work_items(Parameters(add_args(vec![work_entry(
        "interpret_word",
        Some("side-011"),
        &["word_lorem"],
    )])))
    .await
    .unwrap();

    // The user answering, through the same path the REST handler takes.
    crate::routes::projects::worknotes::with_worknotes(&state, "book", |db| {
        let item = crate::routes::projects::worknotes::append_reply(
            db,
            "wi-1",
            crate::routes::projects::models::Actor::human(),
            "It says Vindruer.",
        )?;
        Ok((item, true))
    })
    .unwrap();

    let listed = mcp.list_work_items(Parameters(list_args(None))).await.unwrap().0;
    assert_eq!(listed.items[0].replies.len(), 1);
    assert_eq!(listed.items[0].replies[0].by, "human");
    assert_eq!(listed.items[0].replies[0].text, "It says Vindruer.");
}

#[tokio::test]
async fn work_items_are_refused_on_a_project_that_does_not_exist() {
    let scratch = Scratch::new("work-noproject");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state);

    let err = mcp
        .list_work_items(Parameters(super::ListWorkItemsArgs {
            machine_name: "no-such-book".to_string(),
            ..list_args(None)
        }))
        .await
        .map(|_| ())
        .expect_err("no such project");

    assert!(err.message.contains("list_projects"), "{}", err.message);
}

// ── THE GUIDE ────────────────────────────────────────────────────────────────
//
// What the server says to an agent is as much a part of the interface as the JSON is,
// and it has failed in the field: one client delivered the instructions truncated
// mid-word, dropping every procedure past the layout pass. These tests hold the split
// that fixed it -- orientation in the instructions, procedure in a topic -- so that the
// next person to add a paragraph is told where it goes.

use super::guide;

/// The tool list as a client sees it, descriptions included.
fn listed_tools() -> Vec<rmcp::model::Tool> {
    super::AetherGraphMcp::tool_router().list_all()
}

fn listed_tool(name: &str) -> rmcp::model::Tool {
    listed_tools()
        .into_iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no tool called {name}"))
}

#[test]
fn the_server_instructions_are_the_orientation_and_nothing_else() {
    use rmcp::ServerHandler;

    let scratch = Scratch::new("guide-instructions");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let info = super::AetherGraphMcp::new(state).get_info();

    assert_eq!(info.instructions.as_deref(), Some(guide::ORIENTATION));
}

#[test]
fn the_guide_tool_advertises_every_topic() {
    let description = listed_tool("guide").description.unwrap_or_default();

    for topic in guide::TOPICS {
        assert!(
            description.contains(topic.name),
            "the guide tool does not list the '{}' topic, so an agent has no way to \
             learn it exists",
            topic.name
        );
    }
}

/// Every tool that starts a multi-page job points at the topic that explains it. A guide
/// nobody is sent to is a guide nobody reads, and the pointer is the only thing that
/// survives a client truncating the instructions.
#[test]
fn procedure_starting_tools_point_at_their_topic() {
    for (tool, topic) in [
        ("assign_layouts", "layouts"),
        ("assign_flows", "flows"),
        ("find_heading_candidates", "toc-markup"),
        ("change_word_texts", "ocr-correction"),
        ("shuffle", "shuffling"),
        ("add_work_items", "work-items"),
        ("list_work_items", "work-items"),
    ] {
        let description = listed_tool(tool).description.unwrap_or_default();
        let pointer = format!("guide([\"{topic}\"])");
        assert!(
            description.contains(&pointer),
            "{tool} never sends the agent to {pointer}"
        );
    }
}

/// Every `guide(["..."])` written in a tool description must name a real topic, for the
/// same reason the guide's own prose is checked: a pointer to a topic that does not
/// exist teaches an agent a call that fails.
#[test]
fn tool_descriptions_point_only_at_topics_that_exist() {
    for tool in listed_tools() {
        let description = tool.description.unwrap_or_default();
        let mut rest = description.as_ref();
        while let Some(at) = rest.find("guide([\"") {
            rest = &rest[at + 8..];
            let end = rest.find('"').expect("a closing quote in a guide pointer");
            let name = &rest[..end];
            assert!(
                guide::topic(name).is_some(),
                "{} points at guide topic '{name}', which does not exist",
                tool.name
            );
            rest = &rest[end..];
        }
    }
}

#[tokio::test]
async fn guide_returns_the_topics_asked_for() {
    let scratch = Scratch::new("guide-render");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state);

    let text = mcp
        .guide(Parameters(super::GuideArgs {
            topics: vec!["stopping".to_string()],
        }))
        .await
        .unwrap();

    assert!(text.contains("# When a page cannot be finished"));
    assert!(!text.contains("# Assigning flows"));
}

#[tokio::test]
async fn guide_refuses_an_unknown_topic_and_names_the_real_ones() {
    let scratch = Scratch::new("guide-unknown");
    let state = scratch_project(&scratch, vec![], &two_column_hocr());
    let mcp = super::AetherGraphMcp::new(state);

    let err = mcp
        .guide(Parameters(super::GuideArgs {
            topics: vec!["merging".to_string()],
        }))
        .await
        .map(|_| ())
        .expect_err("no such topic");

    assert!(err.message.contains("merging"), "{}", err.message);
    assert!(err.message.contains("careas"), "{}", err.message);
}

// ── STRUCTURE ────────────────────────────────────────────────────────────────

/// A section with a code and a machine name, and nothing else decided.
///
/// `Section` derives no `Default` -- a tree read off disk has to be read, not
/// assumed -- so the structure tests spell one out here.
fn section(path_id: &str, number_code: &str, subsections: Vec<Section>) -> Section {
    Section {
        path_id: path_id.to_string(),
        kind: SectionKind::Chapter,
        title: String::new(),
        number_code: Some(number_code.to_string()),
        pure_title: None,
        title_prefix: None,
        subsection_default_flow: None,
        is_linked: false,
        is_orphaned: false,
        is_suggested: false,
        headline: None,
        subsection_type: super::SubsectionType::Sections,
        subsections,
    }
}

/// A scratch project holding two chapters and no pages, for the tools that edit
/// the structure tree and nothing else.
fn scratch_book(scratch: &Scratch, sections: Vec<Section>) -> crate::state::AppState {
    let projects_dir = scratch.0.clone();
    storage::write_project(&projects_dir, "book", &project("book", "A Book")).unwrap();

    let path = projects_dir.join("book").join("sections").join("sectiondata.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    storage::save_structure_db_atomic(
        &path,
        &super::StructureDb {
            sections,
            headlines: vec![],
        },
    )
    .unwrap();

    crate::state::AppState::for_tests(projects_dir)
}

/// The tree as it stands on disk, flattened to `path_id` and title.
fn titles_on_disk(state: &crate::state::AppState) -> Vec<(String, String)> {
    let db = storage::try_load_structure_db(&state.project_structuredb_path("book")).unwrap();
    db.sections
        .iter()
        .map(|s| (s.path_id.clone(), s.title.clone()))
        .collect()
}

fn properties_args(
    sections: Vec<super::structure::SectionPropertiesEdit>,
    reassign: bool,
) -> super::structure::ChangeSectionPropertiesArgs {
    super::structure::ChangeSectionPropertiesArgs {
        machine_name: "book".to_string(),
        sections,
        reassign,
    }
}

/// One entry: a section and the title it is to get.
fn titled(path_full: &str, title: &str) -> super::structure::SectionPropertiesEdit {
    super::structure::SectionPropertiesEdit {
        path_full: path_full.to_string(),
        number_code: None,
        title: Some(title.to_string()),
        pure_title: None,
        title_prefix: None,
        path_id: None,
        subsection_type: None,
    }
}

/// The bulk case the tool exists for: several sections, each with its own
/// values, written in one call.
#[tokio::test]
async fn changing_properties_writes_each_section_its_own_values() {
    let scratch = Scratch::new("properties-bulk");
    let state = scratch_book(
        &scratch,
        vec![section("ch1", "1", vec![]), section("ch2", "2", vec![])],
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .change_section_properties(Parameters(properties_args(
            vec![titled("ch1", "The Steppe"), titled("ch2", "The Siege")],
            false,
        )))
        .await
        .unwrap();

    assert!(result.0.saved);
    assert_eq!(
        titles_on_disk(&state),
        vec![
            ("ch1".to_string(), "The Steppe".to_string()),
            ("ch2".to_string(), "The Siege".to_string()),
        ]
    );
}

/// A bad address anywhere in the list and the book is not written at all, so a
/// miscounted batch cannot land half a chapter list.
#[tokio::test]
async fn one_unknown_path_refuses_the_whole_call() {
    let scratch = Scratch::new("properties-unknown");
    let state = scratch_book(
        &scratch,
        vec![section("ch1", "1", vec![]), section("ch2", "2", vec![])],
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .change_section_properties(Parameters(properties_args(
            vec![titled("ch1", "The Steppe"), titled("ch9", "Nowhere")],
            false,
        )))
        .await
        .map(|_| ())
        .expect_err("no section at ch9");

    assert!(err.message.contains("ch9"), "{}", err.message);
    assert_eq!(
        titles_on_disk(&state),
        vec![
            ("ch1".to_string(), String::new()),
            ("ch2".to_string(), String::new()),
        ],
        "nothing was written"
    );
}

/// `subsection_type` takes two words and refuses anything else by name, rather
/// than falling back on a default the agent did not ask for.
#[tokio::test]
async fn an_unknown_subsection_type_is_refused_by_name() {
    let scratch = Scratch::new("properties-subsection-type");
    let state = scratch_book(&scratch, vec![section("ch1", "1", vec![])]);
    let mcp = super::AetherGraphMcp::new(state);

    let mut entry = titled("ch1", "The Steppe");
    entry.subsection_type = Some("tracks".to_string());

    let err = mcp
        .change_section_properties(Parameters(properties_args(vec![entry], false)))
        .await
        .map(|_| ())
        .expect_err("no such organisation");

    assert!(err.message.contains("tracks"), "{}", err.message);
    assert!(err.message.contains("flows"), "{}", err.message);
}

// ── HINTS ────────────────────────────────────────────────────────────────────

/// A two-page project: the first page recognised, the second not.
///
/// Both pages carry their scan dimensions, because that is what a hint's area is
/// checked against, and the pair is what the warning has to tell apart -- a hint
/// on a recognised page waits for a rescan, a hint on an unrecognised one does
/// not.
fn scratch_hinting(scratch: &Scratch) -> crate::state::AppState {
    let projects_dir = scratch.0.clone();
    storage::write_project(&projects_dir, "book", &project("book", "A Book")).unwrap();

    let db = PageDb {
        pages: vec![
            Page {
                index: 0,
                name: "11".to_string(),
                scan: "side-011.jpg".to_string(),
                scan_width: 2000,
                scan_height: 3000,
                ..Default::default()
            },
            Page {
                index: 1,
                name: "12".to_string(),
                scan: "side-012.jpg".to_string(),
                scan_width: 2000,
                scan_height: 3000,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let pagedb = storage::pagedb_path(&projects_dir, "book");
    std::fs::create_dir_all(pagedb.parent().unwrap()).unwrap();
    storage::save_page_db(&pagedb, &db).unwrap();

    storage::save_hocr_original(
        &projects_dir,
        "book",
        "side-011.jpg",
        &two_column_hocr().to_hocr_html(),
    )
    .unwrap();

    crate::state::AppState::for_tests(projects_dir)
}

fn hints_on_disk(state: &crate::state::AppState, stem: &str) -> Vec<Hint> {
    let db = storage::load_page_db(&storage::pagedb_path(&state.projects_dir, "book"));
    db.pages
        .iter()
        .find(|p| pages::stem_of(&p.scan) == stem)
        .expect("the page is in the database")
        .hints
        .clone()
}

fn new_hint(page: &str, kind: &str, area: [i32; 4]) -> super::NewHintArgs {
    super::NewHintArgs {
        page: page.to_string(),
        kind: kind.to_string(),
        area: area.to_vec(),
        letter: None,
    }
}

fn add_hint_args(hints: Vec<super::NewHintArgs>) -> super::AddHintsArgs {
    super::AddHintsArgs {
        machine_name: "book".to_string(),
        hints,
    }
}

fn remove_hint_args(removals: Vec<(&str, Vec<usize>)>) -> super::RemoveHintsArgs {
    super::RemoveHintsArgs {
        machine_name: "book".to_string(),
        removals: removals
            .into_iter()
            .map(|(page, indices)| super::HintRemovalArgs {
                page: page.to_string(),
                indices,
            })
            .collect(),
    }
}

/// Set hints directly on disk, for the removal tests, which need a page that
/// already has some.
fn given_hints(state: &crate::state::AppState, stem: &str, hints: Vec<Hint>) {
    let path = storage::pagedb_path(&state.projects_dir, "book");
    let mut db = storage::load_page_db(&path);
    let page = db
        .pages
        .iter_mut()
        .find(|p| pages::stem_of(&p.scan) == stem)
        .expect("the page is in the database");
    page.hints = hints;
    storage::save_page_db(&path, &db).unwrap();
}

fn hint(kind: HintType, area: [u32; 4]) -> Hint {
    Hint {
        hint_type: kind,
        area: PixelRect {
            left: area[0],
            top: area[1],
            right: area[2],
            bottom: area[3],
        },
    }
}

#[tokio::test]
async fn one_call_hints_several_pages_and_reports_each() {
    let scratch = Scratch::new("hints-batch");
    let state = scratch_hinting(&scratch);
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .add_hints(Parameters(add_hint_args(vec![
            new_hint("side-011", "box", [100, 200, 900, 400]),
            new_hint("side-011", "garbage", [0, 0, 60, 60]),
            // By printed name, which is what the user says.
            new_hint("12", "image", [100, 1000, 1900, 2000]),
        ])))
        .await
        .expect("three good hints across two pages")
        .0;

    assert_eq!(result.changed, 3);
    assert_eq!(result.pages.len(), 2, "one entry per page touched");
    assert_eq!(result.pages[0].stem, "side-011");
    assert_eq!(result.pages[0].changed, 2);
    assert_eq!(result.pages[1].name, "12", "pages are named as printed too");

    let first = hints_on_disk(&state, "side-011");
    assert_eq!(first.len(), 2);
    assert_eq!(first[0].hint_type, HintType::Box);
    assert_eq!(
        first[0].area,
        PixelRect { left: 100, top: 200, right: 900, bottom: 400 },
        "the rectangle is stored exactly as given, in scan pixels"
    );
    assert_eq!(hints_on_disk(&state, "side-012").len(), 1);
}

/// The answer carries the page's whole hint list, renumbered, so the agent needs
/// no `get_page` before its next call.
#[tokio::test]
async fn the_answer_numbers_the_hints_from_one() {
    let scratch = Scratch::new("hints-numbering");
    let state = scratch_hinting(&scratch);
    given_hints(
        &state,
        "side-011",
        vec![hint(HintType::Callout, [10, 10, 100, 100])],
    );
    let mcp = super::AetherGraphMcp::new(state);

    let result = mcp
        .add_hints(Parameters(add_hint_args(vec![new_hint(
            "side-011",
            "box",
            [100, 200, 900, 400],
        )])))
        .await
        .expect("one hint onto a page that already has one")
        .0;

    let listed = &result.pages[0].hints;
    assert_eq!(listed.len(), 2, "the whole list, not just what changed");
    assert_eq!(listed[0].index, 1);
    assert_eq!(listed[0].kind, "callout");
    assert_eq!(listed[1].index, 2);
    assert_eq!(listed[1].kind, "box");
}

#[tokio::test]
async fn a_dropcap_keeps_the_letter_it_was_given() {
    let scratch = Scratch::new("hints-dropcap");
    let state = scratch_hinting(&scratch);
    let mcp = super::AetherGraphMcp::new(state.clone());

    let mut entry = new_hint("side-011", "dropcap", [100, 200, 220, 340]);
    entry.letter = Some("W".to_string());

    mcp.add_hints(Parameters(add_hint_args(vec![entry])))
        .await
        .expect("a dropcap with its letter");

    assert_eq!(
        hints_on_disk(&state, "side-011")[0].hint_type,
        HintType::DropCap { letter: "W".to_string() }
    );
}

/// The whole point of validating the batch before touching it: entry 2 is wrong,
/// so entry 1 must not be on the page either.
#[tokio::test]
async fn a_bad_entry_refuses_the_batch_and_writes_nothing() {
    let scratch = Scratch::new("hints-refused");
    let state = scratch_hinting(&scratch);
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .add_hints(Parameters(add_hint_args(vec![
            new_hint("side-011", "box", [100, 200, 900, 400]),
            new_hint("side-011", "garbage", [100, 200, 9000, 400]),
        ])))
        .await
        .map(|_| ())
        .expect_err("the second area runs off the scan");

    assert!(err.message.contains("Entry 2"), "{}", err.message);
    assert!(err.message.contains("right edge"), "{}", err.message);
    assert!(err.message.contains("Nothing was changed"), "{}", err.message);
    assert!(
        hints_on_disk(&state, "side-011").is_empty(),
        "the good entry before it must not have been written"
    );
}

#[tokio::test]
async fn an_unknown_page_in_a_batch_names_the_entry() {
    let scratch = Scratch::new("hints-unknown-page");
    let state = scratch_hinting(&scratch);
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .add_hints(Parameters(add_hint_args(vec![
            new_hint("side-011", "box", [100, 200, 900, 400]),
            new_hint("side-099", "box", [100, 200, 900, 400]),
        ])))
        .await
        .map(|_| ())
        .expect_err("there is no side-099");

    assert!(err.message.contains("Entry 2"), "{}", err.message);
    assert!(hints_on_disk(&state, "side-011").is_empty());
}

#[tokio::test]
async fn removing_takes_the_hints_named_and_renumbers_the_rest() {
    let scratch = Scratch::new("hints-remove");
    let state = scratch_hinting(&scratch);
    given_hints(
        &state,
        "side-011",
        vec![
            hint(HintType::Garbage, [0, 0, 60, 60]),
            hint(HintType::Box, [100, 200, 900, 400]),
            hint(HintType::Image, [100, 1000, 900, 1400]),
        ],
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .remove_hints(Parameters(remove_hint_args(vec![("side-011", vec![1, 3])])))
        .await
        .expect("the first and third hint")
        .0;

    assert_eq!(result.changed, 2);
    let left = hints_on_disk(&state, "side-011");
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].hint_type, HintType::Box, "removal is back to front");
    assert_eq!(result.pages[0].hints[0].index, 1, "what is left is renumbered");
}

#[tokio::test]
async fn an_index_that_is_not_on_the_page_removes_nothing() {
    let scratch = Scratch::new("hints-remove-bad-index");
    let state = scratch_hinting(&scratch);
    given_hints(
        &state,
        "side-011",
        vec![hint(HintType::Garbage, [0, 0, 60, 60])],
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .remove_hints(Parameters(remove_hint_args(vec![("side-011", vec![1, 2])])))
        .await
        .map(|_| ())
        .expect_err("there is no hint 2");

    assert!(err.message.contains("Entry 1"), "{}", err.message);
    assert_eq!(
        hints_on_disk(&state, "side-011").len(),
        1,
        "hint 1 was valid but the entry was refused whole"
    );
}

/// Indices are positions, so two entries about one page cannot both be counted
/// from the same list.
#[tokio::test]
async fn one_page_in_two_removal_entries_is_refused() {
    let scratch = Scratch::new("hints-remove-twice");
    let state = scratch_hinting(&scratch);
    given_hints(
        &state,
        "side-011",
        vec![
            hint(HintType::Garbage, [0, 0, 60, 60]),
            hint(HintType::Box, [100, 200, 900, 400]),
        ],
    );
    let mcp = super::AetherGraphMcp::new(state.clone());

    let err = mcp
        .remove_hints(Parameters(remove_hint_args(vec![
            ("side-011", vec![1]),
            ("11", vec![2]),
        ])))
        .await
        .map(|_| ())
        .expect_err("the same page twice, by its two names");

    assert!(err.message.contains("more than one entry"), "{}", err.message);
    assert_eq!(hints_on_disk(&state, "side-011").len(), 2);
}

/// The one thing the tool cannot do for the user: a hint on a page that already
/// has hOCR waits for a rescan, and a page with none does not.
#[tokio::test]
async fn a_recognised_page_is_reported_as_waiting_for_a_rescan() {
    let scratch = Scratch::new("hints-warning");
    let state = scratch_hinting(&scratch);
    let mcp = super::AetherGraphMcp::new(state);

    let result = mcp
        .add_hints(Parameters(add_hint_args(vec![
            new_hint("side-011", "box", [100, 200, 900, 400]),
            new_hint("side-012", "box", [100, 200, 900, 400]),
        ])))
        .await
        .expect("both pages take the hint")
        .0;

    let warning = result.warnings.join(" ");
    assert!(warning.contains("side-011"), "{warning}");
    assert!(
        !warning.contains("side-012"),
        "a page with no hOCR yet picks the hint up when it is first recognised: {warning}"
    );
    assert!(warning.contains("Recognise"), "{warning}");
}

/// A hint is a page-database fact. It must not rewrite the page's hOCR, and it
/// must not invent a structure the book does not have.
#[tokio::test]
async fn hinting_touches_neither_the_hocr_nor_the_structure() {
    let scratch = Scratch::new("hints-no-side-effects");
    let state = scratch_hinting(&scratch);
    let mcp = super::AetherGraphMcp::new(state.clone());

    mcp.add_hints(Parameters(add_hint_args(vec![new_hint(
        "side-011",
        "box",
        [100, 200, 900, 400],
    )])))
    .await
    .expect("one hint");

    assert!(
        !storage::has_edits(&state.projects_dir, "book", "side-011.jpg"),
        "a hint is not an hOCR edit"
    );
    assert!(
        !storage::structuredb_path(&state.projects_dir, "book").exists(),
        "the syncs must not write a structure database into a book that has none"
    );
    assert!(
        !storage::mappings_dir(&state.projects_dir, "book").exists(),
        "and no mappings either"
    );
}

#[tokio::test]
async fn an_empty_batch_is_refused_rather_than_called_a_success() {
    let scratch = Scratch::new("hints-empty");
    let state = scratch_hinting(&scratch);
    let mcp = super::AetherGraphMcp::new(state);

    assert!(
        mcp.add_hints(Parameters(add_hint_args(vec![])))
            .await
            .map(|_| ())
            .is_err()
    );
    assert!(
        mcp.remove_hints(Parameters(remove_hint_args(vec![])))
            .await
            .map(|_| ())
            .is_err()
    );
}

// ── THE ARRANGEMENT AS A CLIENT SENDS IT ─────────────────────────────────────
//
// An arrangement entry is the one argument in this server that is two shapes at once: a
// bare id for a container being left alone, an object for one being rebuilt. The engine
// is tested against `shuffle::Entry`, so the mapping from a client's JSON onto that is
// what these cover -- a misread entry would look like "leave it alone" and quietly do
// nothing.

/// The two forms of an entry, as they come off the wire.
fn arrangement(json: serde_json::Value) -> Vec<super::shuffle::Entry> {
    let args: super::ShuffleArgs = serde_json::from_value(serde_json::json!({
        "machine_name": "a-book",
        "page": "side-011",
        "kind": "block",
        "arrangement": json,
    }))
    .expect("an arrangement a client could plausibly send");

    args.arrangement
        .iter()
        .map(|entry| match entry {
            super::ArrangementEntry::Untouched(id) => super::shuffle::Entry {
                id: Some(id.clone()),
                children: None,
            },
            super::ArrangementEntry::Rebuilt(c) => super::shuffle::Entry {
                id: c.id.clone(),
                children: c.children.clone(),
            },
        })
        .collect()
}

#[test]
fn a_bare_id_is_a_container_left_alone() {
    let entries = arrangement(serde_json::json!(["par_1_1"]));

    assert_eq!(entries[0].id.as_deref(), Some("par_1_1"));
    assert!(
        entries[0].children.is_none(),
        "a bare id says where a container sits and nothing about what it holds"
    );
}

#[test]
fn an_object_carries_what_its_container_is_to_hold() {
    let entries = arrangement(serde_json::json!([
        {"id": "par_1_7", "children": ["line_1_3", "line_1_22"]},
        {"children": ["line_1_23"]},
    ]));

    assert_eq!(entries[0].id.as_deref(), Some("par_1_7"));
    assert_eq!(
        entries[0].children.as_deref().map(|c| c.len()),
        Some(2)
    );
    assert_eq!(entries[1].id, None, "an entry with no id asks for a minted container");
    assert_eq!(entries[1].children.as_deref().map(|c| c.len()), Some(1));
}

#[test]
fn the_tier_s_own_word_for_its_contents_is_accepted_too() {
    // `children` is what the schema advertises, but an agent writing about blocks reaches
    // for `lines`, and a guess that deserialised as "leave it alone" would be a silent
    // no-op rather than a refusal.
    for (tier, field) in [
        ("carea", "blocks"),
        ("block", "lines"),
        ("line", "words"),
        ("page", "careas"),
    ] {
        let entries = arrangement(serde_json::json!([{"id": "x_1", field: ["y_1"]}]));
        assert_eq!(
            entries[0].children.as_deref(),
            Some(["y_1".to_string()].as_slice()),
            "an arrangement at kind '{tier}' written with '{field}' must not read as \
             'leave it alone'"
        );
    }
}

#[test]
fn an_empty_list_is_an_emptied_container_and_not_an_absent_one() {
    let entries = arrangement(serde_json::json!([{"id": "par_1_9", "children": []}]));

    assert_eq!(
        entries[0].children.as_deref(),
        Some([].as_slice()),
        "an empty list dissolves the container; leaving the field out keeps it"
    );
}

/// A page whose one carea holds two blocks: the shape every shuffle is a variation of.
fn one_column_two_blocks() -> HocrPage {
    hocr_page(vec![carea(
        "block_1_1",
        100,
        900,
        vec![
            paragraph("par_1_1", 200, 3, 60, 48.0),
            paragraph("par_1_2", 400, 2, 60, 48.0),
        ],
    )])
}

fn page_on_disk(state: &crate::state::AppState) -> HocrPage {
    let path = storage::hocr_active_path(&state.projects_dir, "book", "side-011").unwrap();
    let html = std::fs::read_to_string(path).unwrap();
    crate::hocr_parser::parse(&html, crate::hocr_parser::ParserConfig::default())
        .expect("the page we just wrote")
}

fn shuffle_args(kind: &str, arrangement: Vec<super::ArrangementEntry>) -> super::ShuffleArgs {
    super::ShuffleArgs {
        machine_name: "book".to_string(),
        page: "side-011".to_string(),
        kind: kind.to_string(),
        arrangement,
        keep_empty: None,
    }
}

fn rebuilt(id: Option<&str>, children: &[&str]) -> super::ArrangementEntry {
    super::ArrangementEntry::Rebuilt(super::RebuiltContainer {
        id: id.map(|i| i.to_string()),
        children: Some(children.iter().map(|c| c.to_string()).collect()),
    })
}

#[tokio::test]
async fn a_shuffle_reaches_the_page_on_disk() {
    let scratch = Scratch::new("shuffle-write");
    let state = scratch_project(&scratch, vec![], &one_column_two_blocks());
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .shuffle(Parameters(shuffle_args(
            "block",
            vec![rebuilt(
                Some("par_1_1"),
                &[
                    "par_1_1_l0",
                    "par_1_1_l1",
                    "par_1_1_l2",
                    "par_1_2_l0",
                    "par_1_2_l1",
                ],
            )],
        )))
        .await
        .expect("two blocks the book sets as one paragraph")
        .0;

    assert!(result.changed);
    assert_eq!(result.dissolved, vec!["par_1_2".to_string()]);
    assert_eq!(result.containers.len(), 1);
    assert_eq!(result.containers[0].children.len(), 5);

    let written = page_on_disk(&state);
    assert_eq!(written.careas[0].blocks.len(), 1, "and it survives the round trip");
    assert_eq!(
        written.careas[0].blocks[0]
            .lines
            .iter()
            .map(|l| l.id.clone())
            .collect::<Vec<_>>(),
        vec!["par_1_1_l0", "par_1_1_l1", "par_1_1_l2", "par_1_2_l0", "par_1_2_l1"],
    );
}

#[tokio::test]
async fn a_minted_block_keeps_its_id_through_the_write() {
    let scratch = Scratch::new("shuffle-mint");
    let state = scratch_project(&scratch, vec![], &one_column_two_blocks());
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .shuffle(Parameters(shuffle_args(
            "block",
            vec![
                rebuilt(None, &["par_1_1_l0", "par_1_1_l1"]),
                rebuilt(None, &["par_1_1_l2", "par_1_2_l0", "par_1_2_l1"]),
            ],
        )))
        .await
        .expect("a page may be re-cut into blocks that did not exist before")
        .0;

    assert_eq!(result.minted.len(), 2);
    let written = page_on_disk(&state);
    assert_eq!(
        written.careas[0]
            .blocks
            .iter()
            .map(|b| b.id.clone())
            .collect::<Vec<_>>(),
        result.minted,
        "the ids the answer gave are the ids on the page"
    );
}

#[tokio::test]
async fn a_refused_shuffle_writes_nothing() {
    let scratch = Scratch::new("shuffle-refused");
    let state = scratch_project(&scratch, vec![], &one_column_two_blocks());
    let mcp = super::AetherGraphMcp::new(state.clone());

    // par_1_2_l1 is left out, so the arrangement is not a permutation.
    let refused = mcp
        .shuffle(Parameters(shuffle_args(
            "block",
            vec![rebuilt(
                Some("par_1_1"),
                &["par_1_1_l0", "par_1_1_l1", "par_1_1_l2", "par_1_2_l0"],
            )],
        )))
        .await;

    assert!(refused.is_err());
    assert!(
        !storage::hocr_edited_path(&state.projects_dir, "book", "side-011").exists(),
        "a refused call must not leave an edited page behind, which would flip has_edits"
    );
}

#[tokio::test]
async fn an_unknown_tier_is_refused_with_the_four_that_exist() {
    let scratch = Scratch::new("shuffle-tier");
    let state = scratch_project(&scratch, vec![], &one_column_two_blocks());
    let mcp = super::AetherGraphMcp::new(state);

    let err = mcp
        .shuffle(Parameters(shuffle_args("word", vec![rebuilt(None, &["x"])])))
        .await
        .map(|_| ())
        .expect_err("a word holds nothing, so there is no word tier");

    assert!(err.message.contains("page"), "{}", err.message);
    assert!(err.message.contains("carea"), "{}", err.message);
}

#[tokio::test]
async fn a_hollow_block_reaches_a_carea_of_its_own_with_its_box_intact() {
    // The block Tesseract emits with a good box and no lines in it: the page is being
    // prepared for a rescan, so the frame has to be on the page afterwards, box and all.
    let scratch = Scratch::new("shuffle-keep-empty");
    let mut fixture = one_column_two_blocks();
    fixture.careas[0].blocks.push(HocrBlock {
        level: "block".to_string(),
        id: "par_1_8".to_string(),
        bbox: crate::hocr_parser::HocrBbox::new(120, 900, 880, 1200),
        lang: None,
        hints: Default::default(),
        metrics: None,
        in_section_pf: None,
        kind: HocrBlockKind::Paragraph,
        lines: vec![],
    });
    let state = scratch_project(&scratch, vec![], &fixture);
    let mcp = super::AetherGraphMcp::new(state.clone());

    let result = mcp
        .shuffle(Parameters(shuffle_args(
            "carea",
            vec![
                rebuilt(Some("block_1_1"), &["par_1_1", "par_1_2"]),
                rebuilt(None, &["par_1_8"]),
            ],
        )))
        .await
        .expect("a hollow block can be put in a carea of its own")
        .0;

    assert!(result.changed);
    let written = page_on_disk(&state);
    assert_eq!(written.careas.len(), 2);
    let hollow = &written.careas[1].blocks[0];
    assert_eq!(hollow.id, "par_1_8");
    assert!(hollow.lines.is_empty(), "it is still empty on disk");
    assert_eq!(
        hollow.bbox.0,
        [120, 900, 880, 1200],
        "and the box a rescan would be aimed at came through the file unchanged"
    );
}

#[tokio::test]
async fn keep_empty_leaves_the_frame_on_the_page_it_writes() {
    // Stripping a paragraph's lines out and leaving its frame: without the flag the block
    // would be dissolved, and a rescan would have nothing to be aimed at.
    let scratch = Scratch::new("shuffle-frame-write");
    let state = scratch_project(&scratch, vec![], &one_column_two_blocks());
    let mcp = super::AetherGraphMcp::new(state.clone());

    let mut args = shuffle_args(
        "block",
        vec![
            rebuilt(
                Some("par_1_1"),
                &[
                    "par_1_1_l0",
                    "par_1_1_l1",
                    "par_1_1_l2",
                    "par_1_2_l0",
                    "par_1_2_l1",
                ],
            ),
            rebuilt(Some("par_1_2"), &[]),
        ],
    );
    args.keep_empty = Some(true);

    let result = mcp
        .shuffle(Parameters(args))
        .await
        .expect("a frame held open on purpose")
        .0;

    assert!(result.dissolved.is_empty(), "{:?}", result.dissolved);
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.contains("par_1_2") && w.contains("rescan")),
        "the agent is told what it now has: {:?}",
        result.warnings
    );

    let written = page_on_disk(&state);
    let frames: Vec<&String> = written.careas[0]
        .blocks
        .iter()
        .filter(|b| b.lines.is_empty())
        .map(|b| &b.id)
        .collect();
    assert_eq!(frames, vec!["par_1_2"], "the emptied block is still in the file");
}
