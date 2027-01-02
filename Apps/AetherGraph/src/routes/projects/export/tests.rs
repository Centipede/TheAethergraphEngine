//! The Bindery, tested against files rather than against pages.
//!
//! No hOCR here and no page database: this module reads compilations, so a test
//! of it writes compilations. What a `section.md` says is
//! [`section_compile`](super::super::section_compile)'s business and is tested
//! there; what is at stake here is the order they come out in, which links to
//! which, and what happens to a section nobody has compiled.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use super::*;
use crate::routes::projects::models::{
    Author, EditorPalette, Project, Section, SectionKind, StructureDb, SubsectionType,
};
use crate::routes::projects::structure_fixtures::Scratch;

/// A titled section. The fixtures' own `sec` leaves the title empty, and a
/// title is the one thing every test here reads back.
fn titled(path_id: &str, kind: SectionKind, title: &str, children: Vec<Section>) -> Section {
    Section {
        path_id: path_id.to_string(),
        kind,
        title: title.to_string(),
        number_code: None,
        pure_title: None,
        title_prefix: None,
        subsection_default_flow: None,
        is_linked: true,
        is_orphaned: false,
        is_suggested: false,
        headline: None,
        subsection_type: SubsectionType::Sections,
        subsections: children,
    }
}

fn project(name: &str) -> Project {
    Project {
        name: name.to_string(),
        machine_name: "book".to_string(),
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

/// A part with one chapter and two sections under it, as `compile-demo` has.
fn tree() -> StructureDb {
    StructureDb {
        sections: vec![titled(
            "part1",
            SectionKind::Part,
            "Kiev-Rusland",
            vec![titled(
                "ch1",
                SectionKind::Chapter,
                "Scenen",
                vec![
                    titled("sec1", SectionKind::Section, "Geografi", vec![]),
                    titled("sec2", SectionKind::Section, "Nomader og grækere", vec![]),
                ],
            )],
        )],
        headlines: vec![],
    }
}

fn write_tree(projects_dir: &PathBuf, db: &StructureDb) {
    let path = storage::structuredb_path(projects_dir, "book");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    storage::save_structure_db_atomic(&path, db).unwrap();
}

/// A section that carries content: a mapping file, and a compilation of it.
fn compiled(projects_dir: &PathBuf, path_full: &str, markdown: &str) {
    mapped(projects_dir, path_full);
    let dir = storage::compilations_dir(projects_dir, "book").join(path_full);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("section.md"), markdown).unwrap();
}

/// A section that carries content but has not been compiled.
fn mapped(projects_dir: &PathBuf, path_full: &str) {
    let dir = storage::mappings_dir(projects_dir, "book");
    std::fs::create_dir_all(&dir).unwrap();
    // Never parsed by the exporter -- only its existence and its date are read.
    std::fs::write(dir.join(format!("{path_full}.json")), "{}").unwrap();
}

/// A picture beside a compilation, as a compile would have cut it.
fn picture(projects_dir: &PathBuf, path_full: &str, name: &str) {
    let dir = storage::compilations_dir(projects_dir, "book")
        .join(path_full)
        .join(IMAGES_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(name), b"not really a jpeg").unwrap();
}

/// The whole demo book, compiled.
fn book(projects_dir: &PathBuf) {
    write_tree(projects_dir, &tree());
    compiled(projects_dir, "part1", "# Kiev-Rusland\n");
    compiled(projects_dir, "part1.ch1", "## Scenen\n\nThe stage is set.\n");
    compiled(
        projects_dir,
        "part1.ch1.sec1",
        "### Geografi\n\nThe land is flat.\n",
    );
    compiled(
        projects_dir,
        "part1.ch1.sec2",
        "### Nomader og grækere\n\nThe riders came.\n",
    );
}

fn read(dir: &str, name: &str) -> String {
    std::fs::read_to_string(PathBuf::from(dir).join(name)).unwrap()
}

// ── ONE FILE ─────────────────────────────────────────────────────────

#[test]
fn one_file_is_the_sections_in_reading_order() {
    let scratch = Scratch::new("export-single");
    let projects_dir = scratch.0.join("projects");
    let exports_dir = scratch.0.join("exports");
    book(&projects_dir);

    let report = export(
        &projects_dir,
        &exports_dir,
        &project("Compile Demo"),
        ExportMode::MarkdownSingle,
    )
    .unwrap();

    assert_eq!(report.files, 1);
    assert_eq!(report.sections, 4);
    assert!(report.missing.is_empty());
    assert!(report.empty.is_empty());

    let text = read(&report.written_to, "book.md");
    assert!(
        text.starts_with("---\ntitle: \"Compile Demo\"\n---\n"),
        "front matter first, and nothing in it the book did not supply: {text}"
    );

    let headings: Vec<&str> = text.lines().filter(|line| line.starts_with('#')).collect();
    assert_eq!(
        headings,
        vec![
            "# Kiev-Rusland",
            "## Scenen",
            "### Geografi",
            "### Nomader og grækere",
        ],
        "document order, with every compilation's own heading level kept"
    );
    assert!(text.contains("The land is flat.\n\n### Nomader"), "a blank line between sections, and nothing else");
}

#[test]
fn a_section_nobody_compiled_keeps_its_place() {
    // Left out entirely, its subsections would move up under the heading
    // before it and the book would read as saying something it does not.
    let scratch = Scratch::new("export-missing");
    let projects_dir = scratch.0.join("projects");
    let exports_dir = scratch.0.join("exports");
    book(&projects_dir);
    std::fs::remove_file(
        storage::compilations_dir(&projects_dir, "book")
            .join("part1.ch1")
            .join("section.md"),
    )
    .unwrap();

    let report = export(
        &projects_dir,
        &exports_dir,
        &project("Compile Demo"),
        ExportMode::MarkdownSingle,
    )
    .unwrap();

    assert_eq!(report.missing, vec!["part1.ch1"]);
    let text = read(&report.written_to, "book.md");
    let headings: Vec<&str> = text.lines().filter(|line| line.starts_with('#')).collect();
    assert_eq!(
        headings,
        vec![
            "# Kiev-Rusland",
            "## Scenen",
            "### Geografi",
            "### Nomader og grækere",
        ],
        "the chapter's heading stands in, at the depth the tree puts it"
    );
    assert!(!text.contains("The stage is set."), "but not its text");
}

#[test]
fn a_section_that_holds_no_content_is_reported_apart() {
    // An empty parent cannot be compiled, so it is nothing for the operator to
    // act on -- which is why it is not in `missing`.
    let scratch = Scratch::new("export-empty");
    let projects_dir = scratch.0.join("projects");
    let exports_dir = scratch.0.join("exports");
    write_tree(&projects_dir, &tree());
    compiled(&projects_dir, "part1.ch1.sec1", "### Geografi\n\nFlat.\n");

    let report = export(
        &projects_dir,
        &exports_dir,
        &project("Compile Demo"),
        ExportMode::MarkdownSingle,
    )
    .unwrap();

    assert!(report.missing.is_empty());
    assert_eq!(report.empty, vec!["part1", "part1.ch1", "part1.ch1.sec2"]);

    let text = read(&report.written_to, "book.md");
    assert!(text.contains("# Kiev-Rusland"), "its heading survives");
    assert!(text.contains("### Geografi"));
}

#[test]
fn a_compilation_older_than_its_mapping_is_called_stale() {
    let scratch = Scratch::new("export-stale");
    let projects_dir = scratch.0.join("projects");
    let exports_dir = scratch.0.join("exports");
    book(&projects_dir);

    // The page or the tree moved after the compile: the mapping was rewritten,
    // the compilation was not.
    let compiled_file = storage::compilations_dir(&projects_dir, "book")
        .join("part1.ch1.sec1")
        .join("section.md");
    let file = std::fs::File::options()
        .write(true)
        .open(&compiled_file)
        .unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(600))
        .unwrap();

    let report = export(
        &projects_dir,
        &exports_dir,
        &project("Compile Demo"),
        ExportMode::MarkdownSingle,
    )
    .unwrap();

    assert_eq!(report.stale, vec!["part1.ch1.sec1"]);
    assert!(
        report.missing.is_empty(),
        "stale is not missing: the text is in the export, it is just behind"
    );
    assert!(read(&report.written_to, "book.md").contains("The land is flat."));
}

// ── SECTIONED ────────────────────────────────────────────────────────

#[test]
fn a_sectioned_export_is_one_file_per_section_linked_down_the_tree() {
    let scratch = Scratch::new("export-sectioned");
    let projects_dir = scratch.0.join("projects");
    let exports_dir = scratch.0.join("exports");
    book(&projects_dir);

    let report = export(
        &projects_dir,
        &exports_dir,
        &project("Compile Demo"),
        ExportMode::MarkdownSections,
    )
    .unwrap();

    assert_eq!(report.files, 5, "four sections and an index");

    let index = read(&report.written_to, "index.md");
    assert!(index.contains("# Compile Demo"));
    assert!(index.contains("- [Kiev-Rusland](part1.md)"));
    assert!(
        !index.contains("part1.ch1.md"),
        "the index lists the top level, not the whole book"
    );

    let part = read(&report.written_to, "part1.md");
    assert!(part.starts_with("# Kiev-Rusland"));
    assert!(part.contains("## Contents\n\n- [Scenen](part1.ch1.md)\n"));

    let chapter = read(&report.written_to, "part1.ch1.md");
    assert!(chapter.contains("The stage is set."));
    assert!(
        chapter.contains("- [Geografi](part1.ch1.sec1.md)\n- [Nomader og grækere](part1.ch1.sec2.md)\n"),
        "both subsections, in reading order: {chapter}"
    );
    assert!(
        !chapter.contains("The land is flat."),
        "a subsection's text stays in the subsection's own file"
    );

    let section = read(&report.written_to, "part1.ch1.sec1.md");
    assert!(section.contains("The land is flat."));
    assert!(
        !section.contains("## Contents"),
        "a leaf has nothing to link to"
    );
}

#[test]
fn a_book_with_no_sections_says_so_on_its_index() {
    let scratch = Scratch::new("export-bare");
    let projects_dir = scratch.0.join("projects");
    let exports_dir = scratch.0.join("exports");
    write_tree(&projects_dir, &StructureDb::default());

    let report = export(
        &projects_dir,
        &exports_dir,
        &project("Bare Book"),
        ExportMode::MarkdownSections,
    )
    .unwrap();

    assert_eq!(report.sections, 0);
    assert_eq!(report.files, 1, "the index alone");
    assert!(read(&report.written_to, "index.md").contains("no sections to export"));
}

// ── BOTH ─────────────────────────────────────────────────────────────

#[test]
fn an_orphaned_section_takes_its_children_with_it() {
    // An orphan has lost the headline that anchored it, so it names no blocks
    // and whatever sits under it hangs off a section the book no longer has.
    let scratch = Scratch::new("export-orphan");
    let projects_dir = scratch.0.join("projects");
    let exports_dir = scratch.0.join("exports");
    let mut db = tree();
    db.sections[0].subsections[0].is_orphaned = true;
    write_tree(&projects_dir, &db);
    compiled(&projects_dir, "part1", "# Kiev-Rusland\n");
    compiled(&projects_dir, "part1.ch1", "## Scenen\n\nThe stage is set.\n");
    compiled(&projects_dir, "part1.ch1.sec1", "### Geografi\n\nFlat.\n");

    let report = export(
        &projects_dir,
        &exports_dir,
        &project("Compile Demo"),
        ExportMode::MarkdownSections,
    )
    .unwrap();

    assert_eq!(report.sections, 1, "the part alone");
    assert_eq!(report.files, 2);
    let part = read(&report.written_to, "part1.md");
    assert!(
        !part.contains("## Contents"),
        "its only child was dropped, so it has nothing to link to: {part}"
    );
    assert!(!PathBuf::from(&report.written_to).join("part1.ch1.md").exists());
}

#[test]
fn every_section_s_pictures_land_in_one_folder() {
    let scratch = Scratch::new("export-pictures");
    let projects_dir = scratch.0.join("projects");
    let exports_dir = scratch.0.join("exports");
    book(&projects_dir);
    picture(&projects_dir, "part1.ch1", "11-par_7.jpg");
    picture(&projects_dir, "part1.ch1.sec1", "13-par_11.jpg");
    picture(&projects_dir, "part1.ch1.sec2", "15-par_10.jpg");

    let report = export(
        &projects_dir,
        &exports_dir,
        &project("Compile Demo"),
        ExportMode::MarkdownSingle,
    )
    .unwrap();

    assert_eq!(report.images, 3);
    assert!(report.problems.is_empty());
    let images = PathBuf::from(&report.written_to).join("images");
    for name in ["11-par_7.jpg", "13-par_11.jpg", "15-par_10.jpg"] {
        assert!(
            images.join(name).exists(),
            "{name} should sit beside the Markdown that cites it"
        );
    }
}

#[test]
fn the_format_s_folder_is_rebuilt_and_the_other_left_alone() {
    let scratch = Scratch::new("export-rebuild");
    let projects_dir = scratch.0.join("projects");
    let exports_dir = scratch.0.join("exports");
    book(&projects_dir);
    let book_project = project("Compile Demo");

    let sections = export(
        &projects_dir,
        &exports_dir,
        &book_project,
        ExportMode::MarkdownSections,
    )
    .unwrap();
    let single = export(
        &projects_dir,
        &exports_dir,
        &book_project,
        ExportMode::MarkdownSingle,
    )
    .unwrap();
    assert_ne!(sections.written_to, single.written_to);
    assert!(PathBuf::from(&sections.written_to).join("index.md").exists());

    // A section leaves the tree, and the export is run again.
    let mut db = tree();
    db.sections[0].subsections[0].subsections.pop();
    write_tree(&projects_dir, &db);
    let again = export(
        &projects_dir,
        &exports_dir,
        &book_project,
        ExportMode::MarkdownSections,
    )
    .unwrap();

    assert_eq!(again.files, 4);
    assert!(
        !PathBuf::from(&again.written_to)
            .join("part1.ch1.sec2.md")
            .exists(),
        "the dropped section's file does not survive the rebuild"
    );
    assert!(
        PathBuf::from(&single.written_to).join("book.md").exists(),
        "and the other format's export is untouched"
    );
}

// ── THE SMALL PARTS ──────────────────────────────────────────────────

#[test]
fn a_mode_is_its_url_segment_and_its_folder_both() {
    for mode in [ExportMode::MarkdownSingle, ExportMode::MarkdownSections] {
        assert_eq!(ExportMode::from_slug(mode.slug()), Some(mode));
    }
    assert_eq!(ExportMode::from_slug("epub"), None);
    assert_eq!(ExportMode::from_slug("../../etc"), None);
}

#[test]
fn front_matter_quotes_what_yaml_would_otherwise_read_as_syntax() {
    let mut project = project("\"Rus\": a history [annotated]");
    project.authors = vec![Author {
        full_name: "Jensen, R.".to_string(),
        abbrev: "RJ".to_string(),
    }];
    project.published = time::Date::from_calendar_date(1984, time::Month::March, 2).ok();

    assert_eq!(
        front_matter(&project),
        "---\ntitle: \"\\\"Rus\\\": a history [annotated]\"\nauthors:\n  - \"Jensen, R.\"\ndate: 1984-03-02\n---\n"
    );
}

#[test]
fn a_bracket_in_a_title_cannot_end_a_link() {
    assert_eq!(link_text("Chapter [IV]"), "Chapter \\[IV\\]");
}
