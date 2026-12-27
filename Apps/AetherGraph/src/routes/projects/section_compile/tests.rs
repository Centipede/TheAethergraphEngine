use super::*;
use crate::routes::projects::models::{Page, PageDb, Section, SectionHeadline, SectionKind, StructureDb, SubsectionType};
use crate::routes::projects::section_map;
use crate::routes::projects::structure_fixtures::Scratch;

/// A two-page book with words in it: page 10 opens a chapter whose first
/// paragraph runs over the page turn, which is the case the mapping exists for.
fn book_with_text(projects_dir: &PathBuf) {
    let page_db = PageDb {
        pages: vec![
            Page {
                index: 0,
                name: "10".to_string(),
                scan: "scan-a.jpg".to_string(),
                ..Default::default()
            },
            Page {
                index: 1,
                name: "11".to_string(),
                scan: "scan-b.jpg".to_string(),
                ..Default::default()
            },
        ],
        next_batch: 0,
    };
    let path = storage::pagedb_path(projects_dir, "book");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    storage::save_page_db(&path, &page_db).unwrap();

    storage::save_hocr_original(
        projects_dir,
        "book",
        "scan-a",
        r#"<div class="ocr_page" id="scan-a" title="bbox 0 0 100 100">
        <div class="ocr_carea" id="c1" title="bbox 0 0 100 100">
        <h1 class="ocr_chapter" id="par1" title="bbox 1 1 9 9">
          <span class="ocr_line" id="l1" title="bbox 1 1 9 2">
            <span class="ocrx_word" id="w1" title="bbox 1 1 4 2">The</span>
            <span class="ocrx_word" id="w2" title="bbox 5 1 9 2">Invasion</span>
          </span>
        </h1>
        <p class="ocr_par" id="par2" title="bbox 1 3 9 9">
          <span class="ocr_line" id="l2" title="bbox 1 3 9 4">
            <span class="ocrx_word" id="w3" title="bbox 1 3 4 4">Winter</span>
            <span class="ocrx_word" id="w4" title="bbox 5 3 9 4">came</span>
          </span>
        </p>
        </div></div>"#,
    )
    .unwrap();
    storage::save_hocr_original(
        projects_dir,
        "book",
        "scan-b",
        r#"<div class="ocr_page" id="scan-b" title="bbox 0 0 100 100">
        <div class="ocr_carea" id="c1" title="bbox 0 0 100 100">
        <p class="ocr_par" id="par1" title="bbox 1 1 9 9; break_from_preceding assigned_false">
          <span class="ocr_line" id="l3" title="bbox 1 1 9 2">
            <span class="ocrx_word" id="w5" title="bbox 1 1 4 2">early</span>
            <span class="ocrx_word" id="w6" title="bbox 5 1 9 2">that</span>
            <span class="ocrx_word" id="w7" title="bbox 5 1 9 2">year.</span>
          </span>
        </p>
        </div></div>"#,
    )
    .unwrap();

    let tree = StructureDb {
        sections: vec![Section {
            path_id: "ch1".to_string(),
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
        }],
        headlines: vec![],
    };
    storage::save_structure_db_atomic(&storage::structuredb_path(projects_dir, "book"), &tree)
        .unwrap();
}

#[test]
fn a_paragraph_that_runs_over_the_page_turn_reads_as_one() {
    // The whole reason any of this exists. In the pages it is two hOCR blocks
    // on two different files; in the section it is one sentence.
    let scratch = Scratch::new("compile-pageturn");
    let projects_dir = scratch.0.clone();
    book_with_text(&projects_dir);
    section_map::rebuild(&projects_dir, "book").unwrap();

    let section = compile(&projects_dir, "book", "ch1")
        .unwrap()
        .expect("the chapter has a mapping");

    assert_eq!(section.path_full, "ch1");
    assert_eq!(section.pages, vec!["10", "11"]);
    assert!(section.unreadable_pages.is_empty());
    assert_eq!(section.blocks.len(), 2, "a heading and a paragraph");

    assert_eq!(section.blocks[0].kind, ContentKind::Heading);
    assert_eq!(section.blocks[0].text, "The Invasion");

    assert_eq!(section.blocks[1].kind, ContentKind::Paragraph);
    assert_eq!(
        section.blocks[1].text, "Winter came early that year.",
        "joined across the page turn, in reading order"
    );
    assert_eq!(
        section.blocks[1]
            .runs
            .iter()
            .map(|run| (run.page.as_str(), run.textblocks.clone()))
            .collect::<Vec<_>>(),
        vec![
            ("10", vec!["par2".to_string()]),
            ("11", vec!["par1".to_string()]),
        ],
        "and it still says which blocks on which pages made it"
    );
}

#[test]
fn the_summary_lists_what_each_section_carries() {
    let scratch = Scratch::new("compile-summary");
    let projects_dir = scratch.0.clone();
    book_with_text(&projects_dir);

    assert!(
        summaries(&projects_dir, "book").is_empty(),
        "a book nothing has derived yet has nothing to list"
    );

    section_map::rebuild(&projects_dir, "book").unwrap();
    let listed = summaries(&projects_dir, "book");

    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].path_full, "ch1");
    assert_eq!(listed[0].content_blocks, 2);
    assert_eq!(listed[0].pages, vec!["10", "11"]);
}

#[test]
fn a_section_with_no_mapping_is_not_an_error() {
    let scratch = Scratch::new("compile-nomapping");
    let projects_dir = scratch.0.clone();
    book_with_text(&projects_dir);

    assert_eq!(compile(&projects_dir, "book", "ch9").unwrap(), None);
}

#[test]
fn a_path_full_that_could_name_another_folder_is_refused() {
    // It names a file, and it arrives from a request.
    let scratch = Scratch::new("compile-traversal");
    let projects_dir = scratch.0.clone();
    book_with_text(&projects_dir);

    assert!(compile(&projects_dir, "book", "../../etc/passwd").is_err());
    assert!(compile(&projects_dir, "book", "ch1/../../secret").is_err());
    assert!(compile(&projects_dir, "book", "").is_err());
}

#[test]
fn a_block_the_page_no_longer_holds_is_reported_rather_than_skipped() {
    // A mapping behind its pages. The text that is there still reads, and the
    // screen showing it is where that is worth finding out.
    let scratch = Scratch::new("compile-stale");
    let projects_dir = scratch.0.clone();
    book_with_text(&projects_dir);
    section_map::rebuild(&projects_dir, "book").unwrap();

    let path = storage::mappings_dir(&projects_dir, "book").join("ch1.json");
    let doctored = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\"par2\"", "\"par2\", \"par404\"");
    std::fs::write(&path, doctored).unwrap();

    let section = compile(&projects_dir, "book", "ch1").unwrap().unwrap();

    let reported: Vec<&str> = section.blocks[1]
        .runs
        .iter()
        .flat_map(|run| run.missing.iter().map(String::as_str))
        .collect();
    assert_eq!(reported, vec!["par404"]);
    assert_eq!(
        section.blocks[1].text, "Winter came early that year.",
        "and what is there still reads"
    );
}
