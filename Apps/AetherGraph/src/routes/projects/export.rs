//! The Bindery: a whole book, out of the compilations already on disk.
//!
//! Not a compiler. Everything that decides what a section *says* -- which
//! blocks carry it, how its lines join, which heading level it gets -- was
//! settled by [`section_map`] and [`section_compile`] and written to
//! `sections/compilations/<path_full>/section.md`. This module reads those
//! files and nothing else: it never opens a page, never parses hOCR and never
//! crops a picture.
//!
//! What it contributes is the one thing a section cannot know: where it sits in
//! the book. The order comes from the section tree, walked in document order,
//! and that is also what tells a sectioned export which file links to which.
//!
//! # Why it presumes
//!
//! A section that has not been compiled is reported, not compiled on the spot.
//! Compiling is the Codex's job and the operator watches it there, a section at
//! a time, against the prose; an export that quietly compiled forty sections
//! would be doing that work with nobody looking. So the export says which
//! sections are missing and goes ahead with the rest -- a book with one chapter
//! outstanding is still worth reading, and the report names the chapter.
//!
//! Staleness is reported the same way, from the file dates alone: a
//! `section.md` older than the mapping it came from means the pages or the tree
//! moved under it, so its text is behind the book.
//!
//! [`section_map`]: super::section_map
//! [`section_compile`]: super::section_compile

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;

use crate::routes::projects::models::Project;
use crate::routes::projects::section_compile::markdown::IMAGES_DIR;
use crate::routes::projects::{storage, structure_paths};

pub mod sectioned;
pub mod single;

/// What the Bindery can write.
///
/// The slug is the URL segment and the folder name both, so the two cannot
/// drift: an export lands in a folder named after the button that made it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportMode {
    /// The whole book as one Markdown file.
    MarkdownSingle,
    /// One Markdown file per section, in a flat folder, linked to each other.
    MarkdownSections,
}

impl ExportMode {
    /// The mode a request names, or `None` for anything else.
    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug {
            "markdown-single" => Some(Self::MarkdownSingle),
            "markdown-sections" => Some(Self::MarkdownSections),
            _ => None,
        }
    }

    /// Both the URL segment and the folder the export is written into.
    pub fn slug(self) -> &'static str {
        match self {
            Self::MarkdownSingle => "markdown-single",
            Self::MarkdownSections => "markdown-sections",
        }
    }
}

/// One section of the book, with whatever has been compiled of it.
///
/// Built from the tree and the compilations together, which is the only place
/// the two meet: the tree knows the order and the nesting, the compilation
/// knows the words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpineEntry {
    pub path_full: String,
    /// 0 for a top-level section, as [`structure_paths::walk`] counts it.
    pub depth: usize,
    /// The printed title, as the tree holds it.
    pub title: String,
    /// This section's own children, in reading order -- the links a sectioned
    /// export puts at the foot of its file.
    pub children: Vec<String>,
    /// The compiled Markdown, where there is a compilation on disk.
    pub markdown: Option<String>,
    /// Whether a mapping exists at all. A section with none holds no content:
    /// an empty parent above its chapters, a flow nothing is filed under.
    pub mapped: bool,
    /// Whether the compilation is older than the mapping it was made from.
    pub stale: bool,
    /// The pictures beside the compilation, to be copied along with it.
    pub images: Vec<PathBuf>,
}

impl SpineEntry {
    /// The heading this section gets when there is nothing compiled to supply
    /// one.
    ///
    /// Taken from its depth in the tree, which is the same ladder
    /// [`section_compile::markdown`] renders a compiled heading on, so the two
    /// agree in a book whose tree matches its typography -- and where they do
    /// not, the spine is still a spine. Markdown stops at six.
    ///
    /// [`section_compile::markdown`]: super::section_compile::markdown
    pub fn tree_heading(&self) -> String {
        let hashes = "#".repeat((self.depth + 1).min(6));
        format!("{hashes} {}", self.title.trim())
    }

    /// What this section contributes to an export: its compilation, or the
    /// heading that stands in for one.
    ///
    /// A section with no compilation is never silently dropped. Leaving it out
    /// would move its children up under the heading before it, which reads as
    /// a book that says something it does not; a bare heading reads as a
    /// chapter whose text is not in yet, which is the truth, and the report
    /// says so in words.
    pub fn body(&self) -> String {
        match &self.markdown {
            Some(markdown) if !markdown.trim().is_empty() => markdown.trim().to_string(),
            _ => self.tree_heading(),
        }
    }
}

/// What one export wrote, and what it could not.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct ExportReport {
    pub mode: ExportMode,
    /// The folder it went into, in full: an export sits outside every project,
    /// so a path from the project folder down would not find it.
    pub written_to: String,
    /// Markdown files written, the index of a sectioned export included.
    pub files: usize,
    pub images: usize,
    /// Sections the export covers: every section of the tree that is not
    /// orphaned.
    pub sections: usize,
    /// Sections that carry content but have not been compiled. Their heading is
    /// in the export; their text is not.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// Sections whose compilation is older than their mapping: compiled, but
    /// before the last edit to the pages or the tree.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stale: Vec<String>,
    /// Sections that hold no content at all, and so can never be compiled --
    /// an empty parent above its chapters. Reported apart from `missing`
    /// because there is nothing to do about one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub empty: Vec<String>,
    /// Pictures that could not be copied, each with its reason. The text is
    /// written either way.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
}

/// Every section of the book, in reading order, with what has been compiled of
/// it.
///
/// Orphaned sections are left out, and so is everything under one: an orphan
/// has lost the headline that anchored it, so it names no blocks and its
/// children sit below a section the book no longer has.
pub fn spine(projects_dir: &PathBuf, project: &Project) -> Result<Vec<SpineEntry>, String> {
    let machine_name = &project.machine_name;
    let db = storage::try_load_structure_db(&storage::structuredb_path(
        projects_dir,
        machine_name,
    ))?;

    let mappings = storage::mappings_dir(projects_dir, machine_name);
    let compilations = storage::compilations_dir(projects_dir, machine_name);

    let rows = structure_paths::walk(&db, project);

    // A row whose parent was dropped is dropped with it. `walk` is depth first,
    // so a parent is always seen before its children and one pass suffices.
    let mut dropped: HashSet<String> = HashSet::new();
    let mut entries: Vec<SpineEntry> = Vec::new();

    for row in &rows {
        let parent_dropped = row
            .parent_path_full
            .as_ref()
            .is_some_and(|parent| dropped.contains(parent));
        if row.section.is_orphaned || parent_dropped {
            dropped.insert(row.path_full.clone());
            continue;
        }

        let mapping = mappings.join(format!("{}.json", row.path_full));
        let compiled = compilations.join(&row.path_full).join("section.md");
        let markdown = std::fs::read_to_string(&compiled).ok();

        let title = if row.section.title.trim().is_empty() {
            row.section.path_id.clone()
        } else {
            row.section.title.clone()
        };

        entries.push(SpineEntry {
            path_full: row.path_full.clone(),
            depth: row.depth,
            title,
            children: Vec::new(),
            stale: markdown.is_some() && is_stale(&mapping, &compiled),
            markdown,
            mapped: mapping.exists(),
            images: pictures(&compilations.join(&row.path_full).join(IMAGES_DIR)),
        });
    }

    // Children, now that it is settled which sections survived. A dropped
    // section must not be linked to, and a section whose only child was dropped
    // has no contents list at all.
    let kept: Vec<(String, Option<String>)> = rows
        .iter()
        .filter(|row| !dropped.contains(&row.path_full))
        .map(|row| (row.path_full.clone(), row.parent_path_full.clone()))
        .collect();
    for entry in &mut entries {
        entry.children = kept
            .iter()
            .filter(|(_, parent)| parent.as_deref() == Some(entry.path_full.as_str()))
            .map(|(path, _)| path.clone())
            .collect();
    }

    Ok(entries)
}

/// The top-level sections, which is what a sectioned export's index lists.
pub fn roots(spine: &[SpineEntry]) -> Vec<&SpineEntry> {
    spine.iter().filter(|entry| entry.depth == 0).collect()
}

/// One section, by path, out of a spine.
pub fn entry<'a>(spine: &'a [SpineEntry], path_full: &str) -> Option<&'a SpineEntry> {
    spine.iter().find(|entry| entry.path_full == path_full)
}

/// Export a book, and say what was written.
///
/// The format's folder is rebuilt rather than merged into: everything in it is
/// derived, so a section dropped from the tree since the last export should not
/// survive in it. Only that folder -- the other format's export, beside it,
/// is left alone.
pub fn export(
    projects_dir: &PathBuf,
    exports_dir: &PathBuf,
    project: &Project,
    mode: ExportMode,
) -> Result<ExportReport, String> {
    let spine = spine(projects_dir, project)?;

    let dir = storage::exports_dir(exports_dir, &project.machine_name).join(mode.slug());
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;

    let files = match mode {
        ExportMode::MarkdownSingle => vec![(
            format!("{}.md", project.machine_name),
            single::render(project, &spine),
        )],
        ExportMode::MarkdownSections => sectioned::render(project, &spine),
    };

    for (name, contents) in &files {
        let path = dir.join(name);
        std::fs::write(&path, contents).map_err(|e| format!("{}: {e}", path.display()))?;
    }

    let (images, problems) = copy_pictures(&spine, &dir)?;

    // Absolute, now that the folder exists to resolve: `projects_dir` defaults
    // to `./projects`, so the path this was built from is relative to whatever
    // directory the server happens to have been started in -- which is the one
    // thing the operator reading the report does not know.
    let written_to = std::fs::canonicalize(&dir).unwrap_or(dir);

    Ok(ExportReport {
        mode,
        written_to: written_to.display().to_string(),
        files: files.len(),
        images,
        sections: spine.len(),
        missing: spine
            .iter()
            .filter(|entry| entry.mapped && entry.markdown.is_none())
            .map(|entry| entry.path_full.clone())
            .collect(),
        stale: spine
            .iter()
            .filter(|entry| entry.stale)
            .map(|entry| entry.path_full.clone())
            .collect(),
        empty: spine
            .iter()
            .filter(|entry| !entry.mapped)
            .map(|entry| entry.path_full.clone())
            .collect(),
        problems,
    })
}

/// Every picture the export cites, in one folder beside the Markdown.
///
/// One folder for the whole book, however many sections it came from: a crop is
/// named `<page>-<block_id>.jpg`, and a page name and a block id are unique
/// across a book, so the names cannot collide and every `![..](images/..)` a
/// compilation already holds keeps pointing at its picture unchanged.
fn copy_pictures(spine: &[SpineEntry], dir: &Path) -> Result<(usize, Vec<String>), String> {
    let pictures: Vec<&PathBuf> = spine.iter().flat_map(|entry| entry.images.iter()).collect();
    if pictures.is_empty() {
        return Ok((0, Vec::new()));
    }

    let images_dir = dir.join(IMAGES_DIR);
    std::fs::create_dir_all(&images_dir).map_err(|e| format!("{}: {e}", images_dir.display()))?;

    let mut copied = 0;
    let mut problems = Vec::new();
    for picture in pictures {
        let Some(name) = picture.file_name() else {
            continue;
        };
        match std::fs::copy(picture, images_dir.join(name)) {
            Ok(_) => copied += 1,
            // The text is written either way, as it is when a compile cannot
            // cut a picture: a book that exports without one of its pictures is
            // worth having, and worth saying so about.
            Err(e) => problems.push(format!("{}: {e}", picture.display())),
        }
    }
    Ok((copied, problems))
}

/// The picture files in one compilation's `images/` folder, sorted.
///
/// Sorted because `read_dir` is not: the order decides nothing about the output
/// but it does decide the order problems are reported in, and a report that
/// shuffles between runs is a report nobody trusts.
fn pictures(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut pictures: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    pictures.sort();
    pictures
}

/// Whether a compilation is older than the mapping it was made from.
///
/// From the file dates alone, which is all that can be known without reading
/// both: a mapping is rewritten on every edit that could have moved the
/// section, so a mapping younger than the compilation beside it means the
/// compile has not been run since. A clock that cannot be read says no, since a
/// warning nobody can act on is worse than none.
fn is_stale(mapping: &Path, compiled: &Path) -> bool {
    let modified = |path: &Path| -> Option<SystemTime> {
        std::fs::metadata(path).ok()?.modified().ok()
    };
    match (modified(mapping), modified(compiled)) {
        (Some(mapping), Some(compiled)) => mapping > compiled,
        _ => false,
    }
}

/// A book's title, authors and date, as YAML front matter.
///
/// Front matter rather than an `# H1`, in both formats: the book's own top
/// level already takes `#` -- a part or a chapter -- and a title above it would
/// either fight that or push the whole ladder down a rung. Pandoc and every
/// static site generator read this block; a reader that does not shows it as
/// three lines of text at the top, which is no worse than a heading.
pub fn front_matter(project: &Project) -> String {
    let mut out = String::from("---\n");
    out.push_str(&format!("title: {}\n", yaml_string(&project.name)));
    if !project.authors.is_empty() {
        out.push_str("authors:\n");
        for author in &project.authors {
            out.push_str(&format!("  - {}\n", yaml_string(&author.full_name)));
        }
    }
    if let Some(published) = project.published {
        let format = time::macros::format_description!("[year]-[month]-[day]");
        if let Ok(date) = published.format(format) {
            out.push_str(&format!("date: {date}\n"));
        }
    }
    out.push_str("---\n");
    out
}

/// One YAML scalar, quoted.
///
/// Always quoted, never bare: a title is the book's own and may open with a
/// character YAML reads as syntax -- `- `, `? `, `*`, a leading `[` -- and a
/// quoted scalar has exactly two characters to escape.
fn yaml_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// One Markdown link's text, with the brackets that would end it escaped.
pub fn link_text(title: &str) -> String {
    title.replace('[', "\\[").replace(']', "\\]")
}

#[cfg(test)]
mod tests;
