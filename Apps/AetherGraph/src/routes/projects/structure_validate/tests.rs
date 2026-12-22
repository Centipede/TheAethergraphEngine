use super::*;
use crate::routes::projects::models::SectionKind;
use crate::routes::projects::structure_fixtures::*;

fn kinds(problems: &[StructureProblem]) -> Vec<(&str, ProblemKind)> {
    problems
        .iter()
        .map(|p| (p.path_full.as_str(), p.kind))
        .collect()
}

/// A well-formed book, flows and all, reports nothing.
#[test]
fn a_valid_tree_has_no_problems() {
    let tree = db(vec![with_flows(
        sec("ch4", SectionKind::Chapter, Some("IV")),
        "main",
        vec![
            with_sections(
                sec("main", SectionKind::Section, None),
                vec![
                    sec("sec1", SectionKind::Section, Some("1")),
                    sec("sec2", SectionKind::Section, Some("2")),
                ],
            ),
            sec("infoboxes", SectionKind::Section, Some("ib")),
        ],
    )]);

    assert_eq!(validate(&tree, &project()), vec![]);
}

#[test]
fn a_section_without_a_code_is_reported() {
    let tree = db(vec![with_sections(
        sec("ch4", SectionKind::Chapter, Some("4")),
        vec![sec("sec1", SectionKind::Section, None)],
    )]);

    assert_eq!(
        kinds(&validate(&tree, &project())),
        vec![("ch4.sec1", ProblemKind::MissingCode)]
    );
}

#[test]
fn siblings_may_not_share_a_code() {
    let tree = db(vec![with_sections(
        sec("ch4", SectionKind::Chapter, Some("4")),
        vec![
            sec("sec1", SectionKind::Section, Some("1")),
            sec("sec1b", SectionKind::Section, Some("1")),
        ],
    )]);

    assert_eq!(
        kinds(&validate(&tree, &project())),
        vec![("ch4.sec1b", ProblemKind::DuplicateSiblingCode)]
    );
}

#[test]
fn siblings_may_not_share_a_path_id() {
    let tree = db(vec![with_sections(
        sec("ch4", SectionKind::Chapter, Some("4")),
        vec![
            sec("sec1", SectionKind::Section, Some("1")),
            sec("sec1", SectionKind::Section, Some("2")),
        ],
    )]);

    assert!(validate(&tree, &project())
        .iter()
        .any(|p| p.kind == ProblemKind::DuplicateSiblingPathId));
}

#[test]
fn a_parent_organised_into_flows_must_name_a_default() {
    let mut parent = with_flows(
        sec("ch4", SectionKind::Chapter, Some("4")),
        "main",
        vec![sec("main", SectionKind::Section, None)],
    );
    parent.subsection_default_flow = None;

    assert_eq!(
        kinds(&validate(&db(vec![parent]), &project())),
        vec![
            ("ch4", ProblemKind::NoDefaultFlow),
            // With no default named, the flow that would have been transparent
            // is now an ordinary track with no code of its own.
            ("ch4.main", ProblemKind::MissingCode),
        ]
    );
}

#[test]
fn a_named_default_flow_must_exist() {
    let tree = db(vec![with_flows(
        sec("ch4", SectionKind::Chapter, Some("4")),
        "body",
        vec![sec("main", SectionKind::Section, Some("1"))],
    )]);

    assert!(validate(&tree, &project())
        .iter()
        .any(|p| p.kind == ProblemKind::UnknownDefaultFlow));
}

#[test]
fn the_default_flow_may_not_carry_a_code() {
    let tree = db(vec![with_flows(
        sec("ch4", SectionKind::Chapter, Some("4")),
        "main",
        vec![sec("main", SectionKind::Section, Some("1"))],
    )]);

    assert_eq!(
        kinds(&validate(&tree, &project())),
        vec![("ch4.main", ProblemKind::DefaultFlowHasCode)]
    );
}

#[test]
fn every_flow_but_the_default_carries_a_code() {
    let tree = db(vec![with_flows(
        sec("ch4", SectionKind::Chapter, Some("4")),
        "main",
        vec![
            sec("main", SectionKind::Section, None),
            sec("infoboxes", SectionKind::Section, None),
        ],
    )]);

    assert_eq!(
        kinds(&validate(&tree, &project())),
        vec![("ch4.infoboxes", ProblemKind::MissingCode)]
    );
}

#[test]
fn a_default_flow_left_behind_on_a_sectioned_parent_is_reported() {
    let mut parent = with_sections(
        sec("ch4", SectionKind::Chapter, Some("4")),
        vec![sec("main", SectionKind::Section, Some("1"))],
    );
    parent.subsection_default_flow = Some("main".to_string());

    assert_eq!(
        kinds(&validate(&db(vec![parent]), &project())),
        vec![("ch4", ProblemKind::StaleDefaultFlow)]
    );
}

/// The fifth invariant, and the reason it is checked on the composed path: a
/// book that restarts its chapter numbering inside each part has unique codes
/// at every tier, and dropping the part tier still maps two chapters onto `1`.
#[test]
fn omitting_a_tier_that_restarts_numbering_collides_on_the_coded_path() {
    let tree = db(vec![
        with_sections(
            sec("part1", SectionKind::Part, Some("1")),
            vec![sec("p1ch1", SectionKind::Chapter, Some("1"))],
        ),
        with_sections(
            sec("part2", SectionKind::Part, Some("2")),
            vec![sec("p2ch1", SectionKind::Chapter, Some("1"))],
        ),
    ]);

    // With the part tier in the coded path, the two chapters are `1.1` and
    // `2.1`, and nothing is wrong.
    assert_eq!(validate(&tree, &project()), vec![]);

    // Dropped, they both become `1`.
    let problems = validate(&tree, &project_omitting(SectionKind::Part));
    assert_eq!(
        kinds(&problems),
        vec![
            ("part1.p1ch1", ProblemKind::DuplicateCodedPath),
            ("part2.p2ch1", ProblemKind::DuplicateCodedPath),
        ]
    );
    assert!(
        problems[0].message.contains("part2.p2ch1"),
        "a collision has to name the section it collides with: {}",
        problems[0].message
    );
}

/// Chapters numbered straight through the parts are what `in_path_coded` is
/// for, and they must stay valid with the tier dropped.
#[test]
fn omitting_a_tier_numbered_straight_through_is_fine() {
    let tree = db(vec![
        with_sections(
            sec("part1", SectionKind::Part, Some("1")),
            vec![sec("ch1", SectionKind::Chapter, Some("1"))],
        ),
        with_sections(
            sec("part2", SectionKind::Part, Some("2")),
            vec![sec("ch4", SectionKind::Chapter, Some("4"))],
        ),
    ]);

    assert_eq!(validate(&tree, &project_omitting(SectionKind::Part)), vec![]);
}

/// A default flow shares its parent's coded path by design. Counting that as a
/// collision would make every book with a default flow unsaveable.
#[test]
fn a_default_flow_sharing_its_parents_coded_path_is_not_a_collision() {
    let tree = db(vec![with_flows(
        sec("ch4", SectionKind::Chapter, Some("4")),
        "main",
        vec![sec("main", SectionKind::Section, None)],
    )]);

    assert_eq!(validate(&tree, &project()), vec![]);
}

/// A missing code empties the coded path of the section and of everything under
/// it. Reporting those as collisions too would send the operator looking for a
/// second fault that is not there.
#[test]
fn an_empty_coded_path_is_reported_once_as_a_missing_code() {
    let tree = db(vec![
        sec("ch1", SectionKind::Chapter, None),
        sec("ch2", SectionKind::Chapter, None),
    ]);

    assert_eq!(
        kinds(&validate(&tree, &project())),
        vec![
            ("ch1", ProblemKind::MissingCode),
            ("ch2", ProblemKind::MissingCode),
        ]
    );
}
