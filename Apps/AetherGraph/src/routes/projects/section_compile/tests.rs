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

// ── THE COMPILER ─────────────────────────────────────────────────────

/// The same book, with a third page carrying a picture and a sub-heading, and
/// a real JPEG on disk for the crop to come out of.
///
/// Kept apart from [`book_with_text`] so the reading tests keep the small book
/// they were written against.
fn book_with_a_picture(projects_dir: &PathBuf) {
    book_with_text(projects_dir);

    let path = storage::pagedb_path(projects_dir, "book");
    let mut page_db = storage::load_page_db(&path);
    page_db.pages.push(Page {
        index: 2,
        name: "12".to_string(),
        scan: "scan-c.jpg".to_string(),
        ..Default::default()
    });
    storage::save_page_db(&path, &page_db).unwrap();

    storage::save_hocr_original(
        projects_dir,
        "book",
        "scan-c",
        r#"<div class="ocr_page" id="scan-c" title="bbox 0 0 200 200">
        <div class="ocr_carea" id="c1" title="bbox 0 0 200 200">
        <h2 class="ocr_section" id="par1" title="bbox 10 10 90 20">
          <span class="ocr_line" id="l1" title="bbox 10 10 90 20">
            <span class="ocrx_word" id="w1" title="bbox 10 10 90 20">Maps</span>
          </span>
        </h2>
        <img class="ocr_photo" id="par2" title="bbox 20 40 120 140"/>
        <p class="ocr_par" id="par3" title="bbox 10 150 190 190">
          <span class="ocr_line" id="l2" title="bbox 10 150 190 170">
            <span class="ocrx_word" id="w2" title="bbox 10 150 90 170">The</span>
            <span class="ocrx_word" id="w3" title="bbox 95 150 190 170">terri-</span>
          </span>
          <span class="ocr_line" id="l3" title="bbox 10 172 190 190">
            <span class="ocrx_word" id="w4" title="bbox 10 172 90 190">tory</span>
            <span class="ocrx_word" id="w5" title="bbox 95 172 190 190">itself.</span>
          </span>
        </p>
        </div></div>"#,
    )
    .unwrap();

    // A scan for the crop to come out of: 200x200, the size the hOCR says.
    let scans = storage::scans_dir(projects_dir, "book");
    std::fs::create_dir_all(&scans).unwrap();
    image::RgbImage::from_fn(200, 200, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
    })
    .save(scans.join("scan-c.jpg"))
    .unwrap();
}

#[test]
fn a_section_compiles_to_markdown_where_pruning_expects_it() {
    let scratch = Scratch::new("compile-markdown");
    let projects_dir = scratch.0.clone();
    book_with_a_picture(&projects_dir);
    section_map::rebuild(&projects_dir, "book").unwrap();

    let report = compile_markdown(&projects_dir, "book", "ch1")
        .unwrap()
        .expect("the chapter has a mapping");

    let file = storage::compilations_dir(&projects_dir, "book")
        .join("ch1")
        .join("section.md");
    assert!(file.exists(), "written into the folder the sweep prunes");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        report.markdown,
        "what it returned is what it wrote"
    );
    assert_eq!(report.written_to, "sections/compilations/ch1/section.md");
    assert!(report.image_problems.is_empty(), "{:?}", report.image_problems);
}

#[test]
fn the_markdown_hangs_the_headings_on_the_books_own_ladder() {
    let scratch = Scratch::new("compile-ladder");
    let projects_dir = scratch.0.clone();
    book_with_a_picture(&projects_dir);
    section_map::rebuild(&projects_dir, "book").unwrap();

    let report = compile_markdown(&projects_dir, "book", "ch1")
        .unwrap()
        .unwrap();

    // This book is chapters and sections with no parts, so the chapter is the
    // top rung and opens on a single hash.
    assert!(
        report.markdown.starts_with("# The Invasion\n"),
        "got:\n{}",
        report.markdown
    );
    assert!(
        report.markdown.contains("\n## Maps\n"),
        "the section below it is one rung down; got:\n{}",
        report.markdown
    );
}

#[test]
fn the_line_join_holds_inside_the_markdown_too() {
    let scratch = Scratch::new("compile-join");
    let projects_dir = scratch.0.clone();
    book_with_a_picture(&projects_dir);
    section_map::rebuild(&projects_dir, "book").unwrap();

    let report = compile_markdown(&projects_dir, "book", "ch1")
        .unwrap()
        .unwrap();

    assert!(
        report.markdown.contains("Winter came early that year."),
        "joined across the page turn; got:\n{}",
        report.markdown
    );
    assert!(
        report.markdown.contains("The territory itself."),
        "and joined across the line end, hyphen dropped; got:\n{}",
        report.markdown
    );
}

#[test]
fn an_image_block_is_cut_out_of_the_scan() {
    let scratch = Scratch::new("compile-image");
    let projects_dir = scratch.0.clone();
    book_with_a_picture(&projects_dir);
    section_map::rebuild(&projects_dir, "book").unwrap();

    let report = compile_markdown(&projects_dir, "book", "ch1")
        .unwrap()
        .unwrap();

    assert_eq!(report.images_written, 1);
    assert!(report.markdown.contains("![par2](images/12-par2.jpg)"));

    let picture = storage::compilations_dir(&projects_dir, "book")
        .join("ch1")
        .join("images")
        .join("12-par2.jpg");
    let cut = image::open(&picture).expect("a readable JPEG");

    // bbox 20 40 120 140 is 100x100, plus two percent of air on every side.
    assert_eq!((cut.width(), cut.height()), (104, 104));
}

#[test]
fn a_recompile_rebuilds_the_folder_rather_than_adding_to_it() {
    // Everything in there is derived, so a picture that is no longer part of
    // the section must not survive in it.
    let scratch = Scratch::new("compile-again");
    let projects_dir = scratch.0.clone();
    book_with_a_picture(&projects_dir);
    section_map::rebuild(&projects_dir, "book").unwrap();
    compile_markdown(&projects_dir, "book", "ch1").unwrap().unwrap();

    let images = storage::compilations_dir(&projects_dir, "book").join("ch1").join("images");
    let stale = images.join("99-par9.jpg");
    std::fs::create_dir_all(&images).unwrap();
    std::fs::write(&stale, b"not a picture any more").unwrap();

    compile_markdown(&projects_dir, "book", "ch1").unwrap().unwrap();

    assert!(!stale.exists(), "the stale crop is gone");
    assert!(
        storage::compilations_dir(&projects_dir, "book")
            .join("ch1")
            .join("images")
            .join("12-par2.jpg")
            .exists(),
        "and the real one is back"
    );
}

#[test]
fn a_section_with_no_mapping_compiles_to_nothing_and_says_so() {
    let scratch = Scratch::new("compile-nothing");
    let projects_dir = scratch.0.clone();
    book_with_text(&projects_dir);
    section_map::rebuild(&projects_dir, "book").unwrap();

    assert!(compile_markdown(&projects_dir, "book", "ch9").unwrap().is_none());
    assert!(
        !storage::compilations_dir(&projects_dir, "book").join("ch9").exists(),
        "and it wrote no folder for a section that is not there"
    );
}

