use super::*;
use crate::routes::projects::models::{Section, SectionHeadline, SectionKind, SubsectionType};
use crate::routes::projects::section_map::{self, SectionMapping};
use crate::routes::projects::structure_fixtures::{book_on_disk, project, Scratch};

fn chapter(path_id: &str) -> Section {
    Section {
        path_id: path_id.to_string(),
        kind: SectionKind::Chapter,
        title: String::new(),
        number_code: Some("1".to_string()),
        pure_title: None,
        title_prefix: None,
        subsection_default_flow: None,
        is_linked: true,
        is_orphaned: false,
        is_suggested: false,
        headline: Some(SectionHeadline {
            page: "10".to_string(),
            block_id: "par1".to_string(),
        }),
        subsection_type: SubsectionType::Sections,
        subsections: vec![],
    }
}

/// A section nobody has linked to a headline: a tree holding only these is a
/// book nobody has structured yet.
fn unlinked(path_id: &str) -> Section {
    Section {
        is_linked: false,
        headline: None,
        ..chapter(path_id)
    }
}

fn tree(sections: Vec<Section>) -> StructureDb {
    StructureDb {
        sections,
        headlines: vec![],
    }
}

fn mapping_names(projects_dir: &PathBuf) -> Vec<String> {
    let dir = storage::mappings_dir(projects_dir, "book");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            entry
                .path()
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_string)
        })
        .collect();
    names.sort();
    names
}

#[test]
fn renaming_a_section_renames_its_mapping_and_rewrites_the_pages() {
    // The whole reason the mapping pass belongs inside the commit. path_full
    // is written down in two places -- the mapping's filename and the
    // back-reference on every block beneath the node -- and a rename that left
    // either behind would leave a book citing a section that is not there.
    let scratch = Scratch::new("commit-rename");
    let projects_dir = scratch.0.clone();
    let project = project();
    book_on_disk(&projects_dir, &tree(vec![chapter("ch1")]));
    section_map::rebuild(&projects_dir, "book").unwrap();
    assert_eq!(mapping_names(&projects_dir), vec!["ch1.json"]);

    let committed = commit(
        &projects_dir,
        "book",
        &project,
        &tree(vec![chapter("ch7")]),
        true,
        true,
    );

    let Commit::Saved { saved, map, .. } = committed else {
        panic!("the tree breaks no invariant and had to be saved");
    };
    assert!(saved);
    let map = map.expect("a book with mappings gets a rebuild");
    assert_eq!(map.mappings_written, 1);
    assert_eq!(map.mappings_removed, 1);
    assert_eq!(
        mapping_names(&projects_dir),
        vec!["ch7.json"],
        "the old name must not be left behind beside the new one"
    );

    let mapping: SectionMapping = serde_json::from_str(
        &std::fs::read_to_string(
            storage::mappings_dir(&projects_dir, "book").join("ch7.json"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(mapping.path_full, "ch7");

    for stem in ["scan-a", "scan-b"] {
        let html =
            std::fs::read_to_string(storage::hocr_edited_path(&projects_dir, "book", stem)).unwrap();
        assert!(
            html.contains("in_section_pf ch7"),
            "{stem} still cites the old path"
        );
        assert!(!html.contains("in_section_pf ch1"));
    }
}

#[test]
fn deleting_a_section_clears_what_pointed_at_it() {
    let scratch = Scratch::new("commit-delete");
    let projects_dir = scratch.0.clone();
    let project = project();
    book_on_disk(&projects_dir, &tree(vec![chapter("ch1")]));
    section_map::rebuild(&projects_dir, "book").unwrap();

    commit(&projects_dir, "book", &project, &tree(vec![]), true, true);

    assert!(mapping_names(&projects_dir).is_empty());
    let html =
        std::fs::read_to_string(storage::hocr_edited_path(&projects_dir, "book", "scan-a")).unwrap();
    assert!(
        !html.contains("in_section_pf"),
        "a block pointing at a section that has gone is cleared, not left dangling"
    );
}

#[test]
fn a_preview_writes_nothing_and_derives_nothing() {
    let scratch = Scratch::new("commit-preview");
    let projects_dir = scratch.0.clone();
    let project = project();
    book_on_disk(&projects_dir, &tree(vec![chapter("ch1")]));
    section_map::rebuild(&projects_dir, "book").unwrap();

    let committed = commit(
        &projects_dir,
        "book",
        &project,
        &tree(vec![chapter("ch7")]),
        false,
        true,
    );

    let Commit::Saved { saved, map, .. } = committed else {
        panic!("a preview of a legal tree is not a refusal");
    };
    assert!(!saved);
    assert!(map.is_none());
    assert_eq!(mapping_names(&projects_dir), vec!["ch1.json"]);
}

#[test]
fn an_operation_that_changed_nothing_writes_nothing() {
    let scratch = Scratch::new("commit-nochange");
    let projects_dir = scratch.0.clone();
    let project = project();
    book_on_disk(&projects_dir, &tree(vec![chapter("ch1")]));
    let path = storage::structuredb_path(&projects_dir, "book");
    let before = std::fs::metadata(&path).unwrap().modified().unwrap();

    let committed = commit(
        &projects_dir,
        "book",
        &project,
        &tree(vec![chapter("ch1")]),
        true,
        false,
    );

    assert!(matches!(committed, Commit::Saved { saved: false, .. }));
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        before,
        "rewriting the file to the bytes it already holds would lie in its mtime"
    );
}

#[test]
fn a_tree_that_breaks_an_invariant_is_refused_before_anything_is_written() {
    let scratch = Scratch::new("commit-refused");
    let projects_dir = scratch.0.clone();
    let project = project();
    book_on_disk(&projects_dir, &tree(vec![chapter("ch1")]));
    section_map::rebuild(&projects_dir, "book").unwrap();

    // Two siblings sharing a path_id makes every lookup by path_full a coin
    // toss, which is one of the seven faults that block a save.
    let committed = commit(
        &projects_dir,
        "book",
        &project,
        &tree(vec![chapter("ch1"), chapter("ch1")]),
        true,
        true,
    );

    let Commit::Refused { problems } = committed else {
        panic!("a duplicate path_id has to be refused");
    };
    assert!(!Commit::blocking(&problems).is_empty());
    assert_eq!(
        mapping_names(&projects_dir),
        vec!["ch1.json"],
        "a refused edit leaves the derived side exactly as it was"
    );
}

#[test]
fn an_unstructured_book_is_not_swept() {
    let scratch = Scratch::new("commit-untouched");
    let projects_dir = scratch.0.clone();
    let project = project();
    book_on_disk(&projects_dir, &tree(vec![]));

    let committed = commit(
        &projects_dir,
        "book",
        &project,
        &tree(vec![unlinked("ch7")]),
        true,
        true,
    );

    assert!(matches!(
        committed,
        Commit::Saved {
            saved: true,
            map: None,
            ..
        }
    ));
    assert!(
        mapping_names(&projects_dir).is_empty(),
        "no section is linked to a headline, so there is nothing to map and \
         no reason to walk the book"
    );
}

#[test]
fn promoting_the_first_headline_creates_the_first_mapping() {
    // The bootstrap. The guard used to ask whether mappings existed, and the
    // first save is precisely the one that cannot answer yes: no structure edit
    // would ever produce the mapping that lets the next one be derived.
    let scratch = Scratch::new("commit-bootstrap");
    let projects_dir = scratch.0.clone();
    let project = project();
    book_on_disk(&projects_dir, &tree(vec![]));
    assert!(mapping_names(&projects_dir).is_empty());

    let committed = commit(
        &projects_dir,
        "book",
        &project,
        &tree(vec![chapter("ch1")]),
        true,
        true,
    );

    let Commit::Saved { map: Some(map), .. } = committed else {
        panic!("a tree with a linked section has to be derived");
    };
    assert_eq!(map.mappings_written, 1);
    assert_eq!(mapping_names(&projects_dir), vec!["ch1.json"]);
    let html = std::fs::read_to_string(storage::hocr_edited_path(&projects_dir, "book", "scan-a"))
        .unwrap();
    assert!(
        html.contains("in_section_pf ch1"),
        "the page learns which section it carries on the same save"
    );
}

#[test]
fn a_moved_section_keeps_its_compiled_output() {
    // "A move renames": nothing about a section's content depends on where it
    // sits, so the operator should not have to recompile a chapter to get back
    // what moving it never changed.
    let scratch = Scratch::new("commit-moved");
    let projects_dir = scratch.0.clone();
    let project = project();
    book_on_disk(&projects_dir, &tree(vec![chapter("ch1")]));
    section_map::rebuild(&projects_dir, "book").unwrap();

    // Stand in for Compile, which does not exist yet.
    let compiled = storage::compilations_dir(&projects_dir, "book").join("ch1");
    std::fs::create_dir_all(&compiled).unwrap();
    std::fs::write(compiled.join("section.md"), "# Chapter").unwrap();

    let committed = commit(
        &projects_dir,
        "book",
        &project,
        &tree(vec![chapter("ch7")]),
        true,
        true,
    );

    let Commit::Saved { map: Some(map), .. } = committed else {
        panic!("the move had to be saved and derived");
    };
    assert_eq!(map.compilations_renamed, 1);
    assert_eq!(map.compilations_removed, 0);
    assert!(!compiled.exists());
    assert_eq!(
        std::fs::read_to_string(
            storage::compilations_dir(&projects_dir, "book")
                .join("ch7")
                .join("section.md")
        )
        .unwrap(),
        "# Chapter",
        "the compiled text moved with the section rather than being thrown away"
    );
}

#[test]
fn retitling_and_renumbering_the_whole_book_costs_no_sweep() {
    // A mapping is named and keyed by path_full, which is built from path_id.
    // Titles, designations and codes are what the operator spends most of their
    // editing on, and none of them can move a block from one section to
    // another.
    let scratch = Scratch::new("commit-signature");
    let projects_dir = scratch.0.clone();
    let project = project();
    book_on_disk(&projects_dir, &tree(vec![chapter("ch1")]));
    section_map::rebuild(&projects_dir, "book").unwrap();
    let mapping = storage::mappings_dir(&projects_dir, "book").join("ch1.json");
    let before = std::fs::metadata(&mapping).unwrap().modified().unwrap();

    let renamed = Section {
        title: "Chapter IV: The Mongol Invasion".to_string(),
        pure_title: Some("The Mongol Invasion".to_string()),
        title_prefix: Some("Chapter IV".to_string()),
        number_code: Some("IV".to_string()),
        ..chapter("ch1")
    };
    let committed = commit(
        &projects_dir,
        "book",
        &project,
        &tree(vec![renamed]),
        true,
        true,
    );

    let Commit::Saved { saved, map, .. } = committed else {
        panic!("a retitled chapter breaks no invariant");
    };
    assert!(saved, "the tree itself is still written");
    assert!(
        map.is_none(),
        "nothing a mapping is derived from moved, so the book is not swept"
    );
    assert_eq!(
        std::fs::metadata(&mapping).unwrap().modified().unwrap(),
        before,
        "and the mapping is not rewritten to the bytes it already holds"
    );
    assert!(
        std::fs::read_to_string(storage::structuredb_path(&projects_dir, "book"))
            .unwrap()
            .contains("The Mongol Invasion"),
        "the save itself happened"
    );
}

#[test]
fn moving_a_headline_does_cost_a_sweep() {
    let scratch = Scratch::new("commit-headline-moved");
    let projects_dir = scratch.0.clone();
    let project = project();
    book_on_disk(&projects_dir, &tree(vec![chapter("ch1")]));
    section_map::rebuild(&projects_dir, "book").unwrap();

    // The same chapter, cut at the next block instead.
    let moved = Section {
        headline: Some(SectionHeadline {
            page: "10".to_string(),
            block_id: "par2".to_string(),
        }),
        ..chapter("ch1")
    };
    let committed = commit(
        &projects_dir,
        "book",
        &project,
        &tree(vec![moved]),
        true,
        true,
    );

    let Commit::Saved { map: Some(map), .. } = committed else {
        panic!("the headline moved, so the mapping had to be re-derived");
    };
    assert_eq!(map.mappings_written, 1);
}
