//! A compiled section, rendered as Markdown.
//!
//! Pure: it writes no file and opens no page. What it needs that a section
//! cannot tell it is the book's ladder of heading kinds, which is a fact about
//! the whole book -- see [`section_map::heading_kinds`].
//!
//! [`section_map::heading_kinds`]: crate::routes::projects::section_map::heading_kinds

use crate::hocr_parser::HocrBlockKind;
use crate::routes::projects::section_compile::{CompiledSection, ImageSource};
use crate::routes::projects::section_map::{heading_rank, ContentKind};

/// Where the crops sit, relative to the markdown file beside them.
pub const IMAGES_DIR: &str = "images";

/// Markdown has six heading levels and a book may use more rungs than that.
const DEEPEST: usize = 6;

/// The markdown level a heading kind gets **in this book**.
///
/// `ladder` is the kinds the book actually uses, shallowest first, so the top
/// kind present gets `#` whatever it is called: a book of chapters and sections
/// with no parts opens on `# Chapter`, not on `## Chapter`. A kind not in the
/// ladder -- a heading in a book we did not scan -- falls back to its own rank,
/// which keeps the order right even when the scan missed it.
pub fn level_of(kind: HocrBlockKind, ladder: &[HocrBlockKind]) -> usize {
    let level = match ladder.iter().position(|k| *k == kind) {
        Some(index) => index + 1,
        None => heading_rank(kind).map(|rank| rank + 1).unwrap_or(1),
    };
    level.min(DEEPEST)
}

/// One section as Markdown, ready to write.
pub fn render(section: &CompiledSection, ladder: &[HocrBlockKind]) -> String {
    let mut parts: Vec<String> = Vec::new();

    for block in &section.blocks {
        match block.kind {
            ContentKind::Heading => {
                let hashes = "#".repeat(level_of(block.hocr_kind, ladder));
                parts.push(format!("{hashes} {}", block.text.trim()));
            }
            ContentKind::Image => {
                for source in &block.image_sources {
                    parts.push(format!(
                        "![{}]({IMAGES_DIR}/{})",
                        source.block_id,
                        image_name(&source.page, &source.block_id)
                    ));
                }
                // An image block that carries a caption keeps it below the
                // picture, which is where it was printed.
                if !block.text.trim().is_empty() {
                    parts.push(block.text.trim().to_string());
                }
            }
            _ => {
                let text = block.text.trim();
                if !text.is_empty() {
                    parts.push(text.to_string());
                }
            }
        }
    }

    let mut out = parts.join("\n\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// The file name a crop is written under, and the one the markdown cites.
///
/// Page names and block ids come from the book and from Tesseract, so anything
/// that is not plainly a file name becomes an underscore rather than a
/// surprise on disk.
pub fn image_name(page: &str, block_id: &str) -> String {
    let safe = |text: &str| -> String {
        text.chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect()
    };
    format!("{}-{}.jpg", safe(page), safe(block_id))
}

/// Every picture a section needs, in the order the markdown names them.
pub fn image_sources(section: &CompiledSection) -> Vec<&ImageSource> {
    section
        .blocks
        .iter()
        .filter(|block| block.kind == ContentKind::Image)
        .flat_map(|block| block.image_sources.iter())
        .collect()
}
