//! One Markdown file per section, in a flat folder, linked to each other.
//!
//! Each file holds one section's own text and nothing below it; what would have
//! been its subsections' text is a list of links instead. The folder is flat
//! because the links are: a section's `path_full` already carries its whole
//! ancestry (`part1.ch1.sec2`), so `part1.ch1.sec2.md` is both unique and
//! readable, and a link between any two files is the file name alone -- no
//! `../..` to get wrong, and a file can be moved or served from anywhere as
//! long as its neighbours come with it.
//!
//! The pictures sit in one `images/` folder beside them all, which is what the
//! compilations' own `![..](images/..)` links already expect.

use crate::routes::projects::export::{entry, front_matter, link_text, roots, SpineEntry};
use crate::routes::projects::models::Project;

/// What the index of a sectioned export is called.
pub const INDEX: &str = "index.md";

/// Every file the export writes: the index first, then one per section in
/// reading order.
pub fn render(project: &Project, spine: &[SpineEntry]) -> Vec<(String, String)> {
    let mut files = vec![(INDEX.to_string(), index(project, spine))];
    files.extend(
        spine
            .iter()
            .map(|section| (format!("{}.md", section.path_full), page(section, spine))),
    );
    files
}

/// The way in: the book's name, and its top-level sections.
///
/// An `# H1` here, unlike in the single-file export, and for the reason that
/// one has none: this page is not part of the book's text, so it is not
/// standing in front of a part or a chapter that wants the same rung. It is the
/// cover.
fn index(project: &Project, spine: &[SpineEntry]) -> String {
    let mut out = front_matter(project);
    out.push_str(&format!("\n# {}\n", project.name.trim()));

    let roots = roots(spine);
    if roots.is_empty() {
        // A book with no sections, or none the export could keep. Said in
        // words, because a cover page with nothing under it reads as a file
        // that failed to write.
        out.push_str("\nThis book has no sections to export.\n");
        return out;
    }

    out.push_str("\n## Contents\n\n");
    for section in roots {
        out.push_str(&link(section));
    }
    out
}

/// One section: its own text, then the way down to its subsections.
fn page(section: &SpineEntry, spine: &[SpineEntry]) -> String {
    let mut out = section.body();
    out.push('\n');

    if !section.children.is_empty() {
        out.push_str("\n## Contents\n\n");
        for path in &section.children {
            if let Some(child) = entry(spine, path) {
                out.push_str(&link(child));
            }
        }
    }

    out
}

/// One line of a contents list.
fn link(section: &SpineEntry) -> String {
    format!(
        "- [{}]({}.md)\n",
        link_text(section.title.trim()),
        section.path_full
    )
}
