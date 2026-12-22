//! Builders shared by the structure tests.
//!
//! `Section` and `Project` are both wide enough that spelling either out at
//! every call would bury the one field a test is actually about. These keep the
//! noise in one place, so a test reads as the tree it is describing.

#![cfg(test)]

use crate::routes::projects::models::{
    CodeStyle, EditorPalette, LevelScheme, Project, Section, SectionKind, StructureDb,
    SubsectionType,
};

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
