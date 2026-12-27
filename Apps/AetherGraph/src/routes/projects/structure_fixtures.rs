//! Builders shared by the structure tests.
//!
//! `Section` and `Project` are both wide enough that spelling either out at
//! every call would bury the one field a test is actually about. These keep the
//! noise in one place, so a test reads as the tree it is describing.

#![cfg(test)]

use std::path::PathBuf;

use crate::routes::projects::models::{
    CodeStyle, EditorPalette, LevelScheme, Page, PageDb, Project, Section, SectionKind,
    StructureDb, SubsectionType,
};
use crate::routes::projects::storage;

/// A section with a code, and nothing else set.
pub fn sec(path_id: &str, kind: SectionKind, number_code: Option<&str>) -> Section {
    Section {
        path_id: path_id.to_string(),
        kind,
        title: String::new(),
        number_code: number_code.map(str::to_string),
        pure_title: None,
        title_prefix: None,
        subsection_default_flow: None,
        is_linked: false,
        is_orphaned: false,
        is_suggested: false,
        headline: None,
        subsection_type: SubsectionType::Sections,
        subsections: vec![],
    }
}

/// `parent` with `children` under it, organised as sections.
pub fn with_sections(mut parent: Section, children: Vec<Section>) -> Section {
    parent.subsection_type = SubsectionType::Sections;
    parent.subsection_default_flow = None;
    parent.subsections = children;
    parent
}

/// `parent` with `children` under it as parallel flows, `default` of them being
/// the default flow.
pub fn with_flows(mut parent: Section, default: &str, children: Vec<Section>) -> Section {
    parent.subsection_type = SubsectionType::Flows;
    parent.subsection_default_flow = Some(default.to_string());
    parent.subsections = children;
    parent
}

pub fn db(sections: Vec<Section>) -> StructureDb {
    StructureDb {
        sections,
        headlines: vec![],
    }
}

/// A project that configures no level scheme, so every tier falls back on the
/// conventional one.
pub fn project() -> Project {
    Project {
        name: "Test".to_string(),
        machine_name: "test".to_string(),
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

/// The same, with one tier dropped from the coded path.
pub fn project_omitting(kind: SectionKind) -> Project {
    let mut project = project();
    project.levels = vec![LevelScheme {
        in_path_coded: false,
        code_style: CodeStyle::Arabic,
        ..LevelScheme::conventional(kind)
    }];
    project
}


// ── ON DISK ──────────────────────────────────────────────────────────

/// Minimal scratch directory, removed on drop. Avoids a dev-dependency.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(tag: &str) -> Self {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "aethergraph-{tag}-{}-{:?}",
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

/// A two-page book: page 10 opens a chapter and page 11 continues it.
pub fn book_on_disk(projects_dir: &PathBuf, tree: &StructureDb) {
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
        <h1 class="ocr_chapter" id="par1" title="bbox 1 1 9 9"></h1>
        <p class="ocr_par" id="par2" title="bbox 1 1 9 9"></p>
        </div></div>"#,
    )
    .unwrap();
    storage::save_hocr_original(
        projects_dir,
        "book",
        "scan-b",
        r#"<div class="ocr_page" id="scan-b" title="bbox 0 0 100 100">
        <div class="ocr_carea" id="c1" title="bbox 0 0 100 100">
        <p class="ocr_par" id="par1" title="bbox 1 1 9 9; break_from_preceding assigned_false"></p>
        </div></div>"#,
    )
    .unwrap();

    storage::save_structure_db_atomic(&storage::structuredb_path(projects_dir, "book"), tree)
        .unwrap();
}
