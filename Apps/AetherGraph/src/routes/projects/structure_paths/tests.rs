use super::*;
use crate::routes::projects::models::{CodeStyle, SectionKind};
use crate::routes::projects::structure_fixtures::*;

/// Every row's `path_full` → `path_coded`, in document order, which is what the
/// Codex's table shows and what these tests are nearly all about.
fn paths(db: &StructureDb, project: &Project) -> Vec<(String, String)> {
    walk(db, project)
        .into_iter()
        .map(|row| (row.path_full, row.path_coded))
        .collect()
}

#[test]
fn composes_both_addresses_from_the_tree() {
    let tree = db(vec![with_sections(
        sec("ch4", SectionKind::Chapter, Some("IV")),
        vec![
            sec("sec1", SectionKind::Section, Some("1")),
            with_sections(
                sec("sec2", SectionKind::Section, Some("2")),
                vec![sec("point5", SectionKind::Subsection, Some("5"))],
            ),
        ],
    )]);

    assert_eq!(
        paths(&tree, &project()),
        vec![
            ("ch4".to_string(), "IV".to_string()),
            ("ch4.sec1".to_string(), "IV.1".to_string()),
            ("ch4.sec2".to_string(), "IV.2".to_string()),
            ("ch4.sec2.point5".to_string(), "IV.2.5".to_string()),
        ]
    );
}

#[test]
fn the_default_flow_contributes_nothing_and_the_others_contribute_their_code() {
    let tree = db(vec![with_flows(
        sec("ch4", SectionKind::Chapter, Some("4")),
        "main",
        vec![
            with_sections(
                sec("main", SectionKind::Section, None),
                vec![with_sections(
                    sec("sec2", SectionKind::Section, Some("2")),
                    vec![sec("point5", SectionKind::Subsection, Some("5"))],
                )],
            ),
            with_sections(
                sec("infoboxes", SectionKind::Section, Some("ib")),
                vec![with_sections(
                    sec("sec2", SectionKind::Section, Some("2")),
                    vec![sec("point5", SectionKind::Subsection, Some("5"))],
                )],
            ),
        ],
    )]);

    let found = paths(&tree, &project());

    // The default flow is transparent; the parallel one is not.
    assert!(found.contains(&("ch4.main.sec2.point5".to_string(), "4.2.5".to_string())));
    assert!(found.contains(&(
        "ch4.infoboxes.sec2.point5".to_string(),
        "4.ib.2.5".to_string()
    )));
    // The flow node itself codes to its parent's path, having added nothing.
    assert!(found.contains(&("ch4.main".to_string(), "4".to_string())));
}

/// The property the whole design turns on: interposing a flow level rewrites
/// every `path_full` beneath it and changes no coded path. It is what lets the
/// Codex's *Add flows* tool reorganise a book that is already cited.
#[test]
fn interposing_a_default_flow_leaves_every_coded_path_untouched() {
    let flat = db(vec![with_sections(
        sec("ch4", SectionKind::Chapter, Some("4")),
        vec![sec("sec2", SectionKind::Section, Some("2"))],
    )]);
    let nested = db(vec![with_flows(
        sec("ch4", SectionKind::Chapter, Some("4")),
        "main",
        vec![with_sections(
            sec("main", SectionKind::Section, None),
            vec![sec("sec2", SectionKind::Section, Some("2"))],
        )],
    )]);

    let project = project();
    let coded = |db: &StructureDb| -> Vec<String> {
        walk(db, &project)
            .into_iter()
            // The flow node is new, and contributes nothing; what matters is
            // that no section's code moved.
            .filter(|row| !row.is_flow)
            .map(|row| row.path_coded)
            .collect()
    };

    assert_eq!(coded(&flat), coded(&nested));
    assert_eq!(coded(&flat), vec!["4".to_string(), "4.2".to_string()]);

    // While the machine paths did move, which is the half that has to be
    // rewritten.
    assert_eq!(
        paths(&nested, &project)
            .into_iter()
            .map(|(full, _)| full)
            .collect::<Vec<_>>(),
        vec!["ch4", "ch4.main", "ch4.main.sec2"]
    );
}

#[test]
fn a_tier_omitted_from_the_coded_path_drops_out_of_it() {
    let tree = db(vec![with_sections(
        sec("part2", SectionKind::Part, Some("2")),
        vec![with_sections(
            sec("ch4", SectionKind::Chapter, Some("4")),
            vec![sec("sec1", SectionKind::Section, Some("1"))],
        )],
    )]);

    assert_eq!(
        paths(&tree, &project_omitting(SectionKind::Part)),
        vec![
            ("part2".to_string(), String::new()),
            ("part2.ch4".to_string(), "4".to_string()),
            ("part2.ch4.sec1".to_string(), "4.1".to_string()),
        ]
    );
}

/// A missing code contributes nothing, rather than falling back on the
/// `path_id`. The fallback would compose a path that looks right and is not,
/// and the Codex would have nothing to report.
#[test]
fn a_missing_code_is_not_filled_in_from_the_path_id() {
    let tree = db(vec![with_sections(
        sec("ch4", SectionKind::Chapter, Some("4")),
        vec![sec("sec1", SectionKind::Section, None)],
    )]);

    assert_eq!(
        paths(&tree, &project()),
        vec![
            ("ch4".to_string(), "4".to_string()),
            ("ch4.sec1".to_string(), "4".to_string()),
        ]
    );
}

#[test]
fn a_nodes_kind_comes_from_its_parent_alone() {
    let tree = db(vec![with_flows(
        sec("ch4", SectionKind::Chapter, Some("4")),
        "main",
        vec![with_sections(
            sec("main", SectionKind::Section, None),
            vec![sec("sec2", SectionKind::Section, Some("2"))],
        )],
    )]);

    let rows = walk(&tree, &project());
    let flagged: Vec<(&str, bool, bool)> = rows
        .iter()
        .map(|row| (row.path_full.as_str(), row.is_flow, row.is_default_flow))
        .collect();

    assert_eq!(
        flagged,
        vec![
            // Top of the tree: a section, having no parent to make it a flow.
            ("ch4", false, false),
            ("ch4.main", true, true),
            // A section again, because `main` organises its children as
            // sections -- depth alternates nothing by itself.
            ("ch4.main.sec2", false, false),
        ]
    );
}

#[test]
fn a_default_flow_named_by_a_parent_organised_into_sections_is_not_transparent() {
    // The leftover an earlier reorganisation can strand. `subsection_type` is
    // the authority, so the name alone makes nothing transparent.
    let mut parent = with_sections(
        sec("ch4", SectionKind::Chapter, Some("4")),
        vec![sec("main", SectionKind::Section, Some("1"))],
    );
    parent.subsection_default_flow = Some("main".to_string());

    assert_eq!(
        paths(&db(vec![parent]), &project()),
        vec![
            ("ch4".to_string(), "4".to_string()),
            ("ch4.main".to_string(), "4.1".to_string()),
        ]
    );
}

#[test]
fn finds_a_section_by_its_full_path() {
    let mut tree = db(vec![with_flows(
        sec("ch4", SectionKind::Chapter, Some("4")),
        "main",
        vec![with_sections(
            sec("main", SectionKind::Section, None),
            vec![sec("sec2", SectionKind::Section, Some("2"))],
        )],
    )]);

    assert_eq!(find(&tree, "ch4.main.sec2").unwrap().path_id, "sec2");
    assert_eq!(find(&tree, "ch4").unwrap().path_id, "ch4");
    assert!(find(&tree, "ch4.sec2").is_none(), "must not search sideways");
    assert!(find(&tree, "ch5").is_none());

    find_mut(&mut tree, "ch4.main.sec2").unwrap().number_code = Some("9".to_string());
    assert_eq!(
        find(&tree, "ch4.main.sec2").unwrap().number_code.as_deref(),
        Some("9")
    );
}

#[test]
fn renders_a_code_in_its_levels_style() {
    assert_eq!(CodeStyle::Arabic.render(4).as_deref(), Some("4"));
    assert_eq!(CodeStyle::UpperRoman.render(4).as_deref(), Some("IV"));
    assert_eq!(CodeStyle::LowerRoman.render(14).as_deref(), Some("xiv"));
    assert_eq!(CodeStyle::UpperAlpha.render(1).as_deref(), Some("A"));
    assert_eq!(CodeStyle::LowerAlpha.render(26).as_deref(), Some("z"));

    // Positions with no rendering in the style come back empty-handed, so a
    // sweep reports them rather than inventing a convention.
    assert_eq!(CodeStyle::Arabic.render(0), None);
    assert_eq!(CodeStyle::LowerAlpha.render(27), None);
    assert_eq!(CodeStyle::UpperRoman.render(4_000), None);
}
