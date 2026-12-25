//! Composing a section's two derived addresses by walking the structure tree.
//!
//! Neither `path_full` nor `path_coded` is stored on a section. Both change
//! when a section is reparented or renumbered and never by being typed into, so
//! storing either would mean keeping a copy in step with the tree it is read
//! from. They are composed here instead, once, by the one function that every
//! reader shares: validation, the MCP tools and the read-only fields the Codex
//! shows.
//!
//! - **path_full** -- each ancestor's `path_id` joined with dots, `ch4.main.sec2`.
//!   The machine path, and what identifies a section across the handover.
//! - **path_coded** -- each ancestor's `number_code` joined with dots, `4.2`. The
//!   human path: total and unambiguous, so it is safe to accept as typed input,
//!   but not an identity, because renumbering a book moves codes while
//!   `path_full` stays put.
//!
//! Two kinds of node contribute nothing to the coded path. A parent's named
//! default flow is transparent, which is what makes `ch4.main.sec2` and
//! `ch4.sec2` -- a section straight under the chapter, no flow at all -- both
//! code to `4.2`; interposing a flow level later therefore rewrites every
//! `path_full` beneath it and changes no coded path, which is precisely the
//! restructuring the Codex's *Add flows* tool performs. And a tier whose
//! `in_path_coded` is false drops out wholesale, for a book that numbers its
//! chapters straight through its parts.
//!
//! A section with no `number_code` also contributes nothing, but that is a
//! defect rather than a rule: `structure_validate` reports it. It deliberately
//! does **not** fall back on `path_id` the way Palimpsest's `full_path_coded()`
//! does. That fallback was a kindness written when codes were laborious to
//! assign by hand; here every section is required to carry one, so the branch
//! would only ever fire on a book that is already broken, and it would hide the
//! breakage behind a path that looks plausible.

use crate::routes::projects::models::{Project, Section, StructureDb, SubsectionType};

/// One section of the tree, flattened, with everything a reader needs to place
/// it: both addresses, its depth, and what its parent made of it.
///
/// Borrowed rather than cloned, since every caller either renders these
/// immediately or copies out the fields it wants.
#[derive(Debug, Clone)]
pub struct SectionRow<'a> {
    pub section: &'a Section,
    /// `ch4.main.sec2`.
    pub path_full: String,
    /// `4.2`. Empty only for a node that contributes nothing and has no
    /// contributing ancestor -- a top-level section missing its code.
    pub path_coded: String,
    /// 0 for a top-level node.
    pub depth: usize,
    /// Whether this node is a flow, which is to say whether its parent
    /// organises its children as flows. See [`is_flow`].
    pub is_flow: bool,
    /// Whether this node is the one its parent named in
    /// `subsection_default_flow`: the transparent default flow.
    pub is_default_flow: bool,
    /// Whether this node added a segment of its own to `path_coded`, or merely
    /// inherited its parent's whole.
    ///
    /// Three kinds of node inherit: a default flow, a node on a tier left out
    /// of the coded path, and a node whose code is missing. A node that
    /// inherits shares a coded path with its parent by construction, so this is
    /// what keeps `structure_validate` from reading that as a collision.
    pub contributes_code: bool,
    /// The parent's `path_full`, or `None` at the top of the tree.
    pub parent_path_full: Option<String>,
}

/// Whether a node is a flow rather than a section.
///
/// Derived, never stored. The parent's [`SubsectionType`] already says which of
/// the two its children are, and a parent cannot mix them, so a node's own kind
/// follows from where it sits. A second stored field could only ever disagree
/// with this one, and no reader would know which to believe.
///
/// A node at the top of the tree has no parent to ask, and is a section: a book
/// opens on its parts or chapters. A book whose top level is parallel tracks
/// expresses that with a flow level under each chapter, which is the migration
/// this design is for.
pub fn is_flow(parent: Option<&Section>) -> bool {
    matches!(
        parent.map(|p| p.subsection_type),
        Some(SubsectionType::Flows)
    )
}

/// Whether `child` is the flow its parent named as the default.
///
/// Checks the parent's `subsection_type` as well as the name, so a stale
/// `subsection_default_flow` left behind on a parent that has since been
/// organised back into sections makes no node transparent. Validation reports
/// that leftover separately.
pub fn is_default_flow(parent: Option<&Section>, child: &Section) -> bool {
    let Some(parent) = parent else {
        return false;
    };
    parent.subsection_type == SubsectionType::Flows
        && parent.subsection_default_flow.as_deref() == Some(child.path_id.as_str())
}

/// Every section in the tree, depth first, in document order.
///
/// Document order is what the Codex's table and the MCP listing both want: it
/// is the order the book reads in, so a row's position is itself information.
pub fn walk<'a>(db: &'a StructureDb, project: &Project) -> Vec<SectionRow<'a>> {
    let mut rows = Vec::new();
    walk_level(&db.sections, None, None, "", 0, project, &mut rows);
    rows
}

#[allow(clippy::too_many_arguments)]
fn walk_level<'a>(
    sections: &'a [Section],
    parent: Option<&'a Section>,
    parent_path_full: Option<&str>,
    parent_path_coded: &str,
    depth: usize,
    project: &Project,
    rows: &mut Vec<SectionRow<'a>>,
) {
    for section in sections {
        let path_full = match parent_path_full {
            Some(prefix) => format!("{prefix}.{}", section.path_id),
            None => section.path_id.clone(),
        };

        let default_flow = is_default_flow(parent, section);
        let segment = coded_segment(section, is_flow(parent), default_flow, project);
        let path_coded = match &segment {
            Some(segment) if parent_path_coded.is_empty() => segment.clone(),
            Some(segment) => format!("{parent_path_coded}.{segment}"),
            // Contributes nothing: the node inherits its parent's coded path
            // whole, which is exactly what makes a default flow transparent.
            None => parent_path_coded.to_string(),
        };

        rows.push(SectionRow {
            section,
            path_full: path_full.clone(),
            path_coded: path_coded.clone(),
            depth,
            is_flow: is_flow(parent),
            is_default_flow: default_flow,
            contributes_code: segment.is_some(),
            parent_path_full: parent_path_full.map(str::to_string),
        });

        walk_level(
            &section.subsections,
            Some(section),
            Some(&path_full),
            &path_coded,
            depth + 1,
            project,
            rows,
        );
    }
}

/// What one node contributes to the coded path, if anything.
///
/// The level scheme is consulted for sections only. A flow is not a tier of the
/// book -- it is a parallel track inside one -- so `in_path_coded`, which is an
/// editorial choice about a whole tier, has nothing to say about it. A flow's
/// transparency is governed by one thing: whether its parent named it the
/// default. Reading the scheme for flows too would mean a book that omits its
/// section tier silently dropped its infobox track out of every citation.
fn coded_segment(
    section: &Section,
    is_flow: bool,
    is_default_flow: bool,
    project: &Project,
) -> Option<String> {
    if is_default_flow {
        return None;
    }
    if !is_flow && !project.level_scheme(section.kind).in_path_coded {
        return None;
    }
    section.number_code.clone().filter(|c| !c.is_empty())
}

/// Find one section by its `path_full`.
///
/// By `path_full` and not by `path_coded`, deliberately: this is the lookup an
/// edit uses, and an edit has to land on the section the caller meant even in a
/// book somebody is midway through renumbering.
pub fn find<'a>(db: &'a StructureDb, path_full: &str) -> Option<&'a Section> {
    let mut sections: &'a [Section] = &db.sections;
    let mut found: Option<&'a Section> = None;
    for segment in path_full.split('.') {
        let section = sections.iter().find(|s| s.path_id == segment)?;
        found = Some(section);
        sections = &section.subsections;
    }
    found
}

/// Find one section by its `path_full`, mutably.
pub fn find_mut<'a>(db: &'a mut StructureDb, path_full: &str) -> Option<&'a mut Section> {
    let mut sections: &'a mut Vec<Section> = &mut db.sections;
    let mut segments = path_full.split('.').peekable();
    while let Some(segment) = segments.next() {
        let index = sections.iter().position(|s| s.path_id == segment)?;
        if segments.peek().is_none() {
            return sections.get_mut(index);
        }
        sections = &mut sections[index].subsections;
    }
    None
}

#[cfg(test)]
mod tests;
