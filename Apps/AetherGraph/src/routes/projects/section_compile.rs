//! A section read back as text, for Compile mode to show.
//!
//! Not the compiler. Nothing here writes `compilations/`, chooses a format or
//! settles a single editorial question; it reads the mapping that
//! [`section_map`](super::section_map) derived and the pages it cites, and puts
//! the words back in the order the mapping says they run.
//!
//! Which makes it the first screen on which the mapping can be checked at all.
//! A content block that cites two pages comes out as one paragraph here, so a
//! bridge that joined the wrong pair, a heading that swallowed the section
//! below it or a track filed under the wrong chapter is visible as prose rather
//! than as a list of block ids. The `page · block_id` runs stay beside the text
//! for exactly that reason: the point is to see which blocks made the paragraph.
//!
//! # What it reads
//!
//! `sections/mappings/<path_full>.json`, and then only the pages that mapping
//! names. A chapter of twelve pages costs twelve parses whatever the length of
//! the book, which is why this does not go through the facts cache: the cache
//! holds ids, kinds and verdicts, and text is the one thing it leaves out.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use serde::Serialize;

use crate::hocr_parser::{HocrBbox, HocrBlockKind, HocrLine, HocrPage, ParserConfig};
use crate::routes::projects::section_map::{self, BlockRun, ContentKind, SectionMapping};
use crate::routes::projects::storage;

pub mod lines;
pub mod markdown;

/// One section's mapping, as the tree beside Compile mode lists it.
///
/// Read from the mapping file alone: no page is opened to build this, so a
/// book's whole list costs one small read per section.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct MappingSummary {
    pub path_full: String,
    /// Logical blocks: paragraphs after joining, not hOCR blocks.
    pub content_blocks: usize,
    /// The pages this section draws on, in the order it reads them.
    pub pages: Vec<String>,
}

/// One run of hOCR blocks, with the text they hold.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct CompiledRun {
    pub page: String,
    pub textblocks: Vec<String>,
    /// Block ids the mapping names that the page no longer holds.
    ///
    /// Reported rather than passed over. It means the mapping is behind the
    /// page -- a sweep that has not run, or one that failed -- and the screen
    /// showing the text is the right place to find that out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

/// Where an image block's picture is cut from.
///
/// Out of the JSON (`serde(skip)` on the field that holds it): the screen draws
/// no pictures yet and a bbox on every block would be noise. The compiler is
/// what wants it, and it wants it without parsing the pages a second time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageSource {
    pub page: String,
    pub block_id: String,
    pub bbox: HocrBbox,
}

/// One logical block: a paragraph, a heading, an image.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct CompiledBlock {
    #[serde(rename = "type")]
    pub kind: ContentKind,
    /// What the hOCR calls it, where [`CompiledBlock::kind`] collapses every
    /// heading into one. The markdown renderer needs the difference: a book's
    /// own ladder of heading kinds decides which gets a single `#`.
    pub hocr_kind: HocrBlockKind,
    /// Where the text came from, one entry per page, in reading order.
    pub runs: Vec<CompiledRun>,
    /// The words, joined across every block in the run and across the page
    /// turn. Empty for an image, which carries no text to join.
    pub text: String,
    /// The pictures this block is, if it is an image block.
    #[serde(skip)]
    pub image_sources: Vec<ImageSource>,
}

/// A section as it would read, with everything it was read from.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct CompiledSection {
    pub book_mn: String,
    pub path_full: String,
    pub blocks: Vec<CompiledBlock>,
    /// The pages the section draws on, in the order it reads them.
    pub pages: Vec<String>,
    /// Pages the mapping names that the book has no hOCR for, if any.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unreadable_pages: Vec<String>,
}

/// Every mapping the book holds, in the order the files sort.
///
/// Sorted by name rather than by reading order, because that is what the
/// directory gives and a caller that wants reading order already has the tree.
pub fn summaries(projects_dir: &PathBuf, machine_name: &str) -> Vec<MappingSummary> {
    let dir = storage::mappings_dir(projects_dir, machine_name);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };

    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "json") {
                path.file_stem()
                    .and_then(|stem| stem.to_str())
                    .map(str::to_string)
            } else {
                None
            }
        })
        .collect();
    names.sort();

    names
        .iter()
        .filter_map(|name| read_mapping(projects_dir, machine_name, name).ok().flatten())
        .map(|mapping| MappingSummary {
            path_full: mapping.path_full,
            content_blocks: mapping.content_blocks.len(),
            pages: pages_of(&mapping.content_blocks.iter().flat_map(|b| b.blocks.clone()).collect::<Vec<_>>()),
        })
        .collect()
}

/// One section, read back as text.
///
/// `None` where the section has no mapping: either nothing has derived one yet,
/// or the section holds no content. Both are ordinary states and neither is an
/// error, so the caller reports an empty section rather than a failure.
pub fn compile(
    projects_dir: &PathBuf,
    machine_name: &str,
    path_full: &str,
) -> Result<Option<CompiledSection>, String> {
    let Some(mapping) = read_mapping(projects_dir, machine_name, path_full)? else {
        return Ok(None);
    };

    let page_db = storage::load_page_db(&storage::pagedb_path(projects_dir, machine_name));
    let stems: HashMap<String, String> = section_map::ordered_pages(&page_db)
        .into_iter()
        .collect();

    // Each page is parsed once, however many content blocks reach into it.
    let mut parsed: HashMap<String, Option<HocrPage>> = HashMap::new();
    let mut unreadable: BTreeSet<String> = BTreeSet::new();
    let mut blocks = Vec::new();

    for content in &mapping.content_blocks {
        let mut runs = Vec::new();
        // Every line of every hOCR block that carries this logical block, in
        // one array, the page turn included. Which typographical block a line
        // came from is a layout fact with no say in the prose, so the join runs
        // down the array and has no seam to special-case.
        let mut lines: Vec<HocrLine> = Vec::new();
        let mut hocr_kind: Option<HocrBlockKind> = None;
        let mut sources: Vec<ImageSource> = Vec::new();

        for run in &content.blocks {
            let page = parsed
                .entry(run.page.clone())
                .or_insert_with(|| read_page(projects_dir, machine_name, stems.get(&run.page)));
            let Some(page) = page.as_ref() else {
                unreadable.insert(run.page.clone());
                runs.push(CompiledRun {
                    page: run.page.clone(),
                    textblocks: run.textblocks.clone(),
                    missing: run.textblocks.clone(),
                });
                continue;
            };

            let mut missing = Vec::new();
            for id in &run.textblocks {
                match block_on_page(page, id) {
                    Some(block) => {
                        lines.extend(block.lines.iter().cloned());
                        hocr_kind.get_or_insert(block.kind);
                        if content.kind == ContentKind::Image {
                            sources.push(ImageSource {
                                page: run.page.clone(),
                                block_id: id.clone(),
                                bbox: block.bbox,
                            });
                        }
                    }
                    None => missing.push(id.clone()),
                }
            }
            runs.push(CompiledRun {
                page: run.page.clone(),
                textblocks: run.textblocks.clone(),
                missing,
            });
        }

        blocks.push(CompiledBlock {
            kind: content.kind,
            hocr_kind: hocr_kind.unwrap_or(HocrBlockKind::Paragraph),
            runs,
            text: lines::join_lines(&lines),
            image_sources: sources,
        });
    }

    let pages = pages_of(
        &mapping
            .content_blocks
            .iter()
            .flat_map(|b| b.blocks.clone())
            .collect::<Vec<_>>(),
    );

    Ok(Some(CompiledSection {
        book_mn: mapping.book_mn,
        path_full: mapping.path_full,
        blocks,
        pages,
        unreadable_pages: unreadable.into_iter().collect(),
    }))
}

/// What one compile wrote.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct CompileReport {
    pub path_full: String,
    /// The markdown itself, so the screen can show what it just wrote without
    /// reading the file back.
    pub markdown: String,
    /// Where it went, from the project folder down -- a path to tell the
    /// operator, not one to open.
    pub written_to: String,
    pub blocks: usize,
    pub images_written: usize,
    /// Pictures the compile could not cut, each with the reason.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub image_problems: Vec<String>,
    /// Pages the mapping names that the book has no hOCR for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unreadable_pages: Vec<String>,
}

/// Compile one section to `compilations/<path_full>/section.md`, pictures and
/// all.
///
/// The first format, and the first thing in the system that writes
/// `compilations/`. `None` where the section has no mapping, which is the same
/// ordinary state [`compile`] reports.
///
/// The folder is rebuilt rather than merged: everything in it is derived from
/// the mapping and the pages, so an image dropped from the section in the
/// meantime should not survive in it.
pub fn compile_markdown(
    projects_dir: &PathBuf,
    machine_name: &str,
    path_full: &str,
) -> Result<Option<CompileReport>, String> {
    let Some(section) = compile(projects_dir, machine_name, path_full)? else {
        return Ok(None);
    };

    let ladder = section_map::heading_kinds(projects_dir, machine_name);
    let markdown = markdown::render(&section, &ladder);

    let dir = storage::compilations_dir(projects_dir, machine_name).join(path_full);
    let images_dir = dir.join(markdown::IMAGES_DIR);
    let _ = std::fs::remove_dir_all(&images_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;

    let file = dir.join("section.md");
    std::fs::write(&file, &markdown).map_err(|e| format!("{}: {e}", file.display()))?;

    let page_db = storage::load_page_db(&storage::pagedb_path(projects_dir, machine_name));
    let scans: HashMap<&str, &str> = page_db
        .pages
        .iter()
        .map(|page| (page.name.as_str(), page.scan.as_str()))
        .collect();

    let mut images_written = 0;
    let mut image_problems = Vec::new();
    for source in markdown::image_sources(&section) {
        let Some(scan) = scans.get(source.page.as_str()) else {
            image_problems.push(format!(
                "{}: page '{}' has no scan on file",
                source.block_id, source.page
            ));
            continue;
        };
        let dest = images_dir.join(markdown::image_name(&source.page, &source.block_id));
        match crate::routes::projects::images::crop_to_jpeg(
            &storage::scan_path(projects_dir, machine_name, scan),
            source.bbox.0,
            IMAGE_MARGIN,
            &dest,
        ) {
            Ok(_) => images_written += 1,
            // The text is written either way: a section that compiles without
            // one of its pictures is worth having, and worth saying so about.
            Err(problem) => image_problems.push(format!("{}: {problem}", source.block_id)),
        }
    }

    Ok(Some(CompileReport {
        path_full: section.path_full,
        markdown,
        written_to: format!("sections/compilations/{path_full}/section.md"),
        blocks: section.blocks.len(),
        images_written,
        image_problems,
        unreadable_pages: section.unreadable_pages,
    }))
}

/// Air around an image block's bbox, as a fraction of its own size.
const IMAGE_MARGIN: f32 = 0.02;

/// The pages a list of runs names, each once, in the order they are first read.
fn pages_of(runs: &[BlockRun]) -> Vec<String> {
    let mut pages: Vec<String> = Vec::new();
    for run in runs {
        if !pages.iter().any(|page| page == &run.page) {
            pages.push(run.page.clone());
        }
    }
    pages
}

/// Read one mapping file.
///
/// A `path_full` that is not shaped like one is refused before it reaches the
/// filesystem: this value names a file, and it arrives from a request.
fn read_mapping(
    projects_dir: &PathBuf,
    machine_name: &str,
    path_full: &str,
) -> Result<Option<SectionMapping>, String> {
    if !section_map::is_path_full_shaped(path_full) {
        return Err(format!("'{path_full}' is not shaped like a section path"));
    }
    let path = storage::mappings_dir(projects_dir, machine_name).join(format!("{path_full}.json"));
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("could not read {}: {e}", path.display())),
    };
    serde_json::from_str(&raw)
        .map(Some)
        .map_err(|e| format!("could not parse {}: {e}", path.display()))
}

fn read_page(
    projects_dir: &PathBuf,
    machine_name: &str,
    stem: Option<&String>,
) -> Option<HocrPage> {
    let stem = stem?;
    let path = storage::hocr_active_path(projects_dir, machine_name, stem)?;
    let html = std::fs::read_to_string(&path).ok()?;
    crate::hocr_parser::parse(&html, ParserConfig::default())
}

/// One block, by id, wherever on the page it sits.
fn block_on_page<'a>(page: &'a HocrPage, id: &str) -> Option<&'a crate::hocr_parser::HocrBlock> {
    page.careas
        .iter()
        .flat_map(|carea| carea.blocks.iter())
        .find(|block| block.id == id)
}

#[cfg(test)]
mod lines_tests;
#[cfg(test)]
mod markdown_tests;
#[cfg(test)]
mod tests;
