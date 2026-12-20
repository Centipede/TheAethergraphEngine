//! The operations that reshape a structure tree, as plain functions over a
//! `StructureDb`.
//!
//! Here rather than in a handler or an MCP tool because both drive them: the
//! Codex's *Add flows* button and the agent's `add_flows` have to mean exactly
//! the same thing, or a book worked on from both sides ends up with two
//! conventions in it. The functions take a tree and a project, mutate the tree,
//! and report what they did; loading, validating and writing stay with the
//! caller.
//!
//! An operation leaves alone anything the operator has already decided, unless
//! told otherwise. They and the agent ping-pong through a book, correcting by
//! hand what a sweep could not place, and a default that overwrote would undo
//! that work silently -- a wrong value being much harder to find later than a
//! missing one. So every one of these skips an already-set field by default,
//! gates the overwrite behind `reassign`, and reports what it skipped along
//! with the value it kept.

use crate::routes::projects::models::{
    Project, Section, SectionHeadline, SectionKind, StructureDb, SubsectionType,
};
use crate::routes::projects::structure_paths;

/// What an operation changed, and what it deliberately did not.
///
/// `skipped` is not an error list: it is the record of work the operator had
/// already done, which the agent is expected to read back to them rather than
/// quietly step over.
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct EditReport {
    /// One line per change, naming the section by `path_full`.
    pub changed: Vec<String>,
    /// One line per field left as it was, with the value it kept.
    pub skipped: Vec<String>,
}

impl EditReport {
    fn changed(&mut self, line: impl Into<String>) {
        self.changed.push(line.into());
    }

    fn skipped(&mut self, line: impl Into<String>) {
        self.skipped.push(line.into());
    }
}

/// The properties `set_properties` can write. `None` means "say nothing about
/// this field", which is different from clearing it -- clearing is not offered,
/// since every one of these is either required or an optional override whose
/// absence is expressed by never having set it.
#[derive(Debug, Default, Clone)]
pub struct SectionProperties {
    pub path_id: Option<String>,
    pub number_code: Option<String>,
    pub title: Option<String>,
    pub pure_title: Option<String>,
    pub title_prefix: Option<String>,
}

/// Write properties onto one section, named by `path_full`.
///
/// Renaming `path_id` moves the section's whole machine address, and every
/// descendant's with it. The coded paths are untouched, which is the point of
/// keeping the two apart.
pub fn set_properties(
    db: &mut StructureDb,
    path_full: &str,
    props: &SectionProperties,
    reassign: bool,
) -> Result<EditReport, String> {
    let section = structure_paths::find_mut(db, path_full)
        .ok_or_else(|| format!("No section at '{path_full}'."))?;

    let mut report = EditReport::default();

    // `title` is the one field with no "unset" state -- a section always has
    // one, even if it is empty -- so an empty string counts as not yet
    // assigned.
    let set = |field: &str,
                   target: &mut Option<String>,
                   value: &Option<String>,
                   report: &mut EditReport| {
        let Some(value) = value else { return };
        match target.as_deref().filter(|existing| !existing.is_empty()) {
            Some(existing) if existing == value => {}
            Some(existing) if !reassign => report.skipped(format!(
                "{path_full}: {field} is already '{existing}', left as it is"
            )),
            Some(existing) => {
                report.changed(format!("{path_full}: {field} '{existing}' -> '{value}'"));
                *target = Some(value.clone());
            }
            None => {
                report.changed(format!("{path_full}: {field} set to '{value}'"));
                *target = Some(value.clone());
            }
        }
    };

    set("number_code", &mut section.number_code, &props.number_code, &mut report);
    set("pure_title", &mut section.pure_title, &props.pure_title, &mut report);
    set("title_prefix", &mut section.title_prefix, &props.title_prefix, &mut report);

    if let Some(title) = &props.title {
        let existing = section.title.clone();
        if existing.is_empty() {
            section.title = title.clone();
            report.changed(format!("{path_full}: title set to '{title}'"));
        } else if &existing == title {
        } else if reassign {
            section.title = title.clone();
            report.changed(format!("{path_full}: title '{existing}' -> '{title}'"));
        } else {
            report.skipped(format!(
                "{path_full}: title is already '{existing}', left as it is"
            ));
        }
    }

    if let Some(path_id) = &props.path_id {
        let existing = section.path_id.clone();
        if &existing != path_id {
            if reassign {
                section.path_id = path_id.clone();
                report.changed(format!(
                    "{path_full}: path_id '{existing}' -> '{path_id}', which moves this \
                     section's path_full and every descendant's"
                ));
            } else {
                report.skipped(format!(
                    "{path_full}: path_id is already '{existing}', left as it is -- \
                     renaming it moves every descendant's address, so it needs reassign"
                ));
            }
        }
    }

    Ok(report)
}

/// A headline being turned into a section.
#[derive(Debug, Clone)]
pub struct NewSection {
    /// The printed page name the heading sits on, as `Headline::page` holds it.
    pub page: String,
    pub block_id: String,
    /// The heading's level, copied from the headline row rather than chosen
    /// here: the hOCR block says what it is.
    pub kind: SectionKind,
    /// The heading's own words, for a starting title. Empty where the page
    /// could not be read -- a section with no title is worth more than no
    /// section, and the title is the operator's to write anyway.
    pub title: String,
}

/// Turn headlines into sections, under a parent or at the root of the book.
///
/// This is the one direction that is never automatic. A heading becoming a
/// section, and where it then hangs, is an editorial decision: a book that
/// wants a flow level under each chapter cannot have its H2s filed under its
/// H1s by a machine, which is exactly why `structure_sync` adds headline rows
/// and never sections. So the operator picks the headings and picks the parent,
/// and this does only what they said.
///
/// A heading that is already a section is skipped and reported, not added
/// twice: selecting a range in the outliner is a rough gesture, and the rows
/// that were already dealt with should not punish it.
///
/// `number_code` is deliberately left unset. Codes come from the level scheme
/// in a sweep over a whole tier, not from the order headings happened to be
/// added in, so the new sections are reported as missing codes until
/// `number_level` settles them.
pub fn add_sections(
    db: &mut StructureDb,
    project: &Project,
    parent: Option<&str>,
    sources: &[NewSection],
) -> Result<EditReport, String> {
    if sources.is_empty() {
        return Err("No headings given. Pick them in the outline first.".to_string());
    }

    if let Some(path_full) = parent {
        let section = structure_paths::find(db, path_full)
            .ok_or_else(|| format!("No section at '{path_full}'."))?;
        if section.subsection_type == SubsectionType::Flows {
            let tracks: Vec<&str> = section
                .subsections
                .iter()
                .map(|s| s.path_id.as_str())
                .collect();
            return Err(format!(
                "{path_full} is organised into parallel tracks, so a section cannot hang \
                 directly under it -- its children are flows. Pick the track these \
                 headings belong to{}.",
                if tracks.is_empty() {
                    String::new()
                } else {
                    format!(": {}", tracks.join(", "))
                }
            ));
        }
    }

    let mut report = EditReport::default();
    let mut added: Vec<(String, String)> = Vec::new();

    for source in sources {
        if let Some(existing) = section_for_headline(&db.sections, "", source) {
            report.skipped(format!(
                "{} \u{b7} {}: already a section, at {existing}",
                source.page, source.block_id
            ));
            continue;
        }

        let siblings: &mut Vec<Section> = match parent {
            None => &mut db.sections,
            Some(path_full) => {
                &mut structure_paths::find_mut(db, path_full)
                    .ok_or_else(|| format!("No section at '{path_full}'."))?
                    .subsections
            }
        };

        let path_id = next_path_id(siblings, &project.level_scheme(source.kind).path_prefix);
        siblings.push(Section {
            path_id: path_id.clone(),
            kind: source.kind,
            title: source.title.trim().to_string(),
            number_code: None,
            pure_title: None,
            title_prefix: None,
            subsection_default_flow: None,
            is_linked: true,
            is_orphaned: false,
            is_suggested: false,
            headline: Some(SectionHeadline {
                page: source.page.clone(),
                block_id: source.block_id.clone(),
            }),
            subsection_type: SubsectionType::Sections,
            subsections: vec![],
        });

        let path_full = match parent {
            None => path_id,
            Some(prefix) => format!("{prefix}.{path_id}"),
        };
        report.changed(format!(
            "{path_full}: added from the heading on page {} ({})",
            source.page, source.block_id
        ));
        added.push((source.page.clone(), source.block_id.clone()));
    }

    // The headline rows these came from are linked now. `structure_sync` owns
    // `is_linked` in the other direction -- it recomputes the flag from the
    // page's blocks -- but it reads the sections to do so, so setting it here
    // agrees with what the next reconcile would work out anyway.
    for headline in &mut db.headlines {
        if added
            .iter()
            .any(|(page, block_id)| &headline.page == page && &headline.block_id == block_id)
        {
            headline.is_linked = true;
        }
    }

    Ok(report)
}

/// The `path_full` of the section already anchored to this heading, if there is
/// one.
fn section_for_headline(
    sections: &[Section],
    prefix: &str,
    source: &NewSection,
) -> Option<String> {
    for section in sections {
        let path_full = if prefix.is_empty() {
            section.path_id.clone()
        } else {
            format!("{prefix}.{}", section.path_id)
        };
        if let Some(headline) = &section.headline {
            if headline.page == source.page && headline.block_id == source.block_id {
                return Some(path_full);
            }
        }
        if let Some(found) = section_for_headline(&section.subsections, &path_full, source) {
            return Some(found);
        }
    }
    None
}

/// The first `{prefix}{n}` no sibling is using.
///
/// From the level's `path_prefix`, so a chapter comes out `ch1` and not
/// `section-4-b`: a path_id follows the book's scheme rather than being
/// invented per section. Counting past what is taken rather than from the
/// sibling count, so inserting into a tier somebody has already pruned does not
/// collide.
fn next_path_id(siblings: &[Section], prefix: &str) -> String {
    let taken: Vec<&str> = siblings.iter().map(|s| s.path_id.as_str()).collect();
    let prefix = if prefix.is_empty() { "sec" } else { prefix };
    (1..)
        .map(|n| format!("{prefix}{n}"))
        .find(|candidate| !taken.contains(&candidate.as_str()))
        .expect("an unused path_id exists for any finite sibling set")
}

/// Delete a section, and everything under it.
///
/// Refused while it still holds subsections unless `with_subsections`: the
/// whole subtree goes with it and there is no undo. The headline rows it was
/// anchored to are left alone -- a heading is still on the page, and
/// `structure_sync` will mark it unlinked at the next reconcile.
pub fn delete_sections(
    db: &mut StructureDb,
    targets: &[String],
    with_subsections: bool,
) -> Result<EditReport, String> {
    let mut report = EditReport::default();

    // Deepest first, for the same reason the flow operations are: removing a
    // parent takes its children's paths with it.
    for target in deepest_first(targets) {
        let Some(section) = structure_paths::find(db, &target) else {
            report.skipped(format!("{target}: not there, nothing to delete"));
            continue;
        };
        let holds = section.subsections.len();
        if holds > 0 && !with_subsections {
            report.skipped(format!(
                "{target}: still holds {holds} subsection{}, left as it is. Deleting it \
                 takes them with it, and there is no undo.",
                if holds == 1 { "" } else { "s" }
            ));
            continue;
        }

        let (parent_path, path_id) = match target.rsplit_once('.') {
            Some((prefix, id)) => (Some(prefix.to_string()), id.to_string()),
            None => (None, target.clone()),
        };
        let siblings: &mut Vec<Section> = match &parent_path {
            None => &mut db.sections,
            Some(prefix) => {
                &mut structure_paths::find_mut(db, prefix)
                    .ok_or_else(|| format!("No section at '{prefix}'."))?
                    .subsections
            }
        };
        let Some(index) = siblings.iter().position(|s| s.path_id == path_id) else {
            report.skipped(format!("{target}: not there, nothing to delete"));
            continue;
        };

        // A parent organised into flows has just lost one of its tracks, and
        // may have lost the one it named as the default. Saying so here, rather
        // than letting validation refuse the save with nothing to point at.
        if let Some(prefix) = &parent_path {
            let still_default = structure_paths::find(db, prefix)
                .and_then(|p| p.subsection_default_flow.clone())
                .is_some_and(|name| name == path_id);
            if still_default {
                report.skipped(format!(
                    "{target}: is its parent's default flow, which cannot simply be \
                     deleted -- use Remove from sections, which lifts its sections back up."
                ));
                continue;
            }
        }

        let siblings: &mut Vec<Section> = match &parent_path {
            None => &mut db.sections,
            Some(prefix) => {
                &mut structure_paths::find_mut(db, prefix)
                    .ok_or_else(|| format!("No section at '{prefix}'."))?
                    .subsections
            }
        };
        siblings.remove(index);
        report.changed(format!(
            "{target}: deleted{}",
            if holds == 0 {
                String::new()
            } else {
                format!(", with the {holds} subsections under it")
            }
        ));
    }

    Ok(report)
}

/// Fill in the `number_code` of every section at one level, from that level's
/// `code_style`.
///
/// `scope` limits the sweep to one subtree, by `path_full`; `None` sweeps the
/// book. A section's ordinal is its position among its siblings, counting from
/// one and counting every sibling, whether or not it is of the level being
/// swept -- so a book whose chapters and appendices sit side by side numbers
/// them straight through, which is what print does.
///
/// Flows are never numbered here. A flow's code stands for a track rather than
/// a position, so numbering it by where it happens to sit would produce a code
/// that means nothing; `add_flows` gives a flow its code from its name.
pub fn number_level(
    db: &mut StructureDb,
    project: &Project,
    level: SectionKind,
    scope: Option<&str>,
    reassign: bool,
) -> Result<EditReport, String> {
    let style = project.level_scheme(level).code_style;
    let mut report = EditReport::default();

    let roots: &mut Vec<Section> = match scope {
        None => &mut db.sections,
        Some(path_full) => {
            let section = structure_paths::find_mut(db, path_full)
                .ok_or_else(|| format!("No section at '{path_full}'."))?;
            &mut section.subsections
        }
    };
    let prefix = scope.unwrap_or("").to_string();

    number_level_in(roots, &prefix, false, level, style, reassign, &mut report);
    Ok(report)
}

#[allow(clippy::too_many_arguments)]
fn number_level_in(
    sections: &mut [Section],
    parent_path_full: &str,
    parent_is_flows: bool,
    level: SectionKind,
    style: crate::routes::projects::models::CodeStyle,
    reassign: bool,
    report: &mut EditReport,
) {
    for (index, section) in sections.iter_mut().enumerate() {
        let path_full = if parent_path_full.is_empty() {
            section.path_id.clone()
        } else {
            format!("{parent_path_full}.{}", section.path_id)
        };

        if section.kind == level && !parent_is_flows {
            let ordinal = index + 1;
            match style.render(ordinal) {
                None => report.skipped(format!(
                    "{path_full}: position {ordinal} has no code in this level's style, \
                     so it needs one written by hand"
                )),
                Some(code) => match section.number_code.as_deref().filter(|c| !c.is_empty()) {
                    Some(existing) if existing == code => {}
                    Some(existing) if !reassign => report.skipped(format!(
                        "{path_full}: number_code is already '{existing}', left as it is"
                    )),
                    Some(existing) => {
                        report.changed(format!(
                            "{path_full}: number_code '{existing}' -> '{code}'"
                        ));
                        section.number_code = Some(code);
                    }
                    None => {
                        report.changed(format!("{path_full}: number_code set to '{code}'"));
                        section.number_code = Some(code);
                    }
                },
            }
        }

        let children_are_flows = section.subsection_type == SubsectionType::Flows;
        number_level_in(
            &mut section.subsections,
            &path_full,
            children_are_flows,
            level,
            style,
            reassign,
            report,
        );
    }
}

/// Reorganise sections to hold parallel tracks.
///
/// For each named section: its children become flows, the project's default
/// flow is created and named as the default, and whatever children the section
/// already held **move down into that default flow**. That reparenting is the
/// whole reason this is one operation rather than two -- it rewrites
/// `path_full` for every descendant and leaves every `path_coded` exactly as it
/// was, which is only true because the default flow is transparent.
///
/// Flow names come from the project's own vocabulary and nowhere else, so that
/// a flow means the same thing in every chapter of the book. A name the project
/// does not list refuses the whole call: half a book reorganised under two
/// vocabularies is worse than a book nobody has touched.
///
/// A non-default flow is given its own name as its `number_code`, since that is
/// the only code derivable without guessing an abbreviation -- `4.infoboxes.2`
/// rather than `4.ib.2`. Shortening it is an edit the operator makes once per
/// book, in the Codex.
pub fn add_flows(
    db: &mut StructureDb,
    project: &Project,
    targets: &[String],
    flow_names: &[String],
) -> Result<EditReport, String> {
    if targets.is_empty() {
        return Err("No sections named. Pass the path_full of each section to \
                    reorganise."
            .to_string());
    }
    if flow_names.is_empty() {
        return Err("No flow names given.".to_string());
    }

    let vocabulary: Vec<&str> = project.flows.iter().map(|f| f.name.as_str()).collect();
    let unknown: Vec<&str> = flow_names
        .iter()
        .map(String::as_str)
        .filter(|name| !vocabulary.contains(name))
        .collect();
    if !unknown.is_empty() {
        return Err(format!(
            "The project does not list the flow {}: {}. Flow names come from the project \
             overview and nowhere else, so that a flow means the same thing in every \
             chapter. This book lists: {}.",
            if unknown.len() == 1 { "name" } else { "names" },
            unknown.join(", "),
            if vocabulary.is_empty() {
                "none yet".to_string()
            } else {
                vocabulary.join(", ")
            }
        ));
    }

    let default_name = project.default_flow_name().ok_or_else(|| {
        "This book marks none of its flow names as the default, so there is nothing valid \
         to assign: a parent organised into flows must name one. Mark the body track in \
         the project overview first."
            .to_string()
    })?
    .to_string();

    if !flow_names.contains(&default_name) {
        return Err(format!(
            "'{default_name}' is this book's default flow and has to be among the flows \
             added, since it is the track the existing sections move into."
        ));
    }

    let mut report = EditReport::default();

    for target in deepest_first(targets) {
        let section = structure_paths::find_mut(db, &target)
            .ok_or_else(|| format!("No section at '{target}'."))?;
        add_flows_to(section, &target, &default_name, flow_names, &mut report);
    }

    Ok(report)
}

/// The targets of one call, deepest first and without repeats.
///
/// Order matters because these operations move paths. Reorganising a chapter
/// into flows moves every section under it one level down, so a selection that
/// holds a part *and* its chapters -- which is what dragging down the table
/// gives you, and a perfectly reasonable thing to want -- would find the
/// chapters gone from the paths it was handed the moment the part was done.
///
/// Deepest first avoids it without asking the operator to understand it: a
/// section is reorganised before any ancestor that would move it, and an
/// ancestor moving an already-finished section carries its new flow level along
/// wholesale. The alternative, refusing a selection that spans a parent and its
/// children, would be correct and useless.
fn deepest_first(targets: &[String]) -> Vec<String> {
    let mut unique: Vec<String> = Vec::with_capacity(targets.len());
    for target in targets {
        if !unique.contains(target) {
            unique.push(target.clone());
        }
    }
    unique.sort_by_key(|path| std::cmp::Reverse(path.split('.').count()));
    unique
}

fn add_flows_to(
    section: &mut Section,
    path_full: &str,
    default_name: &str,
    flow_names: &[String],
    report: &mut EditReport,
) {
    let flow_kind = section.kind.below();
    let already_flows = section.subsection_type == SubsectionType::Flows;

    if !already_flows {
        // The reparenting. Everything the section held goes into the default
        // track, which contributes no segment, so not one coded path beneath
        // here moves.
        let existing = std::mem::take(&mut section.subsections);
        let moved = existing.len();
        let mut default_flow = flow_node(default_name, flow_kind, None);
        default_flow.subsections = existing;
        section.subsections.push(default_flow);
        section.subsection_type = SubsectionType::Flows;
        section.subsection_default_flow = Some(default_name.to_string());
        report.changed(format!(
            "{path_full}: organised into flows, default '{default_name}'{}",
            if moved == 0 {
                String::new()
            } else {
                format!(
                    ", and {moved} section{} moved down into it -- their path_full \
                     changed, their path_coded did not",
                    if moved == 1 { "" } else { "s" }
                )
            }
        ));
    } else if section.subsection_default_flow.as_deref() != Some(default_name) {
        // Already organised into flows, but naming a different default. Leave
        // it: which track is the body is the operator's call, and it is not
        // this tool's business to move it.
        report.skipped(format!(
            "{path_full}: already organised into flows with '{}' as its default, left \
             as it is",
            section.subsection_default_flow.as_deref().unwrap_or("none")
        ));
    }

    for name in flow_names {
        if name == default_name {
            continue;
        }
        if section.subsections.iter().any(|s| &s.path_id == name) {
            report.skipped(format!("{path_full}.{name}: already there, left as it is"));
            continue;
        }
        section
            .subsections
            .push(flow_node(name, flow_kind, Some(name)));
        report.changed(format!("{path_full}.{name}: added"));
    }
}

/// A flow node: floating by construction, since a flow is a logical container
/// and has no headline on any page to be linked to.
fn flow_node(name: &str, kind: SectionKind, number_code: Option<&str>) -> Section {
    Section {
        path_id: name.to_string(),
        kind,
        title: name.to_string(),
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

/// Undo `add_flows`: take named flows off each section.
///
/// Removing the default flow lifts its children back up into the parent and
/// organises the parent into sections again -- the exact inverse of the move
/// `add_flows` made, and again without touching a coded path. Removing a flow
/// that still holds sections is refused unless `discard_contents`: the sections
/// under it would go with it, and there is no undo.
pub fn remove_flows(
    db: &mut StructureDb,
    targets: &[String],
    flow_names: &[String],
    discard_contents: bool,
) -> Result<EditReport, String> {
    let mut report = EditReport::default();

    // Deepest first, for the same reason `add_flows` is: lifting a default
    // track's sections back up moves every path beneath it.
    for target in deepest_first(targets) {
        let target = target.as_str();
        let section = structure_paths::find_mut(db, target)
            .ok_or_else(|| format!("No section at '{target}'."))?;

        if section.subsection_type != SubsectionType::Flows {
            report.skipped(format!(
                "{target}: is not organised into flows, nothing to remove"
            ));
            continue;
        }

        // The default track goes last, whatever order the caller listed the
        // names in. It is kept while other tracks remain -- a parent organised
        // into flows must have a body track -- so taking it first would skip
        // it, remove the parallel tracks, and leave the operator pressing the
        // same button twice to get the one result they asked for.
        let mut ordered: Vec<&String> = flow_names.iter().collect();
        let default_name = section.subsection_default_flow.clone();
        ordered.sort_by_key(|name| default_name.as_deref() == Some(name.as_str()));

        for name in ordered {
            let Some(index) = section.subsections.iter().position(|s| &s.path_id == name) else {
                report.skipped(format!("{target}.{name}: not there, nothing to remove"));
                continue;
            };

            let is_default = section.subsection_default_flow.as_deref() == Some(name.as_str());
            let holds = section.subsections[index].subsections.len();

            if is_default {
                let flow = section.subsections.remove(index);
                let lifted = flow.subsections.len();
                if section.subsections.is_empty() {
                    section.subsections = flow.subsections;
                    section.subsection_type = SubsectionType::Sections;
                    section.subsection_default_flow = None;
                    report.changed(format!(
                        "{target}: default flow '{name}' removed and its {lifted} \
                         section{} lifted back up; the parent holds sections again, and \
                         no coded path moved",
                        if lifted == 1 { "" } else { "s" }
                    ));
                } else {
                    // Other tracks remain, so there is still a flow level and
                    // it still needs a default. Put the flow back rather than
                    // leave the parent invalid.
                    section.subsections.insert(index, flow);
                    report.skipped(format!(
                        "{target}.{name}: is the default flow and other tracks remain, so \
                         removing it would leave the parent with no body track. Remove \
                         the other tracks first, or name a different default."
                    ));
                }
                continue;
            }

            if holds > 0 && !discard_contents {
                report.skipped(format!(
                    "{target}.{name}: still holds {holds} section{}, left as it is. \
                     Removing it takes them with it, and there is no undo.",
                    if holds == 1 { "" } else { "s" }
                ));
                continue;
            }

            section.subsections.remove(index);
            report.changed(format!(
                "{target}.{name}: removed{}",
                if holds == 0 {
                    String::new()
                } else {
                    format!(", discarding the {holds} sections under it")
                }
            ));
        }
    }

    Ok(report)
}

/// Switch a section between holding sections and holding flows.
///
/// Flipping to flows is not a relabelling: it is [`add_flows`] with the
/// project's default track alone, children and all. Flipping back to sections
/// is [`remove_flows`] of the default. Which is why the Codex's property editor
/// calls this rather than writing `subsection_type` -- writing the word on its
/// own would leave a parent organised into flows with no default named, which
/// is a tree that cannot be saved.
pub fn set_subsection_type(
    db: &mut StructureDb,
    project: &Project,
    path_full: &str,
    subsection_type: SubsectionType,
) -> Result<EditReport, String> {
    let section = structure_paths::find_mut(db, path_full)
        .ok_or_else(|| format!("No section at '{path_full}'."))?;

    if section.subsection_type == subsection_type {
        let mut report = EditReport::default();
        report.skipped(format!(
            "{path_full}: already organised into {}",
            match subsection_type {
                SubsectionType::Flows => "flows",
                SubsectionType::Sections => "sections",
            }
        ));
        return Ok(report);
    }

    match subsection_type {
        SubsectionType::Flows => {
            let default_name = project
                .default_flow_name()
                .ok_or_else(|| {
                    "This book marks none of its flow names as the default. Mark the body \
                     track in the project overview first."
                        .to_string()
                })?
                .to_string();
            add_flows(db, project, &[path_full.to_string()], &[default_name])
        }
        SubsectionType::Sections => {
            let default_name = section
                .subsection_default_flow
                .clone()
                .ok_or_else(|| {
                    format!(
                        "{path_full} is organised into flows but names no default, so there \
                         is no track to lift back up. Name one first."
                    )
                })?;
            let others: Vec<String> = section
                .subsections
                .iter()
                .map(|s| s.path_id.clone())
                .filter(|id| *id != default_name)
                .collect();
            if !others.is_empty() {
                return Err(format!(
                    "{path_full} still holds the parallel track{} {}. Organising it back \
                     into sections would have nowhere to put them: remove them first.",
                    if others.len() == 1 { "" } else { "s" },
                    others.join(", ")
                ));
            }
            remove_flows(db, &[path_full.to_string()], &[default_name], false)
        }
    }
}

#[cfg(test)]
mod tests;
