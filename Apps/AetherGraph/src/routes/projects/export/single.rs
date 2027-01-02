//! The whole book as one Markdown file.
//!
//! The simple one of the two, and deliberately so: the sections are already
//! Markdown and already carry their heading at the right level, so a book is
//! its sections in reading order with a blank line between them. Nothing here
//! rewrites a heading, renumbers anything or touches an image link -- a crop
//! cited as `images/13-par_11.jpg` is still beside the file under that name,
//! because [`export::copy_pictures`] gathers every section's pictures into one
//! folder.
//!
//! [`export::copy_pictures`]: super

use crate::routes::projects::export::{front_matter, SpineEntry};
use crate::routes::projects::models::Project;

/// The book, front matter and all.
pub fn render(project: &Project, spine: &[SpineEntry]) -> String {
    let mut out = front_matter(project);

    for entry in spine {
        out.push('\n');
        out.push_str(&entry.body());
        out.push('\n');
    }

    out
}
