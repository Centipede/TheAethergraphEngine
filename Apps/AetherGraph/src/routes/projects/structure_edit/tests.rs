use super::*;
use crate::hocr_parser::FlowSchema;
use crate::routes::projects::models::{CodeStyle, Headline, LevelScheme};
use crate::routes::projects::structure_fixtures::*;
use crate::routes::projects::structure_paths::walk;
use crate::routes::projects::structure_validate::{ProblemKind, may_save, validate};

/// A project whose vocabulary is `main` (the default) and `infoboxes`.
fn project_with_flows() -> Project {
    let mut project = project();
    project.flows = vec![
        FlowSchema {
            name: "main".to_string(),
            description: None,
            is_default: true,
            color: None,
        },
        FlowSchema {
            name: "infoboxes".to_string(),
            description: None,
            is_default: false,
            color: None,
        },
    ];
    project
}

fn coded(db: &StructureDb, project: &Project) -> Vec<(String, String)> {
    walk(db, project)
        .into_iter()
        .map(|row| (row.path_full, row.path_coded))
        .collect()
}

/// A chapter with two sections under it, no flows.
fn chapter() -> StructureDb {
    db(vec![with_sections(
        sec("ch4", SectionKind::Chapter, Some("4")),
        vec![
            sec("sec1", SectionKind::Section, Some("1")),
            sec("sec2", SectionKind::Section, Some("2")),
        ],
    )])
}

// ── ADD FLOWS ────────────────────────────────────────────────────────

/// The operation the whole screen is built around: the existing sections move
/// down into the default track, every machine path beneath changes, and not one
/// coded path does.
#[test]
fn adding_flows_reparents_the_existing_sections_without_moving_a_coded_path() {
    let project = project_with_flows();
    let mut tree = chapter();
    let before: Vec<String> = coded(&tree, &project)
        .into_iter()
        .map(|(_, c)| c)
        .collect();

    let report = add_flows(
        &mut tree,
        &project,
        &["ch4".to_string()],
        &["main".to_string(), "infoboxes".to_string()],
    )
    .unwrap();

    assert_eq!(
        coded(&tree, &project),
        vec![
            ("ch4".to_string(), "4".to_string()),
            ("ch4.main".to_string(), "4".to_string()),
            ("ch4.main.sec1".to_string(), "4.1".to_string()),
            ("ch4.main.sec2".to_string(), "4.2".to_string()),
            ("ch4.infoboxes".to_string(), "4.infoboxes".to_string()),
        ]
    );

    // The sections' own coded paths, unchanged. The flow nodes are new.
    let after: Vec<String> = coded(&tree, &project)
        .into_iter()
        .filter(|(full, _)| full.ends_with("sec1") || full.ends_with("sec2") || full == "ch4")
        .map(|(_, c)| c)
        .collect();
    assert_eq!(before, after);

    assert!(report.changed.iter().any(|line| line.contains("2 sections moved down")));
    assert_eq!(validate(&tree, &project), vec![]);
}

/// The tool assigns the default itself rather than saving a parent that names
/// none, which is the invariant it exists to keep.
#[test]
fn adding_flows_names_the_default_and_leaves_it_codeless() {
    let project = project_with_flows();
    let mut tree = chapter();
    add_flows(&mut tree, &project, &["ch4".to_string()], &["main".to_string()]).unwrap();

    let chapter = structure_paths::find(&tree, "ch4").unwrap();
    assert_eq!(chapter.subsection_type, SubsectionType::Flows);
    assert_eq!(chapter.subsection_default_flow.as_deref(), Some("main"));

    let main = structure_paths::find(&tree, "ch4.main").unwrap();
    assert_eq!(main.number_code, None, "the default track carries no code");
    assert_eq!(validate(&tree, &project), vec![]);
}

#[test]
fn a_flow_name_the_project_does_not_list_refuses_the_whole_call() {
    let project = project_with_flows();
    let mut tree = chapter();

    let error = add_flows(
        &mut tree,
        &project,
        &["ch4".to_string()],
        &["main".to_string(), "sidenotes".to_string()],
    )
    .unwrap_err();

    assert!(error.contains("sidenotes"), "{error}");
    assert!(error.contains("main, infoboxes"), "{error}");
    // Refused means nothing moved.
    assert_eq!(
        structure_paths::find(&tree, "ch4").unwrap().subsection_type,
        SubsectionType::Sections
    );
}

#[test]
fn a_book_marking_no_default_flow_is_told_to_mark_one() {
    let mut project = project_with_flows();
    for flow in &mut project.flows {
        flow.is_default = false;
    }
    let mut tree = chapter();

    let error = add_flows(&mut tree, &project, &["ch4".to_string()], &["main".to_string()])
        .unwrap_err();
    assert!(error.contains("default"), "{error}");
}

/// A book whose default flow is called `body` has to behave exactly like one that
/// calls it `main`: the marking is what counts, not the name.
#[test]
fn the_marking_rather_than_the_name_makes_a_flow_the_default() {
    let mut project = project();
    project.flows = vec![FlowSchema {
        name: "body".to_string(),
        description: None,
        is_default: true,
        color: None,
    }];
    let mut tree = chapter();

    add_flows(&mut tree, &project, &["ch4".to_string()], &["body".to_string()]).unwrap();

    assert_eq!(
        structure_paths::find(&tree, "ch4")
            .unwrap()
            .subsection_default_flow
            .as_deref(),
        Some("body")
    );
    assert_eq!(
        coded(&tree, &project)
            .into_iter()
            .find(|(full, _)| full == "ch4.body.sec2")
            .map(|(_, c)| c),
        Some("4.2".to_string()),
        "the default flow is transparent, exactly as main would be"
    );
}

/// Dragging down the table selects a part and the chapters inside it, and
/// pressing *Add to sections* on that is a reasonable thing to want. It used to
/// fail: reorganising the part moved its chapters one level down, and the
/// chapters' own paths were stale by the time their turn came.
#[test]
fn a_selection_spanning_a_parent_and_its_children_reorganises_both() {
    let project = project_with_flows();
    let mut tree = db(vec![with_sections(
        sec("part2", SectionKind::Part, Some("2")),
        vec![
            with_sections(
                sec("ch1", SectionKind::Chapter, Some("1")),
                vec![sec("sec1", SectionKind::Section, Some("1"))],
            ),
            sec("ch2", SectionKind::Chapter, Some("2")),
        ],
    )]);

    // Parent first in the list, which is the order the table hands over.
    add_flows(
        &mut tree,
        &project,
        &[
            "part2".to_string(),
            "part2.ch1".to_string(),
            "part2.ch2".to_string(),
        ],
        &["main".to_string()],
    )
    .unwrap();

    // The part holds a default flow; the chapters are inside it, each with a
    // default flow of its own.
    assert!(structure_paths::find(&tree, "part2.main.ch1.main.sec1").is_some());
    assert!(structure_paths::find(&tree, "part2.main.ch2.main").is_some());
    assert_eq!(validate(&tree, &project), vec![]);

    // And not one coded path moved, which is the promise the whole tool rests
    // on.
    assert_eq!(
        coded(&tree, &project)
            .into_iter()
            .filter(|(full, _)| full.ends_with("sec1"))
            .map(|(_, c)| c)
            .collect::<Vec<_>>(),
        vec!["2.1.1".to_string()]
    );
}

#[test]
fn adding_a_flow_twice_changes_nothing_the_second_time() {
    let project = project_with_flows();
    let mut tree = chapter();
    let names = ["main".to_string(), "infoboxes".to_string()];

    add_flows(&mut tree, &project, &["ch4".to_string()], &names).unwrap();
    let report = add_flows(&mut tree, &project, &["ch4".to_string()], &names).unwrap();

    assert!(report.changed.is_empty(), "{:?}", report.changed);
    assert!(report.skipped.iter().any(|l| l.contains("already there")));
    assert_eq!(
        structure_paths::find(&tree, "ch4").unwrap().subsections.len(),
        2
    );
}

// ── REMOVE FLOWS ─────────────────────────────────────────────────────

/// The inverse, and the reason *Remove from sections* is safe to offer: the
/// sections come back up and no coded path moves.
#[test]
fn removing_the_default_flow_lifts_its_sections_back_up() {
    let project = project_with_flows();
    let mut tree = chapter();
    let before = coded(&tree, &project);

    add_flows(&mut tree, &project, &["ch4".to_string()], &["main".to_string()]).unwrap();
    remove_flows(&mut tree, &["ch4".to_string()], &["main".to_string()], false).unwrap();

    assert_eq!(coded(&tree, &project), before);
    assert_eq!(
        structure_paths::find(&tree, "ch4").unwrap().subsection_type,
        SubsectionType::Sections
    );
    assert_eq!(validate(&tree, &project), vec![]);
}

#[test]
fn a_flow_that_still_holds_sections_is_not_removed_by_default() {
    let project = project_with_flows();
    let mut tree = chapter();
    add_flows(
        &mut tree,
        &project,
        &["ch4".to_string()],
        &["main".to_string(), "infoboxes".to_string()],
    )
    .unwrap();
    structure_paths::find_mut(&mut tree, "ch4.infoboxes")
        .unwrap()
        .subsections = vec![sec("box1", SectionKind::Subsection, Some("1"))];

    let report = remove_flows(
        &mut tree,
        &["ch4".to_string()],
        &["infoboxes".to_string()],
        false,
    )
    .unwrap();

    assert!(report.changed.is_empty());
    assert!(report.skipped.iter().any(|l| l.contains("no undo")), "{:?}", report.skipped);
    assert!(structure_paths::find(&tree, "ch4.infoboxes").is_some());

    // Opted into, it goes, and says what went with it.
    let report = remove_flows(
        &mut tree,
        &["ch4".to_string()],
        &["infoboxes".to_string()],
        true,
    )
    .unwrap();
    assert!(report.changed.iter().any(|l| l.contains("discarding")));
    assert!(structure_paths::find(&tree, "ch4.infoboxes").is_none());
}

/// Removing the default flow while other tracks remain would leave the parent
/// with no default, which is a tree that cannot be saved. Refused rather than
/// saved and reported.
#[test]
fn the_default_flow_is_kept_while_other_tracks_remain() {
    let project = project_with_flows();
    let mut tree = chapter();
    add_flows(
        &mut tree,
        &project,
        &["ch4".to_string()],
        &["main".to_string(), "infoboxes".to_string()],
    )
    .unwrap();

    let report = remove_flows(&mut tree, &["ch4".to_string()], &["main".to_string()], false)
        .unwrap();

    assert!(report.changed.is_empty());
    assert!(structure_paths::find(&tree, "ch4.main").is_some());
    assert_eq!(validate(&tree, &project), vec![]);
}

/// Removing every track in one press has to work whichever way round the names
/// came: the default is kept while others remain, so taking it first would skip
/// it and leave the operator pressing the button twice.
#[test]
fn removing_every_track_takes_the_default_last_whatever_the_order() {
    let project = project_with_flows();

    for names in [
        vec!["main".to_string(), "infoboxes".to_string()],
        vec!["infoboxes".to_string(), "main".to_string()],
    ] {
        let mut tree = chapter();
        let before = coded(&tree, &project);
        add_flows(
            &mut tree,
            &project,
            &["ch4".to_string()],
            &["main".to_string(), "infoboxes".to_string()],
        )
        .unwrap();

        remove_flows(&mut tree, &["ch4".to_string()], &names, false).unwrap();

        assert_eq!(
            structure_paths::find(&tree, "ch4").unwrap().subsection_type,
            SubsectionType::Sections,
            "listed as {names:?}"
        );
        assert_eq!(coded(&tree, &project), before, "listed as {names:?}");
    }
}

// ── SUBSECTION TYPE ──────────────────────────────────────────────────

/// Flipping the word has to do the work, or it leaves a tree that cannot be
/// saved.
#[test]
fn switching_a_parent_to_flows_creates_the_default_track_and_moves_its_children() {
    let project = project_with_flows();
    let mut tree = chapter();

    set_subsection_type(&mut tree, &project, "ch4", SubsectionType::Flows).unwrap();

    assert!(structure_paths::find(&tree, "ch4.main.sec1").is_some());
    assert_eq!(validate(&tree, &project), vec![]);

    set_subsection_type(&mut tree, &project, "ch4", SubsectionType::Sections).unwrap();
    assert!(structure_paths::find(&tree, "ch4.sec1").is_some());
    assert_eq!(validate(&tree, &project), vec![]);
}

#[test]
fn switching_back_to_sections_is_refused_while_parallel_tracks_remain() {
    let project = project_with_flows();
    let mut tree = chapter();
    add_flows(
        &mut tree,
        &project,
        &["ch4".to_string()],
        &["main".to_string(), "infoboxes".to_string()],
    )
    .unwrap();

    let error = set_subsection_type(&mut tree, &project, "ch4", SubsectionType::Sections)
        .unwrap_err();
    assert!(error.contains("infoboxes"), "{error}");
}

// ── HEADLINES INTO SECTIONS ──────────────────────────────────────────

fn heading(page: &str, block_id: &str, kind: SectionKind, title: &str) -> NewSection {
    NewSection {
        page: page.to_string(),
        block_id: block_id.to_string(),
        kind,
        title: title.to_string(),
    }
}

/// A book with four headlines and no sections, which is where every migrated
/// project starts.
fn headlines_only() -> StructureDb {
    StructureDb {
        sections: vec![],
        headlines: vec![
            Headline {
                page: "9".to_string(),
                block_id: "par_1_1".to_string(),
                is_linked: false,
                kind: Some(SectionKind::Part),
            },
            Headline {
                page: "11".to_string(),
                block_id: "par_1_1".to_string(),
                is_linked: false,
                kind: Some(SectionKind::Chapter),
            },
        ],
    }
}

#[test]
fn headlines_become_root_sections_with_the_levels_path_prefix() {
    let project = project();
    let mut tree = headlines_only();

    let report = add_sections(
        &mut tree,
        &project,
        None,
        &[
            heading("9", "par_1_1", SectionKind::Part, "  Part One  "),
            heading("11", "par_1_1", SectionKind::Chapter, "The Mongol Invasion"),
        ],
    )
    .unwrap();

    assert_eq!(report.changed.len(), 2);
    let part = structure_paths::find(&tree, "part1").unwrap();
    assert_eq!(part.kind, SectionKind::Part);
    assert_eq!(part.title, "Part One", "the heading's words, trimmed");
    assert!(part.is_linked);
    assert_eq!(part.headline.as_ref().unwrap().page, "9");
    // Codes come from a sweep over a tier, not from the order headings were
    // picked in, so a new section arrives without one.
    assert_eq!(part.number_code, None);

    // `ch1`, from the chapter level's own prefix rather than the part's.
    assert!(structure_paths::find(&tree, "ch1").is_some());

    // And the rows they came from are linked now.
    assert!(tree.headlines.iter().all(|h| h.is_linked));
}

#[test]
fn headlines_can_be_added_under_a_section() {
    let project = project();
    let mut tree = chapter();

    add_sections(
        &mut tree,
        &project,
        Some("ch4"),
        &[heading("11", "par_1_1", SectionKind::Section, "A Small Section")],
    )
    .unwrap();

    // `sec1` and `sec2` are taken by the fixture, so the new one counts past
    // them rather than colliding.
    assert!(structure_paths::find(&tree, "ch4.sec3").is_some());
}

/// Selecting a range in the outliner is a rough gesture, and rows already dealt
/// with should not punish it.
#[test]
fn a_heading_that_is_already_a_section_is_skipped_rather_than_added_twice() {
    let project = project();
    let mut tree = headlines_only();
    let sources = [heading("9", "par_1_1", SectionKind::Part, "Part One")];

    add_sections(&mut tree, &project, None, &sources).unwrap();
    let report = add_sections(&mut tree, &project, None, &sources).unwrap();

    assert!(report.changed.is_empty());
    assert!(report.skipped[0].contains("already a section, at part1"), "{:?}", report.skipped);
    assert_eq!(tree.sections.len(), 1);
}

/// A parent organised into flows has flows for children, so a section cannot
/// hang directly under it. Refused with the tracks named, rather than saved and
/// then refused by validation with nothing to point at.
#[test]
fn adding_under_a_parent_organised_into_flows_is_refused_and_names_the_tracks() {
    let project = project_with_flows();
    let mut tree = chapter();
    add_flows(
        &mut tree,
        &project,
        &["ch4".to_string()],
        &["main".to_string(), "infoboxes".to_string()],
    )
    .unwrap();

    let error = add_sections(
        &mut tree,
        &project,
        Some("ch4"),
        &[heading("11", "par_1_1", SectionKind::Section, "A Section")],
    )
    .unwrap_err();

    assert!(error.contains("main"), "{error}");
    assert!(error.contains("infoboxes"), "{error}");

    // Under the track itself it works.
    add_sections(
        &mut tree,
        &project,
        Some("ch4.infoboxes"),
        &[heading("11", "par_1_1", SectionKind::Section, "A Box")],
    )
    .unwrap();
    assert!(structure_paths::find(&tree, "ch4.infoboxes.sec1").is_some());
}

// ── ORGANISING HEADINGS ──────────────────────────────────────────────

fn row(page: &str, block_id: &str, kind: SectionKind) -> Headline {
    Headline {
        page: page.to_string(),
        block_id: block_id.to_string(),
        is_linked: false,
        kind: Some(kind),
    }
}

/// A placement context over the pages named, in that order, with no flow
/// assignments: a book whose careas nobody has sorted into tracks yet, which is
/// the ordinary case.
fn placement(pages: &[&str]) -> PlacementContext {
    PlacementContext {
        page_order: pages
            .iter()
            .enumerate()
            .map(|(index, page)| ((*page).to_string(), index))
            .collect(),
        block_flows: HashMap::new(),
    }
}

/// Every headline of `db`, as the batch the operator picks when they select the
/// whole outline.
fn whole_outline(db: &StructureDb) -> Vec<NewSection> {
    db.headlines
        .iter()
        .map(|row| {
            heading(
                &row.page,
                &row.block_id,
                row.kind.unwrap(),
                &format!("{} {}", row.page, row.block_id),
            )
        })
        .collect()
}

fn paths(db: &StructureDb, project: &Project) -> Vec<String> {
    walk(db, project)
        .into_iter()
        .map(|row| row.path_full)
        .collect()
}

/// The job in one press, on the book the note describes: an H3 printed on page
/// 3 before the book's first Part, then a Part, then levels the book skips as it
/// pleases. Nothing is refused for the skips -- the rule is "the last heading
/// above it that stands shallower", and a heading with none lands at the root.
#[test]
fn organising_files_each_heading_under_the_nearest_shallower_heading_above_it() {
    let project = project();
    let mut tree = StructureDb {
        sections: vec![],
        headlines: vec![
            row("3", "par_1_1", SectionKind::Subsection),
            row("10", "par_1_1", SectionKind::Part),
            row("10", "par_2_1", SectionKind::Subsection),
            row("11", "par_1_1", SectionKind::Chapter),
            row("12", "par_1_1", SectionKind::Section),
        ],
    };
    let sources = whole_outline(&tree);

    let report = organise_sections(
        &mut tree,
        &project,
        &sources,
        &placement(&["3", "10", "11", "12"]),
    )
    .unwrap();

    assert_eq!(
        paths(&tree, &project),
        vec![
            // Before any Part, so it has nothing to hang from.
            "subsec1",
            "part1",
            "part1.subsec1",
            "part1.ch1",
            "part1.ch1.sec1",
        ]
    );
    assert_eq!(report.changed.len(), 5);
    assert!(
        report.changed[0].contains("at the root of the book"),
        "{:?}",
        report.changed
    );
    assert!(
        report.changed[4].contains("under part1.ch1"),
        "{:?}",
        report.changed
    );
    assert!(tree.headlines.iter().all(|h| h.is_linked));
}

/// Picked bottom-up, which is what dragging up the outline gives you. The batch
/// is sorted into reading order before anything is placed, or each heading
/// would be filed under the one printed after it.
#[test]
fn the_batch_is_placed_in_reading_order_however_it_was_picked() {
    let project = project();
    let mut tree = StructureDb {
        sections: vec![],
        headlines: vec![
            row("10", "par_1_1", SectionKind::Chapter),
            row("11", "par_1_1", SectionKind::Section),
        ],
    };
    let mut sources = whole_outline(&tree);
    sources.reverse();

    organise_sections(&mut tree, &project, &sources, &placement(&["10", "11"])).unwrap();

    assert_eq!(paths(&tree, &project), vec!["ch1", "ch1.sec1"]);
}

/// Headings of one level become siblings of each other, under the heading that
/// encloses them all.
#[test]
fn headings_of_the_same_level_become_siblings() {
    let project = project();
    let mut tree = StructureDb {
        sections: vec![],
        headlines: vec![
            row("10", "par_1_1", SectionKind::Chapter),
            row("11", "par_1_1", SectionKind::Section),
            row("12", "par_1_1", SectionKind::Section),
            row("13", "par_1_1", SectionKind::Chapter),
            row("14", "par_1_1", SectionKind::Section),
        ],
    };
    let sources = whole_outline(&tree);

    organise_sections(
        &mut tree,
        &project,
        &sources,
        &placement(&["10", "11", "12", "13", "14"]),
    )
    .unwrap();

    assert_eq!(
        paths(&tree, &project),
        vec!["ch1", "ch1.sec1", "ch1.sec2", "ch2", "ch2.sec1"]
    );
}

/// A heading printed between two sections already in the tree is inserted
/// between them, not appended. `number_level` renders a code from a section's
/// position among its siblings, so an appended middle section would come out
/// numbered wrong -- and the sweep is what settles codes.
#[test]
fn a_heading_is_inserted_in_reading_order_among_the_siblings_it_joins() {
    let project = project();
    let mut tree = StructureDb {
        sections: vec![with_sections(
            {
                let mut chapter = sec("ch1", SectionKind::Chapter, Some("1"));
                chapter.headline = Some(SectionHeadline {
                    page: "10".to_string(),
                    block_id: "par_1_1".to_string(),
                });
                chapter
            },
            vec![
                {
                    let mut first = sec("sec1", SectionKind::Section, Some("1"));
                    first.headline = Some(SectionHeadline {
                        page: "11".to_string(),
                        block_id: "par_1_1".to_string(),
                    });
                    first
                },
                {
                    let mut third = sec("sec2", SectionKind::Section, Some("2"));
                    third.headline = Some(SectionHeadline {
                        page: "13".to_string(),
                        block_id: "par_1_1".to_string(),
                    });
                    third
                },
            ],
        )],
        headlines: vec![
            row("10", "par_1_1", SectionKind::Chapter),
            row("11", "par_1_1", SectionKind::Section),
            row("12", "par_1_1", SectionKind::Section),
            row("13", "par_1_1", SectionKind::Section),
        ],
    };

    organise_sections(
        &mut tree,
        &project,
        &[heading("12", "par_1_1", SectionKind::Section, "The Middle")],
        &placement(&["10", "11", "12", "13"]),
    )
    .unwrap();

    let chapter = structure_paths::find(&tree, "ch1").unwrap();
    let order: Vec<&str> = chapter
        .subsections
        .iter()
        .map(|s| s.path_id.as_str())
        .collect();
    assert_eq!(order, vec!["sec1", "sec3", "sec2"], "between them, not after");

    // And a sweep now numbers them by that order, which is the whole point.
    number_level(&mut tree, &project, SectionKind::Section, Some("ch1"), true).unwrap();
    let chapter = structure_paths::find(&tree, "ch1").unwrap();
    let codes: Vec<Option<&str>> = chapter
        .subsections
        .iter()
        .map(|s| s.number_code.as_deref())
        .collect();
    assert_eq!(codes, vec![Some("1"), Some("2"), Some("3")]);
}

/// A heading already anchored to a section is left alone, as `add_sections`
/// leaves it: selecting the whole outline a second time is a rough gesture and
/// must not double the tree.
#[test]
fn organising_twice_changes_nothing_the_second_time() {
    let project = project();
    let mut tree = StructureDb {
        sections: vec![],
        headlines: vec![
            row("10", "par_1_1", SectionKind::Chapter),
            row("11", "par_1_1", SectionKind::Section),
        ],
    };
    let sources = whole_outline(&tree);
    let context = placement(&["10", "11"]);

    organise_sections(&mut tree, &project, &sources, &context).unwrap();
    let report = organise_sections(&mut tree, &project, &sources, &context).unwrap();

    assert!(report.changed.is_empty());
    assert_eq!(report.skipped.len(), 2);
    assert!(
        report.skipped[0].contains("already a section, at ch1"),
        "{:?}",
        report.skipped
    );
    assert_eq!(paths(&tree, &project), vec!["ch1", "ch1.sec1"]);
}

/// Note 1: under a parent organised into tracks, the heading's own flow decides
/// which track it is filed in. A heading with no flow goes into the default
/// flow, which is exactly what it is there for.
#[test]
fn a_heading_is_filed_in_the_track_its_block_sits_in() {
    let project = project_with_flows();
    let mut tree = StructureDb {
        sections: vec![with_flows(
            {
                let mut chapter = sec("ch1", SectionKind::Chapter, Some("1"));
                chapter.headline = Some(SectionHeadline {
                    page: "10".to_string(),
                    block_id: "par_1_1".to_string(),
                });
                chapter
            },
            "main",
            vec![
                sec("main", SectionKind::Section, None),
                sec("infoboxes", SectionKind::Section, Some("infoboxes")),
            ],
        )],
        headlines: vec![
            row("10", "par_1_1", SectionKind::Chapter),
            row("11", "par_1_1", SectionKind::Section),
            row("12", "par_1_1", SectionKind::Section),
        ],
    };
    let mut context = placement(&["10", "11", "12"]);
    context.block_flows.insert(
        ("12".to_string(), "par_1_1".to_string()),
        "infoboxes".to_string(),
    );

    organise_sections(
        &mut tree,
        &project,
        &[
            heading("11", "par_1_1", SectionKind::Section, "In the body"),
            heading("12", "par_1_1", SectionKind::Section, "In a box"),
        ],
        &context,
    )
    .unwrap();

    assert!(structure_paths::find(&tree, "ch1.main.sec1").is_some());
    assert!(structure_paths::find(&tree, "ch1.infoboxes.sec1").is_some());
}

/// A track the parent does not carry is reported rather than created: flow
/// names are the project's vocabulary, and `add_flows` is where tracks come
/// from.
#[test]
fn a_flow_the_parent_does_not_carry_is_reported_rather_than_added() {
    let project = project_with_flows();
    let mut tree = StructureDb {
        sections: vec![with_flows(
            {
                let mut chapter = sec("ch1", SectionKind::Chapter, Some("1"));
                chapter.headline = Some(SectionHeadline {
                    page: "10".to_string(),
                    block_id: "par_1_1".to_string(),
                });
                chapter
            },
            "main",
            vec![sec("main", SectionKind::Section, None)],
        )],
        headlines: vec![
            row("10", "par_1_1", SectionKind::Chapter),
            row("11", "par_1_1", SectionKind::Section),
        ],
    };
    let mut context = placement(&["10", "11"]);
    context.block_flows.insert(
        ("11".to_string(), "par_1_1".to_string()),
        "infoboxes".to_string(),
    );

    let report = organise_sections(
        &mut tree,
        &project,
        &[heading("11", "par_1_1", SectionKind::Section, "In a box")],
        &context,
    )
    .unwrap();

    assert!(report.changed.is_empty());
    assert!(
        report.skipped[0].contains("carries no 'infoboxes'"),
        "{:?}",
        report.skipped
    );
}

/// A heading on a page the book does not name cannot be placed, and a section
/// whose own heading cannot be placed is no use as a parent. Both are reported:
/// a silent skip here reads as "it did nothing", which is the one answer that
/// would send somebody looking in the wrong place.
#[test]
fn what_cannot_be_placed_is_reported() {
    let project = project();
    let mut tree = StructureDb {
        sections: vec![{
            let mut orphan = sec("ch1", SectionKind::Chapter, Some("1"));
            orphan.headline = Some(SectionHeadline {
                page: "gone".to_string(),
                block_id: "par_1_1".to_string(),
            });
            orphan
        }],
        headlines: vec![row("11", "par_1_1", SectionKind::Section)],
    };

    let report = organise_sections(
        &mut tree,
        &project,
        &[
            heading("11", "par_1_1", SectionKind::Section, "A Section"),
            heading("404", "par_1_1", SectionKind::Section, "Nowhere"),
        ],
        &placement(&["11"]),
    )
    .unwrap();

    assert!(
        report.skipped.iter().any(|line| line.starts_with("404 ")),
        "{:?}",
        report.skipped
    );
    assert!(
        report
            .skipped
            .iter()
            .any(|line| line.starts_with("ch1:") && line.contains("cannot be placed")),
        "{:?}",
        report.skipped
    );
    // The placeable one still landed, at the root: the unplaceable chapter
    // could not stand above it.
    assert_eq!(paths(&tree, &project), vec!["ch1", "sec1"]);
}

/// Nothing picked is a mistake worth naming, not an empty success.
#[test]
fn organising_nothing_is_an_error() {
    let project = project();
    let mut tree = StructureDb {
        sections: vec![],
        headlines: vec![],
    };
    let error = organise_sections(&mut tree, &project, &[], &placement(&[])).unwrap_err();
    assert!(error.contains("Pick them in the outline"), "{error}");
}

// ── DELETING ─────────────────────────────────────────────────────────

#[test]
fn a_section_holding_subsections_is_not_deleted_by_default() {
    let mut tree = chapter();

    let report = delete_sections(&mut tree, &["ch4".to_string()], false).unwrap();
    assert!(report.changed.is_empty());
    assert!(report.skipped[0].contains("no undo"), "{:?}", report.skipped);
    assert!(structure_paths::find(&tree, "ch4").is_some());

    // A leaf goes without ceremony.
    delete_sections(&mut tree, &["ch4.sec1".to_string()], false).unwrap();
    assert!(structure_paths::find(&tree, "ch4.sec1").is_none());
    assert!(structure_paths::find(&tree, "ch4.sec2").is_some());

    // Opted into, the subtree goes and the report says how much went with it.
    let report = delete_sections(&mut tree, &["ch4".to_string()], true).unwrap();
    assert!(report.changed[0].contains("with the 1 subsections"), "{:?}", report.changed);
    assert!(tree.sections.is_empty());
}

/// Deleting a default flow outright would leave its parent organised into flows
/// with no default flow -- a tree that cannot be saved. Sent to the tool that
/// does it properly instead.
#[test]
fn a_default_flow_is_not_deleted_through_the_delete_button() {
    let project = project_with_flows();
    let mut tree = chapter();
    add_flows(&mut tree, &project, &["ch4".to_string()], &["main".to_string()]).unwrap();

    let report = delete_sections(&mut tree, &["ch4.main".to_string()], true).unwrap();

    assert!(report.changed.is_empty());
    assert!(
        report.skipped[0].contains("Remove from sections"),
        "{:?}",
        report.skipped
    );
    assert_eq!(validate(&tree, &project), vec![]);
}

// ── PROPERTIES ───────────────────────────────────────────────────────

/// `change_properties` over a single section, which is what most of these ask
/// about. The batch has tests of its own below.
fn change_one_section(
    db: &mut StructureDb,
    path_full: &str,
    props: &SectionProperties,
    reassign: bool,
) -> Result<EditReport, String> {
    change_properties(
        db,
        &project(),
        &[path_full.to_string()],
        props,
        None,
        reassign,
    )
}

#[test]
fn properties_are_written_where_they_are_unset_and_skipped_where_they_are_not() {
    let mut tree = chapter();

    let report = change_one_section(
        &mut tree,
        "ch4.sec1",
        &SectionProperties {
            number_code: Some("9".to_string()),
            pure_title: Some("The Mongol Invasion".to_string()),
            ..Default::default()
        },
        false,
    )
    .unwrap();

    let sec1 = structure_paths::find(&tree, "ch4.sec1").unwrap();
    assert_eq!(sec1.number_code.as_deref(), Some("1"), "already set, kept");
    assert_eq!(sec1.pure_title.as_deref(), Some("The Mongol Invasion"));
    assert!(report.skipped.iter().any(|l| l.contains("already '1'")), "{:?}", report.skipped);
    assert_eq!(report.changed.len(), 1);

    // Opted into, the set value is replaced and the change is reported both
    // ways round, so the old value is still on the record.
    let report = change_one_section(
        &mut tree,
        "ch4.sec1",
        &SectionProperties {
            number_code: Some("9".to_string()),
            ..Default::default()
        },
        true,
    )
    .unwrap();
    assert_eq!(
        structure_paths::find(&tree, "ch4.sec1")
            .unwrap()
            .number_code
            .as_deref(),
        Some("9")
    );
    assert!(report.changed[0].contains("'1' -> '9'"), "{}", report.changed[0]);
}

#[test]
fn a_path_id_rename_needs_reassign_and_says_what_it_moves() {
    let mut tree = chapter();

    let report = change_one_section(
        &mut tree,
        "ch4.sec1",
        &SectionProperties {
            path_id: Some("intro".to_string()),
            ..Default::default()
        },
        false,
    )
    .unwrap();
    assert!(report.changed.is_empty());
    assert!(structure_paths::find(&tree, "ch4.sec1").is_some());

    let report = change_one_section(
        &mut tree,
        "ch4.sec1",
        &SectionProperties {
            path_id: Some("intro".to_string()),
            ..Default::default()
        },
        true,
    )
    .unwrap();
    assert!(report.changed[0].contains("descendant"), "{}", report.changed[0]);
    assert!(structure_paths::find(&tree, "ch4.intro").is_some());
}

#[test]
fn an_unknown_path_is_an_error_rather_than_a_silent_no_op() {
    let mut tree = chapter();
    assert!(
        change_one_section(&mut tree, "ch9", &SectionProperties::default(), false)
            .unwrap_err()
            .contains("ch9")
    );
}

/// The case the properties pane's multiple selection exists for: the same
/// machine name under each of several chapters. Nothing about it is a
/// collision -- `path_id` is unique among siblings, and these are not siblings.
#[test]
fn one_path_id_over_a_pick_in_different_parents_is_the_ordinary_case() {
    let project = project();
    let mut tree = db(vec![
        with_sections(
            sec("ch1", SectionKind::Chapter, Some("1")),
            vec![sec("endnotes", SectionKind::Section, Some("9"))],
        ),
        with_sections(
            sec("ch2", SectionKind::Chapter, Some("2")),
            vec![sec("back", SectionKind::Section, Some("9"))],
        ),
    ]);

    change_properties(
        &mut tree,
        &project,
        &["ch1.endnotes".to_string(), "ch2.back".to_string()],
        &SectionProperties {
            path_id: Some("notes".to_string()),
            ..Default::default()
        },
        None,
        true,
    )
    .unwrap();

    assert!(structure_paths::find(&tree, "ch1.notes").is_some());
    assert!(structure_paths::find(&tree, "ch2.notes").is_some());
    assert_eq!(validate(&tree, &project), vec![]);
}

/// A pick holding a section and one of its own descendants. Renaming the parent
/// moves the child's address, so the child is written first -- shallowest-first
/// would send the batch looking for a path that no longer names anything.
#[test]
fn a_pick_holding_a_parent_and_its_child_is_written_deepest_first() {
    let project = project();
    let mut tree = chapter();

    let report = change_properties(
        &mut tree,
        &project,
        &["ch4".to_string(), "ch4.sec1".to_string()],
        &SectionProperties {
            title: Some("Appendix".to_string()),
            path_id: Some("app".to_string()),
            ..Default::default()
        },
        None,
        true,
    )
    .unwrap();

    assert!(structure_paths::find(&tree, "app.app").is_some(), "{:?}", report.changed);
    assert!(structure_paths::find(&tree, "app.sec2").is_some(), "the untouched sibling");
    assert_eq!(
        structure_paths::find(&tree, "app").unwrap().title,
        "Appendix"
    );
}

/// The pick that cannot be served: one `path_id` across two actual siblings.
/// The operation itself writes it -- validating is the caller's job, and the
/// caller works on a clone -- so what this pins is that the tree it produces is
/// refused, which is how the request comes to change nothing at all.
#[test]
fn one_path_id_over_a_pick_of_siblings_leaves_a_tree_that_cannot_be_saved() {
    let project = project();
    let mut tree = chapter();

    change_properties(
        &mut tree,
        &project,
        &["ch4.sec1".to_string(), "ch4.sec2".to_string()],
        &SectionProperties {
            path_id: Some("notes".to_string()),
            ..Default::default()
        },
        None,
        true,
    )
    .unwrap();

    let problems = validate(&tree, &project);
    assert!(
        problems.iter().any(|p| p.kind == ProblemKind::DuplicateSiblingPathId),
        "{problems:?}"
    );
    assert!(!may_save(&problems));
}

/// What the agent's tool sends: a list where every entry carries its own
/// values. One book, one write, forty different titles.
#[test]
fn a_batch_writes_each_section_its_own_values() {
    let project = project();
    let mut tree = chapter();

    let report = change_many(
        &mut tree,
        &project,
        &[
            SectionEdit {
                path_full: "ch4.sec1".to_string(),
                props: SectionProperties {
                    pure_title: Some("The Steppe".to_string()),
                    ..Default::default()
                },
                subsection_type: None,
            },
            SectionEdit {
                path_full: "ch4.sec2".to_string(),
                props: SectionProperties {
                    pure_title: Some("The Siege".to_string()),
                    ..Default::default()
                },
                subsection_type: None,
            },
        ],
        false,
    )
    .unwrap();

    assert_eq!(
        structure_paths::find(&tree, "ch4.sec1")
            .unwrap()
            .pure_title
            .as_deref(),
        Some("The Steppe")
    );
    assert_eq!(
        structure_paths::find(&tree, "ch4.sec2")
            .unwrap()
            .pure_title
            .as_deref(),
        Some("The Siege")
    );
    assert_eq!(report.changed.len(), 2);
    assert_eq!(validate(&tree, &project), vec![]);
}

/// A batch holding a section and one of its own descendants, each with its own
/// values. The child is written first, against the address it still has.
#[test]
fn a_batch_holding_a_parent_and_its_child_is_written_deepest_first() {
    let project = project();
    let mut tree = chapter();

    change_many(
        &mut tree,
        &project,
        &[
            SectionEdit {
                path_full: "ch4".to_string(),
                props: SectionProperties {
                    path_id: Some("app".to_string()),
                    title: Some("Appendix".to_string()),
                    ..Default::default()
                },
                subsection_type: None,
            },
            SectionEdit {
                path_full: "ch4.sec1".to_string(),
                props: SectionProperties {
                    title: Some("Sources".to_string()),
                    ..Default::default()
                },
                subsection_type: None,
            },
        ],
        true,
    )
    .unwrap();

    assert_eq!(structure_paths::find(&tree, "app").unwrap().title, "Appendix");
    assert_eq!(
        structure_paths::find(&tree, "app.sec1").unwrap().title,
        "Sources"
    );
}

/// Two entries for one section: a request with no single answer -- which of the
/// two titles did they mean? -- so it is refused before anything is written.
#[test]
fn a_section_named_twice_refuses_the_whole_batch() {
    let project = project();
    let mut tree = chapter();

    let error = change_many(
        &mut tree,
        &project,
        &[
            SectionEdit {
                path_full: "ch4.sec1".to_string(),
                props: SectionProperties {
                    title: Some("One".to_string()),
                    ..Default::default()
                },
                subsection_type: None,
            },
            SectionEdit {
                path_full: "ch4.sec1".to_string(),
                props: SectionProperties {
                    title: Some("Two".to_string()),
                    ..Default::default()
                },
                subsection_type: None,
            },
        ],
        true,
    )
    .unwrap_err();

    assert!(error.contains("ch4.sec1"), "{error}");
    assert!(error.contains("twice"), "{error}");
    assert!(
        structure_paths::find(&tree, "ch4.sec1")
            .unwrap()
            .title
            .is_empty(),
        "nothing was written"
    );
}

/// One bad address and none of the batch lands, including the entries that came
/// before it in the list: a half-applied rename is worse than a refusal.
#[test]
fn an_unknown_path_anywhere_in_a_batch_leaves_the_tree_untouched() {
    let project = project();
    let mut tree = chapter();

    let error = change_many(
        &mut tree,
        &project,
        &[
            SectionEdit {
                path_full: "ch4.sec1".to_string(),
                props: SectionProperties {
                    pure_title: Some("The Steppe".to_string()),
                    ..Default::default()
                },
                subsection_type: None,
            },
            SectionEdit {
                path_full: "ch9".to_string(),
                props: SectionProperties::default(),
                subsection_type: None,
            },
        ],
        true,
    )
    .unwrap_err();

    assert!(error.contains("ch9"), "{error}");
    assert!(
        structure_paths::find(&tree, "ch4.sec1")
            .unwrap()
            .pure_title
            .is_none(),
        "the entry before the bad one did not land either"
    );
}

/// An entry cannot address a section by an address another entry in the same
/// call creates: every path is read against the book as it stood.
#[test]
fn a_batch_cannot_address_a_section_by_an_address_it_is_about_to_create() {
    let project = project();
    let mut tree = chapter();

    let error = change_many(
        &mut tree,
        &project,
        &[
            SectionEdit {
                path_full: "ch4.sec1".to_string(),
                props: SectionProperties {
                    path_id: Some("intro".to_string()),
                    ..Default::default()
                },
                subsection_type: None,
            },
            SectionEdit {
                path_full: "ch4.intro".to_string(),
                props: SectionProperties {
                    title: Some("Opening".to_string()),
                    ..Default::default()
                },
                subsection_type: None,
            },
        ],
        true,
    )
    .unwrap_err();

    assert!(error.contains("ch4.intro"), "{error}");
}

// ── NUMBERING ────────────────────────────────────────────────────────

#[test]
fn numbering_a_level_fills_the_gaps_and_leaves_the_rest() {
    let project = project();
    let mut tree = db(vec![with_sections(
        sec("ch4", SectionKind::Chapter, Some("4")),
        vec![
            sec("sec1", SectionKind::Section, Some("A")),
            sec("sec2", SectionKind::Section, None),
            sec("sec3", SectionKind::Section, None),
        ],
    )]);

    let report = number_level(&mut tree, &project, SectionKind::Section, None, false).unwrap();

    let codes: Vec<Option<String>> = structure_paths::find(&tree, "ch4")
        .unwrap()
        .subsections
        .iter()
        .map(|s| s.number_code.clone())
        .collect();
    assert_eq!(
        codes,
        vec![
            Some("A".to_string()),
            Some("2".to_string()),
            Some("3".to_string())
        ],
        "the hand-written code stays; the ordinals are positions, not a recount"
    );
    assert!(report.skipped.iter().any(|l| l.contains("already 'A'")));
}

#[test]
fn numbering_renders_in_the_levels_own_style() {
    let mut project = project();
    project.levels = vec![LevelScheme {
        code_style: CodeStyle::UpperRoman,
        ..LevelScheme::conventional(SectionKind::Chapter)
    }];
    let mut tree = db(vec![
        sec("ch1", SectionKind::Chapter, None),
        sec("ch2", SectionKind::Chapter, None),
        sec("ch3", SectionKind::Chapter, None),
        sec("ch4", SectionKind::Chapter, None),
    ]);

    number_level(&mut tree, &project, SectionKind::Chapter, None, false).unwrap();

    assert_eq!(
        tree.sections
            .iter()
            .map(|s| s.number_code.clone().unwrap())
            .collect::<Vec<_>>(),
        vec!["I", "II", "III", "IV"]
    );
}

#[test]
fn numbering_can_be_scoped_to_one_subtree() {
    let project = project();
    let mut tree = db(vec![
        with_sections(
            sec("ch1", SectionKind::Chapter, Some("1")),
            vec![sec("sec1", SectionKind::Section, None)],
        ),
        with_sections(
            sec("ch2", SectionKind::Chapter, Some("2")),
            vec![sec("sec1", SectionKind::Section, None)],
        ),
    ]);

    number_level(&mut tree, &project, SectionKind::Section, Some("ch2"), false).unwrap();

    assert_eq!(
        structure_paths::find(&tree, "ch1.sec1")
            .unwrap()
            .number_code,
        None
    );
    assert_eq!(
        structure_paths::find(&tree, "ch2.sec1")
            .unwrap()
            .number_code
            .as_deref(),
        Some("1")
    );
}

/// A flow's code stands for a track rather than a position, so a sweep must not
/// touch it -- numbering `infoboxes` by where it sits would put a meaningless
/// code in every citation beneath it.
#[test]
fn numbering_never_touches_a_flow() {
    let project = project_with_flows();
    let mut tree = chapter();
    add_flows(
        &mut tree,
        &project,
        &["ch4".to_string()],
        &["main".to_string(), "infoboxes".to_string()],
    )
    .unwrap();

    number_level(&mut tree, &project, SectionKind::Section, None, true).unwrap();

    assert_eq!(
        structure_paths::find(&tree, "ch4.main").unwrap().number_code,
        None,
        "the default track still carries no code"
    );
    assert_eq!(
        structure_paths::find(&tree, "ch4.infoboxes")
            .unwrap()
            .number_code
            .as_deref(),
        Some("infoboxes"),
        "and the parallel track keeps the code it got from its name"
    );
    assert_eq!(validate(&tree, &project), vec![]);
}
