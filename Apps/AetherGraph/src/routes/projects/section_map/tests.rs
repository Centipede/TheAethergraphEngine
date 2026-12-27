use super::*;
use crate::routes::projects::models::{Page, SectionHeadline, SectionKind};
use crate::routes::projects::structure_fixtures::{book_on_disk, Scratch};

// ── BUILDERS ─────────────────────────────────────────────────────────

/// A paragraph that says nothing about either of its edges: the state every
/// block is in before Bridge mode has looked at the page.
fn par(id: &str) -> BlockFact {
    BlockFact {
        id: id.to_string(),
        kind: ContentKind::Paragraph,
        hocr_kind: HocrBlockKind::Paragraph,
        break_from_preceding: Evidence::Untested,
        break_from_following: Evidence::Untested,
        in_section_pf: None,
    }
}

/// A paragraph the operator has marked as continuing the block before it.
fn continues(id: &str) -> BlockFact {
    BlockFact {
        break_from_preceding: Evidence::Assigned(false),
        ..par(id)
    }
}

fn heading(id: &str) -> BlockFact {
    BlockFact {
        kind: ContentKind::Heading,
        hocr_kind: HocrBlockKind::Chapter,
        ..par(id)
    }
}

fn image(id: &str) -> BlockFact {
    BlockFact {
        kind: ContentKind::Image,
        ..par(id)
    }
}

/// One page, one carea, no flow.
fn page(name: &str, blocks: Vec<BlockFact>) -> PageFacts {
    PageFacts {
        page_name: name.to_string(),
        careas: vec![CareaFact { flow: None, blocks }],
    }
}

/// One page whose careas each carry a track.
fn page_tracks(name: &str, careas: Vec<(Option<&str>, Vec<BlockFact>)>) -> PageFacts {
    PageFacts {
        page_name: name.to_string(),
        careas: careas
            .into_iter()
            .map(|(flow, blocks)| CareaFact {
                flow: flow.map(str::to_string),
                blocks,
            })
            .collect(),
    }
}

fn section(path_id: &str, headline: Option<(&str, &str)>) -> Section {
    Section {
        path_id: path_id.to_string(),
        kind: SectionKind::Section,
        title: String::new(),
        number_code: None,
        pure_title: None,
        title_prefix: None,
        subsection_default_flow: None,
        is_linked: headline.is_some(),
        is_orphaned: false,
        is_suggested: false,
        headline: headline.map(|(page, block_id)| SectionHeadline {
            page: page.to_string(),
            block_id: block_id.to_string(),
        }),
        subsection_type: SubsectionType::Sections,
        subsections: vec![],
    }
}

fn with_sections(mut parent: Section, children: Vec<Section>) -> Section {
    parent.subsection_type = SubsectionType::Sections;
    parent.subsections = children;
    parent
}

fn with_flows(mut parent: Section, default: &str, children: Vec<Section>) -> Section {
    parent.subsection_type = SubsectionType::Flows;
    parent.subsection_default_flow = Some(default.to_string());
    parent.subsections = children;
    parent
}

fn db(sections: Vec<Section>) -> StructureDb {
    StructureDb {
        sections,
        headlines: vec![],
    }
}

/// The mapping of one section, as `(content kind, [(page, [block ids])])`, which
/// is short enough to compare in a test without drowning the assertion.
fn shape(map: &BookMap, path_full: &str) -> Vec<(ContentKind, Vec<(String, Vec<String>)>)> {
    map.mappings
        .iter()
        .find(|m| m.path_full == path_full)
        .unwrap_or_else(|| panic!("no mapping for {path_full}: {:?}", paths(map)))
        .content_blocks
        .iter()
        .map(|block| {
            (
                block.kind,
                block
                    .blocks
                    .iter()
                    .map(|run| (run.page.clone(), run.textblocks.clone()))
                    .collect(),
            )
        })
        .collect()
}

fn paths(map: &BookMap) -> Vec<&str> {
    map.mappings.iter().map(|m| m.path_full.as_str()).collect()
}

fn run(page: &str, blocks: &[&str]) -> (String, Vec<String>) {
    (
        page.to_string(),
        blocks.iter().map(|b| b.to_string()).collect(),
    )
}

// ── CUTTING AT HEADLINES ─────────────────────────────────────────────

#[test]
fn a_section_runs_from_its_headline_to_the_next() {
    let tree = db(vec![
        section("ch1", Some(("10", "par1"))),
        section("ch2", Some(("10", "par4"))),
    ]);
    let pages = vec![page(
        "10",
        vec![heading("par1"), par("par2"), par("par3"), heading("par4"), par("par5")],
    )];

    let map = build("book", &tree, &pages);

    assert_eq!(paths(&map), vec!["ch1", "ch2"]);
    assert_eq!(
        shape(&map, "ch1"),
        vec![
            (ContentKind::Heading, vec![run("10", &["par1"])]),
            (ContentKind::Paragraph, vec![run("10", &["par2"])]),
            (ContentKind::Paragraph, vec![run("10", &["par3"])]),
        ]
    );
    assert_eq!(
        shape(&map, "ch2"),
        vec![
            (ContentKind::Heading, vec![run("10", &["par4"])]),
            (ContentKind::Paragraph, vec![run("10", &["par5"])]),
        ]
    );
}

#[test]
fn a_section_runs_on_across_pages_until_the_next_headline() {
    let tree = db(vec![
        section("ch1", Some(("10", "par1"))),
        section("ch2", Some(("12", "par1"))),
    ]);
    let pages = vec![
        page("10", vec![heading("par1"), par("par2")]),
        page("11", vec![par("par1"), par("par2")]),
        page("12", vec![heading("par1")]),
    ];

    let map = build("book", &tree, &pages);

    assert_eq!(
        shape(&map, "ch1"),
        vec![
            (ContentKind::Heading, vec![run("10", &["par1"])]),
            (ContentKind::Paragraph, vec![run("10", &["par2"])]),
            (ContentKind::Paragraph, vec![run("11", &["par1"])]),
            (ContentKind::Paragraph, vec![run("11", &["par2"])]),
        ],
        "page 11 carries no heading, so it all belongs to the chapter still open"
    );
}

#[test]
fn blocks_before_the_first_heading_belong_to_no_section() {
    let tree = db(vec![section("ch1", Some(("10", "par3")))]);
    let pages = vec![page(
        "10",
        vec![par("par1"), par("par2"), heading("par3"), par("par4")],
    )];

    let map = build("book", &tree, &pages);

    assert_eq!(map.blocks_unassigned, 2, "front matter is placed nowhere");
    assert_eq!(
        shape(&map, "ch1"),
        vec![
            (ContentKind::Heading, vec![run("10", &["par3"])]),
            (ContentKind::Paragraph, vec![run("10", &["par4"])]),
        ]
    );
    assert!(
        !map.assignments
            .get("10")
            .unwrap()
            .contains_key("par1"),
        "an unplaced block must carry no back-reference"
    );
}

#[test]
fn a_subsection_takes_its_part_of_its_parents_stream() {
    let tree = db(vec![with_sections(
        section("ch1", Some(("10", "par1"))),
        vec![section("sec1", Some(("10", "par3")))],
    )]);
    let pages = vec![page(
        "10",
        vec![heading("par1"), par("par2"), heading("par3"), par("par4")],
    )];

    let map = build("book", &tree, &pages);

    assert_eq!(
        shape(&map, "ch1"),
        vec![
            (ContentKind::Heading, vec![run("10", &["par1"])]),
            (ContentKind::Paragraph, vec![run("10", &["par2"])]),
        ],
        "the chapter keeps only what precedes its first subsection"
    );
    assert_eq!(
        shape(&map, "ch1.sec1"),
        vec![
            (ContentKind::Heading, vec![run("10", &["par3"])]),
            (ContentKind::Paragraph, vec![run("10", &["par4"])]),
        ]
    );
    assert_eq!(
        map.assignments.get("10").unwrap().get("par4").unwrap(),
        "ch1.sec1",
        "the back-reference names the deepest section, not the chapter"
    );
}

#[test]
fn a_section_with_no_headline_gets_nothing_and_takes_nothing_away() {
    let tree = db(vec![with_sections(
        section("ch1", Some(("10", "par1"))),
        vec![section("sec1", None)],
    )]);
    let pages = vec![page("10", vec![heading("par1"), par("par2")])];

    let map = build("book", &tree, &pages);

    assert_eq!(paths(&map), vec!["ch1"]);
    assert_eq!(
        shape(&map, "ch1"),
        vec![
            (ContentKind::Heading, vec![run("10", &["par1"])]),
            (ContentKind::Paragraph, vec![run("10", &["par2"])]),
        ],
        "a floating subsection must not swallow its parent's content"
    );
}

#[test]
fn an_orphaned_section_cuts_nothing_and_its_blocks_fall_to_its_parent() {
    // The headline block is still named on the section, which is exactly the
    // trap: trusting it would cut the chapter at a block that may now hold
    // different text.
    let mut orphan = section("sec1", Some(("10", "par3")));
    orphan.is_orphaned = true;
    let tree = db(vec![with_sections(
        section("ch1", Some(("10", "par1"))),
        vec![orphan],
    )]);
    let pages = vec![page(
        "10",
        vec![heading("par1"), par("par2"), par("par3"), par("par4")],
    )];

    let map = build("book", &tree, &pages);

    assert_eq!(paths(&map), vec!["ch1"]);
    assert_eq!(shape(&map, "ch1").len(), 4);
    assert!(
        !map.live_paths.contains("ch1.sec1"),
        "an orphan is not a live path, which is what has its files pruned"
    );
    assert!(map.live_paths.contains("ch1"));
}

// ── FLOWS ARE THE OUTER LOOP ─────────────────────────────────────────

#[test]
fn each_track_is_gathered_across_the_chapter_and_handed_to_its_flow() {
    let tree = db(vec![with_flows(
        section("ch1", Some(("10", "par1"))),
        "main",
        vec![section("main", None), section("footnotes", None)],
    )]);
    let pages = vec![
        page_tracks(
            "10",
            vec![
                (Some("main"), vec![heading("par1"), par("par2")]),
                (Some("footnotes"), vec![par("fn1")]),
            ],
        ),
        page_tracks(
            "11",
            vec![
                (Some("footnotes"), vec![par("fn2")]),
                (Some("main"), vec![par("par3")]),
            ],
        ),
    ];

    let map = build("book", &tree, &pages);

    assert_eq!(
        shape(&map, "ch1.main"),
        vec![
            (ContentKind::Heading, vec![run("10", &["par1"])]),
            (ContentKind::Paragraph, vec![run("10", &["par2"])]),
            (ContentKind::Paragraph, vec![run("11", &["par3"])]),
        ]
    );
    assert_eq!(
        shape(&map, "ch1.footnotes"),
        vec![
            (ContentKind::Paragraph, vec![run("10", &["fn1"])]),
            (ContentKind::Paragraph, vec![run("11", &["fn2"])]),
        ],
        "a flow with no heading in it still holds every block of its track"
    );
}

#[test]
fn a_carea_with_no_track_falls_to_the_default_flow() {
    let tree = db(vec![with_flows(
        section("ch1", Some(("10", "par1"))),
        "main",
        vec![section("main", None), section("footnotes", None)],
    )]);
    let pages = vec![page_tracks(
        "10",
        vec![
            (None, vec![heading("par1")]),
            (Some("nowhere"), vec![par("par2")]),
        ],
    )];

    let map = build("book", &tree, &pages);

    assert_eq!(
        shape(&map, "ch1.main"),
        vec![
            (ContentKind::Heading, vec![run("10", &["par1"])]),
            (ContentKind::Paragraph, vec![run("10", &["par2"])]),
        ],
        "an unnamed track and a track the chapter does not carry both resolve \
         to the default, as flow_container resolves them"
    );
}

#[test]
fn a_footnote_between_two_body_careas_cannot_break_a_body_paragraph() {
    // The reason the flow has to be the outer loop. In document order the
    // footnote sits between the two halves of the paragraph; partitioned by
    // track they are neighbours.
    let tree = db(vec![with_flows(
        section("ch1", Some(("10", "par1"))),
        "main",
        vec![section("main", None), section("footnotes", None)],
    )]);
    let pages = vec![page_tracks(
        "10",
        vec![
            (Some("main"), vec![heading("par1"), par("par2")]),
            (Some("footnotes"), vec![par("fn1")]),
            (Some("main"), vec![continues("par3")]),
        ],
    )];

    let map = build("book", &tree, &pages);

    assert_eq!(
        shape(&map, "ch1.main"),
        vec![
            (ContentKind::Heading, vec![run("10", &["par1"])]),
            (ContentKind::Paragraph, vec![run("10", &["par2", "par3"])]),
        ]
    );
}

#[test]
fn a_flow_can_be_cut_into_sections_of_its_own() {
    let tree = db(vec![with_flows(
        section("ch1", Some(("10", "par1"))),
        "main",
        vec![
            with_sections(section("main", None), vec![section("sec1", Some(("10", "par3")))]),
            section("footnotes", None),
        ],
    )]);
    let pages = vec![page_tracks(
        "10",
        vec![
            (
                Some("main"),
                vec![heading("par1"), par("par2"), heading("par3"), par("par4")],
            ),
            (Some("footnotes"), vec![par("fn1")]),
        ],
    )];

    let map = build("book", &tree, &pages);

    assert_eq!(
        shape(&map, "ch1.main.sec1"),
        vec![
            (ContentKind::Heading, vec![run("10", &["par3"])]),
            (ContentKind::Paragraph, vec![run("10", &["par4"])]),
        ]
    );
    assert_eq!(shape(&map, "ch1.main").len(), 2, "the heading and par2");
}

// ── JOINING WHAT THE PAGES SAY BELONGS TOGETHER ──────────────────────

#[test]
fn a_paragraph_joins_across_a_page_turn() {
    let tree = db(vec![section("ch1", Some(("20", "par17")))]);
    let pages = vec![
        page("20", vec![heading("par17"), par("par18"), par("par19")]),
        page("21", vec![continues("par1"), image("img1")]),
    ];

    let map = build("book", &tree, &pages);

    assert_eq!(
        shape(&map, "ch1"),
        vec![
            (ContentKind::Heading, vec![run("20", &["par17"])]),
            (ContentKind::Paragraph, vec![run("20", &["par18"])]),
            (
                ContentKind::Paragraph,
                vec![run("20", &["par19"]), run("21", &["par1"])]
            ),
            (ContentKind::Image, vec![run("21", &["img1"])]),
        ],
        "the planning document's own example, block for block"
    );
}

#[test]
fn silence_about_an_edge_is_a_break() {
    let tree = db(vec![section("ch1", Some(("10", "par1")))]);
    let pages = vec![page("10", vec![heading("par1"), par("par2"), par("par3")])];

    let map = build("book", &tree, &pages);

    assert_eq!(
        shape(&map, "ch1").len(),
        3,
        "a page nobody has bridged yields one logical block per hOCR block"
    );
}

#[test]
fn either_side_of_the_boundary_can_report_the_continuation() {
    let mut first = par("par2");
    first.break_from_following = Evidence::Assigned(false);
    let tree = db(vec![section("ch1", Some(("10", "par1")))]);
    let pages = vec![page("10", vec![heading("par1"), first, par("par3")])];

    let map = build("book", &tree, &pages);

    assert_eq!(
        shape(&map, "ch1"),
        vec![
            (ContentKind::Heading, vec![run("10", &["par1"])]),
            (ContentKind::Paragraph, vec![run("10", &["par2", "par3"])]),
        ]
    );
}

#[test]
fn the_firmer_verdict_wins_whichever_side_it_is_on() {
    let mut assigned_break = par("par3");
    assigned_break.break_from_preceding = Evidence::Assigned(true);
    let mut suggested_join = par("par2");
    suggested_join.break_from_following = Evidence::Suggested(false);

    let tree = db(vec![section("ch1", Some(("10", "par1")))]);
    let pages = vec![page(
        "10",
        vec![heading("par1"), suggested_join, assigned_break],
    )];

    let map = build("book", &tree, &pages);

    assert_eq!(
        shape(&map, "ch1").len(),
        3,
        "an operator's assigned break outranks a detector's suggestion"
    );
}

#[test]
fn an_equally_firm_disagreement_is_left_as_a_break() {
    let mut says_join = par("par2");
    says_join.break_from_following = Evidence::Assigned(false);
    let mut says_break = par("par3");
    says_break.break_from_preceding = Evidence::Assigned(true);

    let tree = db(vec![section("ch1", Some(("10", "par1")))]);
    let pages = vec![page("10", vec![heading("par1"), says_join, says_break])];

    let map = build("book", &tree, &pages);

    assert_eq!(
        shape(&map, "ch1").len(),
        3,
        "a conflict stays visible on the page rather than being buried in a \
         joined paragraph"
    );
}

#[test]
fn only_prose_joins() {
    let mut continuing_image = image("img2");
    continuing_image.break_from_preceding = Evidence::Assigned(false);

    let tree = db(vec![section("ch1", Some(("10", "par1")))]);
    let pages = vec![page("10", vec![heading("par1"), image("img1"), continuing_image])];

    let map = build("book", &tree, &pages);

    assert_eq!(
        shape(&map, "ch1"),
        vec![
            (ContentKind::Heading, vec![run("10", &["par1"])]),
            (ContentKind::Image, vec![run("10", &["img1"])]),
            (ContentKind::Image, vec![run("10", &["img2"])]),
        ]
    );
}

#[test]
fn a_heading_that_is_not_a_section_stays_in_its_parents_content() {
    let tree = db(vec![section("ch1", Some(("10", "par1")))]);
    let pages = vec![page("10", vec![heading("par1"), par("par2"), heading("par3")])];

    let map = build("book", &tree, &pages);

    assert_eq!(
        shape(&map, "ch1"),
        vec![
            (ContentKind::Heading, vec![run("10", &["par1"])]),
            (ContentKind::Paragraph, vec![run("10", &["par2"])]),
            (ContentKind::Heading, vec![run("10", &["par3"])]),
        ],
        "a heading the operator has not turned into a section is content, not a cut"
    );
}

// ── THE MAPPING FILE FORMAT ──────────────────────────────────────────

#[test]
fn a_mapping_serialises_the_way_the_planning_document_spells_it() {
    let mapping = SectionMapping {
        book_mn: "somebook".to_string(),
        path_full: "part1.ch7.sec1.point8".to_string(),
        content_blocks: vec![ContentBlock {
            kind: ContentKind::Paragraph,
            blocks: vec![BlockRun {
                page: "20".to_string(),
                textblocks: vec!["par17".to_string(), "par18".to_string()],
            }],
        }],
    };

    let json: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&mapping).unwrap()).unwrap();

    assert_eq!(json["book_mn"], "somebook");
    assert_eq!(json["path_full"], "part1.ch7.sec1.point8");
    assert_eq!(json["content-blocks"][0]["type"], "paragraph");
    assert_eq!(json["content-blocks"][0]["blocks"][0]["page"], "20");
    assert_eq!(
        json["content-blocks"][0]["blocks"][0]["textblocks"][1],
        "par18"
    );
}

#[test]
fn a_compilation_folder_is_only_pruned_when_its_name_is_one_we_wrote() {
    assert!(is_path_full_shaped("part1.ch7.sec1"));
    assert!(is_path_full_shaped("ch1"));
    assert!(is_path_full_shaped("ch-1_a.main"));
    assert!(!is_path_full_shaped("Part1.Ch7"), "path_ids are lowercase");
    assert!(!is_path_full_shaped(".ch1"), "no empty segment");
    assert!(!is_path_full_shaped("ch1."), "no empty segment");
    assert!(!is_path_full_shaped(""));
    assert!(!is_path_full_shaped("../../etc"));
}

// ── THE BACK-REFERENCE IN hOCR ───────────────────────────────────────

#[test]
fn the_back_reference_survives_a_write_and_a_read() {
    let html = r#"<div class="ocr_page" id="p" title="bbox 0 0 100 100">
        <div class="ocr_carea" id="c1" title="bbox 0 0 100 100; flow main">
        <p class="ocr_par" id="par19" title="bbox 1 1 9 9; in_section_pf ch1.main.sec2"></p>
        </div></div>"#;

    let page = crate::hocr_parser::parse(html, ParserConfig::default()).unwrap();
    assert_eq!(
        page.careas[0].blocks[0].in_section_pf.as_deref(),
        Some("ch1.main.sec2")
    );

    let round_tripped =
        crate::hocr_parser::parse(&page.to_hocr_html(), ParserConfig::default()).unwrap();
    assert_eq!(
        round_tripped.careas[0].blocks[0].in_section_pf.as_deref(),
        Some("ch1.main.sec2"),
        "it goes out in the title microformat beside flow, and comes back"
    );
}

#[test]
fn a_block_with_no_section_writes_no_property() {
    let html = r#"<div class="ocr_page" id="p" title="bbox 0 0 100 100">
        <div class="ocr_carea" id="c1" title="bbox 0 0 100 100">
        <p class="ocr_par" id="par1" title="bbox 1 1 9 9"></p>
        </div></div>"#;

    let page = crate::hocr_parser::parse(html, ParserConfig::default()).unwrap();

    assert!(!page.to_hocr_html().contains("in_section_pf"));
}

// ── THE FINGERPRINT THAT KEEPS AN ORDINARY EDIT CHEAP ─────────────────

/// Parse a page, apply `change`, and say whether the fingerprint moved.
fn fingerprint_changes_under(change: impl FnOnce(&mut HocrPage)) -> bool {
    let html = r#"<div class="ocr_page" id="p" title="bbox 0 0 100 100">
        <div class="ocr_carea" id="c1" title="bbox 0 0 100 100; flow main">
        <p class="ocr_par" id="par1" title="bbox 1 1 9 9"><span class="ocr_line" id="l1" title="bbox 1 1 9 9"><span class="ocrx_word" id="w1" title="bbox 1 1 4 9">Mongol</span></span></p>
        </div></div>"#;
    let before = crate::hocr_parser::parse(html, ParserConfig::default()).unwrap();
    let mut after = before.clone();
    change(&mut after);
    fingerprint(&before) != fingerprint(&after)
}

#[test]
fn correcting_a_word_does_not_ask_for_a_rebuild() {
    assert!(!fingerprint_changes_under(|page| {
        page.careas[0].blocks[0].lines[0].words[0].text = "Mongols".to_string();
    }));
}

#[test]
fn a_back_reference_being_written_does_not_ask_for_another_rebuild() {
    assert!(
        !fingerprint_changes_under(|page| {
            page.careas[0].blocks[0].in_section_pf = Some("ch1".to_string());
        }),
        "the derived side is not a reason to derive again"
    );
}

#[test]
fn retyping_a_block_asks_for_a_rebuild() {
    assert!(fingerprint_changes_under(|page| {
        page.careas[0].blocks[0].kind = HocrBlockKind::Chapter;
    }));
}

#[test]
fn bridging_a_block_asks_for_a_rebuild() {
    assert!(fingerprint_changes_under(|page| {
        page.careas[0].blocks[0].hints.break_from_preceding = Evidence::Assigned(false);
    }));
}

#[test]
fn moving_a_carea_to_another_track_asks_for_a_rebuild() {
    assert!(
        fingerprint_changes_under(|page| {
            page.careas[0].flow = Some("footnotes".to_string());
        }),
        "a track change moves the blocks to a different flow section, and \
         nothing else on the page would show it"
    );
}

#[test]
fn removing_a_block_asks_for_a_rebuild() {
    assert!(fingerprint_changes_under(|page| {
        page.careas[0].blocks.clear();
    }));
}

// ── ON DISK ──────────────────────────────────────────────────────────

#[test]
fn a_rebuild_writes_the_mapping_and_the_back_references() {
    let scratch = Scratch::new("rebuild");
    let projects_dir = scratch.0.clone();
    book_on_disk(&projects_dir, &db(vec![section("ch1", Some(("10", "par1")))]));

    let report = rebuild(&projects_dir, "book").unwrap();

    assert_eq!(report.pages_read, 2);
    assert_eq!(report.sections_mapped, 1);
    assert_eq!(report.mappings_written, 1);
    assert_eq!(report.pages_rewritten, 2);

    let written = std::fs::read_to_string(
        storage::mappings_dir(&projects_dir, "book").join("ch1.json"),
    )
    .unwrap();
    let mapping: SectionMapping = serde_json::from_str(&written).unwrap();
    assert_eq!(mapping.book_mn, "book");
    assert_eq!(
        mapping.content_blocks[1].blocks,
        vec![
            BlockRun {
                page: "10".to_string(),
                textblocks: vec!["par2".to_string()],
            },
            BlockRun {
                page: "11".to_string(),
                textblocks: vec!["par1".to_string()],
            }
        ],
        "the paragraph bridged across the page turn is one content block"
    );

    let edited =
        std::fs::read_to_string(storage::hocr_edited_path(&projects_dir, "book", "scan-b")).unwrap();
    assert!(edited.contains("in_section_pf ch1"));
    assert!(
        std::fs::read_to_string(storage::hocr_original_path(&projects_dir, "book", "scan-b"))
            .unwrap()
            .contains("in_section_pf")
            .eq(&false),
        "original.html is what the recogniser produced and is never touched"
    );
}

#[test]
fn a_second_rebuild_writes_nothing() {
    let scratch = Scratch::new("idempotent");
    let projects_dir = scratch.0.clone();
    book_on_disk(&projects_dir, &db(vec![section("ch1", Some(("10", "par1")))]));

    rebuild(&projects_dir, "book").unwrap();
    let report = rebuild(&projects_dir, "book").unwrap();

    assert_eq!(report.mappings_written, 0);
    assert_eq!(report.pages_rewritten, 0);
    assert_eq!(report.mappings_removed, 0);
}

#[test]
fn orphaning_a_section_prunes_its_mapping_and_its_compilation() {
    let scratch = Scratch::new("prune");
    let projects_dir = scratch.0.clone();
    book_on_disk(&projects_dir, &db(vec![section("ch1", Some(("10", "par1")))]));
    rebuild(&projects_dir, "book").unwrap();

    // Stand in for Compile, which does not exist yet: the folder it would have
    // left is what this test is about.
    let compiled = storage::compilations_dir(&projects_dir, "book").join("ch1");
    std::fs::create_dir_all(compiled.join("images")).unwrap();
    std::fs::write(compiled.join("section.json"), "{}").unwrap();

    let mut orphan = section("ch1", Some(("10", "par1")));
    orphan.is_orphaned = true;
    storage::save_structure_db_atomic(
        &storage::structuredb_path(&projects_dir, "book"),
        &db(vec![orphan]),
    )
    .unwrap();

    let report = rebuild(&projects_dir, "book").unwrap();

    assert_eq!(report.mappings_removed, 1);
    assert_eq!(report.compilations_removed, 1);
    assert!(!compiled.exists(), "images and all");
    assert!(
        storage::structuredb_path(&projects_dir, "book").exists(),
        "the section's own properties stay, so an un-orphan can rebuild it"
    );
}

#[test]
fn a_project_with_no_mappings_is_left_alone() {
    let scratch = Scratch::new("untouched");
    let projects_dir = scratch.0.clone();
    book_on_disk(&projects_dir, &db(vec![section("ch1", Some(("10", "par1")))]));

    assert!(!has_mappings(&projects_dir, "book"));
    assert!(
        before_on_disk(&projects_dir, "book", "scan-a").is_none(),
        "a book nobody has compiled pays nothing on a page write"
    );

    rebuild(&projects_dir, "book").unwrap();
    assert!(has_mappings(&projects_dir, "book"));
    assert!(before_on_disk(&projects_dir, "book", "scan-a").is_some());
}

#[test]
fn a_page_write_that_changes_nothing_structural_rebuilds_nothing() {
    let scratch = Scratch::new("cheap");
    let projects_dir = scratch.0.clone();
    book_on_disk(&projects_dir, &db(vec![section("ch1", Some(("10", "par1")))]));
    rebuild(&projects_dir, "book").unwrap();

    let mapping = storage::mappings_dir(&projects_dir, "book").join("ch1.json");
    let before = std::fs::metadata(&mapping).unwrap().modified().unwrap();

    // The tree is emptied behind the mapping's back. A rebuild would notice and
    // prune the file; nothing must, because the page did not change.
    storage::save_structure_db_atomic(
        &storage::structuredb_path(&projects_dir, "book"),
        &StructureDb::default(),
    )
    .unwrap();

    let fingerprint_before = before_on_disk(&projects_dir, "book", "scan-a");
    let page = read_page(&projects_dir, "book", "scan-a").unwrap();
    sync_page(&projects_dir, "book", "scan-a", fingerprint_before, &page);

    assert!(mapping.exists(), "no rebuild should have run");
    assert_eq!(std::fs::metadata(&mapping).unwrap().modified().unwrap(), before);
}

#[test]
fn a_page_write_that_moves_a_block_rebuilds() {
    let scratch = Scratch::new("rebuilds");
    let projects_dir = scratch.0.clone();
    book_on_disk(&projects_dir, &db(vec![section("ch1", Some(("10", "par1")))]));
    rebuild(&projects_dir, "book").unwrap();

    let fingerprint_before = before_on_disk(&projects_dir, "book", "scan-b");
    let mut page = read_page(&projects_dir, "book", "scan-b").unwrap();
    page.careas[0].blocks[0].hints.break_from_preceding = Evidence::Assigned(true);
    page.page_id = "scan-b".to_string();
    storage::save_hocr_edited(&projects_dir, "book", "scan-b", &page.to_hocr_html()).unwrap();

    sync_page(&projects_dir, "book", "scan-b", fingerprint_before, &page);

    let mapping: SectionMapping = serde_json::from_str(
        &std::fs::read_to_string(storage::mappings_dir(&projects_dir, "book").join("ch1.json"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        mapping.content_blocks.len(),
        3,
        "the paragraph no longer continues, so it is two content blocks and a heading"
    );
}


// ── MEASUREMENT ──────────────────────────────────────────────────────

/// The largest real hOCR file in the development `projects/` tree, as
/// `(path, html)`.
///
/// Real bytes matter and the book they came from does not: what a rebuild pays
/// per page is parsing one page of hOCR, and the largest page is the honest
/// figure to scale by. `projects/` is not in the repository, so `None` is the
/// ordinary answer on a fresh checkout.
#[cfg(test)]
fn largest_real_page() -> Option<(PathBuf, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "html") {
                out.push(path);
            }
        }
    }

    let mut found = Vec::new();
    walk(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("projects"),
        &mut found,
    );
    found
        .into_iter()
        .filter_map(|path| {
            let html = std::fs::read_to_string(&path).ok()?;
            Some((path, html))
        })
        .max_by_key(|(_, html)| html.len())
}

/// What a rebuild costs, which is the question the facts cache exists to
/// answer. No optimisation on a guess.
///
/// A diagnostic, not a test: it asserts nothing, and it needs hOCR from the
/// development `projects/` tree. The length of the book is synthetic -- one
/// real page repeated -- and the bytes are not, which is the right way round,
/// since the cost is bytes parsed per page.
///
///     cargo test measure_rebuild_cost -- --ignored --nocapture
#[test]
#[ignore = "diagnostic; run explicitly with --nocapture"]
fn measure_rebuild_cost() {
    const PAGES: usize = 400;
    const PARSES: u32 = 20;

    let Some((source, html)) = largest_real_page() else {
        println!("no hOCR under projects/ to measure; nothing to report");
        return;
    };
    let parsed = crate::hocr_parser::parse(&html, ParserConfig::default())
        .expect("a real page has to parse");
    let blocks: usize = parsed.careas.iter().map(|c| c.blocks.len()).sum();
    println!(
        "page   {}\n       {} KiB, {} careas, {blocks} blocks",
        source.display(),
        html.len() / 1024,
        parsed.careas.len(),
    );

    let started = std::time::Instant::now();
    for _ in 0..PARSES {
        std::hint::black_box(crate::hocr_parser::parse(&html, ParserConfig::default()));
    }
    let per_parse = started.elapsed() / PARSES;
    println!(
        "parse  {:.2} ms per page, so {PAGES} pages is {:.2} s of parsing alone",
        per_parse.as_secs_f64() * 1000.0,
        per_parse.as_secs_f64() * PAGES as f64,
    );

    // A book of PAGES pages, each of them that page, with one chapter opening
    // at its first block. One chapter is enough: the cost is the sweep, and a
    // deeper tree only moves blocks between mappings it already holds.
    let scratch = Scratch::new("measure-rebuild");
    let projects_dir = scratch.0.clone();
    let stems: Vec<String> = (1..=PAGES).map(|n| format!("page-{n:04}")).collect();
    let page_db = PageDb {
        pages: stems
            .iter()
            .enumerate()
            .map(|(i, stem)| Page {
                index: i,
                name: (i + 1).to_string(),
                scan: format!("{stem}.jpg"),
                ..Default::default()
            })
            .collect(),
        next_batch: 0,
    };
    let page_path = storage::pagedb_path(&projects_dir, "book");
    std::fs::create_dir_all(page_path.parent().unwrap()).unwrap();
    storage::save_page_db(&page_path, &page_db).unwrap();
    for stem in &stems {
        storage::save_hocr_original(&projects_dir, "book", stem, &html).unwrap();
    }
    let opening = parsed.careas[0].blocks[0].id.clone();
    storage::save_structure_db_atomic(
        &storage::structuredb_path(&projects_dir, "book"),
        &db(vec![section("ch1", Some(("1", &opening)))]),
    )
    .unwrap();

    let started = std::time::Instant::now();
    let report = rebuild(&projects_dir, "book").unwrap();
    let cold = started.elapsed();
    println!(
        "cold   {:.2} s -- {} pages read, {} rewritten with a back-reference, \
         {} mappings written",
        cold.as_secs_f64(),
        report.pages_read,
        report.pages_rewritten,
        report.mappings_written,
    );

    let started = std::time::Instant::now();
    let report = rebuild(&projects_dir, "book").unwrap();
    let warm = started.elapsed();
    println!(
        "warm   {:.2} s -- {} pages read, {} parsed, {} rewritten, {} mappings \
         written. The figure the cache is about: a sweep that confirms what is \
         already on disk.",
        warm.as_secs_f64(),
        report.pages_read,
        report.pages_parsed,
        report.pages_rewritten,
        report.mappings_written,
    );

    // What one page edit pays before it knows whether it has to rebuild.
    // `fingerprint_on_disk` parses its one page, and the alternative was to
    // answer it out of the cache -- which is why the cache's own cost is broken
    // out here rather than taken on trust. The cache is read whole: there is
    // one file for the book, so a reader after a single page pays for all of
    // it, and that is the figure that has to beat one page of HTML.
    let cache_file = storage::factscache_path(&projects_dir, "book");
    let started = std::time::Instant::now();
    let bytes = std::fs::read(&cache_file).unwrap();
    let cache_bytes = started.elapsed();

    let started = std::time::Instant::now();
    let loaded = cache::FactsCache::load(&projects_dir, "book");
    let cache_load = started.elapsed();

    let stamp = cache::stamp(&projects_dir, "book", &stems[0]).unwrap();
    let mut loaded = loaded;
    let entry = loaded.take_matching(&stems[0], &stamp).unwrap();
    let started = std::time::Instant::now();
    std::hint::black_box(fingerprint_of(&entry.careas));
    let from_facts = started.elapsed();

    let started = std::time::Instant::now();
    std::hint::black_box(before_on_disk(&projects_dir, "book", &stems[0]));
    let by_parsing = started.elapsed();

    println!(
        "guard  {:.2} ms by parsing the one page (what it does)\n\
         cache  {} KiB, {:.2} KiB per page: {:.2} ms to read the bytes, \
         {:.2} ms to read and deserialise it, {:.3} ms to fingerprint one \
         page's facts once in hand",
        by_parsing.as_secs_f64() * 1000.0,
        bytes.len() / 1024,
        bytes.len() as f64 / PAGES as f64 / 1024.0,
        cache_bytes.as_secs_f64() * 1000.0,
        cache_load.as_secs_f64() * 1000.0,
        from_facts.as_secs_f64() * 1000.0,
    );

    // A write that changes nothing a mapping is derived from -- a word-text fix,
    // which is most of an agent's run -- the two ways round: `persist` reading
    // the page again for its before, and `persist_knowing` handed the one the
    // caller already parsed.
    let page = read_page(&projects_dir, "book", &stems[0]).unwrap();
    let started = std::time::Instant::now();
    crate::routes::projects::hocr_edit::persist(&page, &projects_dir, "book", &stems[0]).unwrap();
    let rereading = started.elapsed();

    let before = before_parsed(&projects_dir, "book", &stems[0], &page);
    let started = std::time::Instant::now();
    crate::routes::projects::hocr_edit::persist_knowing(
        &page,
        &projects_dir,
        "book",
        &stems[0],
        before,
    )
    .unwrap();
    let handed = started.elapsed();
    println!(
        "write  {:.2} ms per page write that sweeps nothing, {:.2} ms when the \
         caller hands over the before it already had",
        rereading.as_secs_f64() * 1000.0,
        handed.as_secs_f64() * 1000.0,
    );
}

// ── THE FACTS CACHE ──────────────────────────────────────────────────

#[test]
fn a_second_rebuild_parses_nothing() {
    let scratch = Scratch::new("cache-warm");
    let projects_dir = scratch.0.clone();
    book_on_disk(&projects_dir, &db(vec![section("ch1", Some(("10", "par1")))]));

    let first = rebuild(&projects_dir, "book").unwrap();
    assert_eq!(first.pages_read, 2);
    assert!(first.pages_parsed >= 2, "nothing was cached yet");

    let second = rebuild(&projects_dir, "book").unwrap();
    assert_eq!(second.pages_read, 2, "both pages still contribute their facts");
    assert_eq!(
        second.pages_parsed, 0,
        "the facts were already known, and the files have not moved"
    );
    assert_eq!(second.pages_rewritten, 0);
}

#[test]
fn the_cache_file_round_trips() {
    let scratch = Scratch::new("cache-roundtrip");
    let projects_dir = scratch.0.clone();
    let mut written = cache::FactsCache::default();
    let stamp = cache::Stamp {
        file: "edited".to_string(),
        mtime_ms: 1_767_000_000_000,
        len: 88_065,
    };
    written.put(
        "scan-a".to_string(),
        stamp.clone(),
        vec![CareaFact {
            flow: None,
            blocks: vec![par("par1")],
        }],
    );
    written.save(&projects_dir, "book");
    let mut read = cache::FactsCache::load(&projects_dir, "book");
    let entry = read
        .take_matching("scan-a", &stamp)
        .expect("the entry has to survive the file it was written to");
    assert_eq!(entry.careas[0].blocks[0].id, "par1");
    assert!(
        read.take_matching("scan-a", &stamp).is_none(),
        "an entry handed over is out of the cache, so what is left at the end \
         of a sweep is what the book no longer has"
    );
}

#[test]
fn touching_one_page_re_parses_that_page_alone() {
    let scratch = Scratch::new("cache-touch");
    let projects_dir = scratch.0.clone();
    book_on_disk(&projects_dir, &db(vec![section("ch1", Some(("10", "par1")))]));
    rebuild(&projects_dir, "book").unwrap();
    rebuild(&projects_dir, "book").unwrap();

    // Bridge mode, on one page of a two-page book.
    let mut page = read_page(&projects_dir, "book", "scan-b").unwrap();
    page.careas[0].blocks[0].hints.break_from_preceding = Evidence::Assigned(true);
    page.page_id = "scan-b".to_string();
    storage::save_hocr_edited(&projects_dir, "book", "scan-b", &page.to_hocr_html()).unwrap();

    let report = rebuild(&projects_dir, "book").unwrap();

    assert_eq!(report.pages_read, 2);
    assert_eq!(
        report.pages_parsed, 1,
        "the page that was written is parsed; the one that was not is trusted"
    );
}

#[test]
fn a_deleted_cache_costs_one_sweep_and_nothing_else() {
    let scratch = Scratch::new("cache-deleted");
    let projects_dir = scratch.0.clone();
    book_on_disk(&projects_dir, &db(vec![section("ch1", Some(("10", "par1")))]));
    rebuild(&projects_dir, "book").unwrap();
    let before = std::fs::read_to_string(
        storage::mappings_dir(&projects_dir, "book").join("ch1.json"),
    )
    .unwrap();

    std::fs::remove_file(storage::factscache_path(&projects_dir, "book")).unwrap();
    let report = rebuild(&projects_dir, "book").unwrap();

    assert_eq!(report.pages_parsed, 2, "every page has to be read again");
    assert_eq!(
        report.mappings_written, 0,
        "and comes out saying exactly what it said before"
    );
    assert_eq!(
        std::fs::read_to_string(storage::mappings_dir(&projects_dir, "book").join("ch1.json"))
            .unwrap(),
        before
    );
}

#[test]
fn a_cache_that_will_not_parse_is_a_miss_and_not_a_failure() {
    let scratch = Scratch::new("cache-corrupt");
    let projects_dir = scratch.0.clone();
    book_on_disk(&projects_dir, &db(vec![section("ch1", Some(("10", "par1")))]));
    rebuild(&projects_dir, "book").unwrap();

    // What a crash half-way through a write leaves behind.
    let path = storage::factscache_path(&projects_dir, "book");
    let whole = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, &whole[..whole.len() / 2]).unwrap();

    let report = rebuild(&projects_dir, "book").unwrap();

    assert_eq!(report.pages_parsed, 2);
    let repaired = cache::FactsCache::load(&projects_dir, "book");
    let stamp = cache::stamp(&projects_dir, "book", "scan-a").unwrap();
    assert!(
        {
            let mut repaired = repaired;
            repaired.take_matching("scan-a", &stamp).is_some()
        },
        "and the pass leaves a cache that is whole again"
    );
}

/// The content blocks of `ch1` as the mapping on disk has them.
fn ch1_blocks(projects_dir: &PathBuf) -> Vec<ContentBlock> {
    let mapping: SectionMapping = serde_json::from_str(
        &std::fs::read_to_string(storage::mappings_dir(projects_dir, "book").join("ch1.json"))
            .unwrap(),
    )
    .unwrap();
    mapping.content_blocks
}

#[test]
fn a_page_written_behind_the_mappings_back_still_reaches_them() {
    // What auto-bridge, auto-flow, a rescan and the PDF text import all do:
    // write a page's hOCR directly, then name the stems they wrote. None of
    // them holds a before-and-after fingerprint, and breaks and tracks are
    // precisely what a mapping is derived from.
    let scratch = Scratch::new("sync-stems");
    let projects_dir = scratch.0.clone();
    book_on_disk(&projects_dir, &db(vec![section("ch1", Some(("10", "par1")))]));
    rebuild(&projects_dir, "book").unwrap();
    assert_eq!(
        ch1_blocks(&projects_dir).len(),
        2,
        "a heading, and a paragraph that runs over the page turn"
    );

    let mut page = read_page(&projects_dir, "book", "scan-a").unwrap();
    page.careas[0].blocks[1].hints.break_from_following = Evidence::Assigned(true);
    page.page_id = "scan-a".to_string();
    storage::save_hocr_edited(&projects_dir, "book", "scan-a", &page.to_hocr_html()).unwrap();

    sync_stems(&projects_dir, "book", &["scan-a".to_string()]);

    assert_eq!(
        ch1_blocks(&projects_dir).len(),
        3,
        "the page turn is now a break on both sides' firmest evidence"
    );
}

#[test]
fn a_caller_that_says_it_wrote_a_page_is_believed_over_the_stamp() {
    // The stamp is mtime and length, and two writes in the same millisecond
    // that leave the file the same length are invisible to both -- toggling a
    // break hint does exactly that. Here the cache is handed facts that the
    // file does not support, under a stamp that matches it, which is that race
    // made deterministic.
    let scratch = Scratch::new("sync-forced");
    let projects_dir = scratch.0.clone();
    book_on_disk(&projects_dir, &db(vec![section("ch1", Some(("10", "par1")))]));
    rebuild(&projects_dir, "book").unwrap();

    let stamp = cache::stamp(&projects_dir, "book", "scan-a").unwrap();
    let mut doctored = cache::FactsCache::load(&projects_dir, "book");
    let mut careas = doctored
        .take_matching("scan-a", &stamp)
        .expect("the sweep cached the page")
        .careas;
    careas[0].blocks[1].break_from_following = Evidence::Assigned(true);
    doctored.put("scan-a".to_string(), stamp, careas);
    doctored.save(&projects_dir, "book");

    let trusting = rebuild(&projects_dir, "book").unwrap();
    assert_eq!(trusting.pages_parsed, 0, "the stamp says nothing moved");
    assert_eq!(
        ch1_blocks(&projects_dir).len(),
        3,
        "so the sweep derived the mapping from what the cache claimed"
    );

    let told = rebuild_touching(&projects_dir, "book", &["scan-a".to_string()]).unwrap();

    assert_eq!(told.pages_parsed, 1, "the named page is parsed regardless");
    assert_eq!(
        ch1_blocks(&projects_dir).len(),
        2,
        "and the mapping is back to what the page actually says"
    );
}

#[test]
fn a_before_from_a_page_something_else_rewrote_is_not_trusted() {
    // The cost of letting a writer hand over the fingerprint it took when it
    // parsed: between that parse and the write, the page may have been written
    // by somebody else -- the UI while an agent was thinking. The handed-over
    // fingerprint then describes a state this write is not replacing, and
    // comparing against it would skip a sweep the book needs.
    let scratch = Scratch::new("before-stale");
    let projects_dir = scratch.0.clone();
    book_on_disk(&projects_dir, &db(vec![section("ch1", Some(("10", "par1")))]));
    rebuild(&projects_dir, "book").unwrap();
    assert_eq!(ch1_blocks(&projects_dir).len(), 2);

    // Our writer reads the page and takes its before.
    let mine = read_page(&projects_dir, "book", "scan-b").unwrap();
    let before = before_parsed(&projects_dir, "book", "scan-b", &mine);
    assert!(before.is_some());

    // Somebody else writes the page first, and the mapping follows them.
    let mut theirs = read_page(&projects_dir, "book", "scan-b").unwrap();
    theirs.careas[0].blocks[0].hints.break_from_preceding = Evidence::Assigned(true);
    theirs.careas[0].blocks[0].hints.break_from_following = Evidence::Assigned(true);
    theirs.page_id = "scan-b".to_string();
    crate::routes::projects::hocr_edit::persist(&theirs, &projects_dir, "book", "scan-b").unwrap();
    assert_eq!(ch1_blocks(&projects_dir).len(), 3, "their edit took");

    // Now ours lands, putting the page back as it read it. Nothing changed from
    // where our writer was standing, and everything changed from where the book
    // is: the stale before has to be dropped.
    crate::routes::projects::hocr_edit::persist_knowing(
        &mine,
        &projects_dir,
        "book",
        "scan-b",
        before,
    )
    .unwrap();

    assert_eq!(
        ch1_blocks(&projects_dir).len(),
        2,
        "the sweep ran against what was actually on disk"
    );
}
