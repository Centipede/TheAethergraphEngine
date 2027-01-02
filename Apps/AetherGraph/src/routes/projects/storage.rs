use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::path::Path;
use axum::http::StatusCode;
use secrecy::Secret;
use crate::app_settings::OcrServerConfig;
use crate::ocr_poll::OcrServerStatus;
use crate::routes::projects::forms::{
    OcrServerData, PdfImportJobStatus, ScanJobStatus, SettingsResponse, SettingsUpdate,
};
use crate::routes::projects::models::{
    Page, PageDb, Project, ProjectListEntry, StructureDb, WorkStatus,
};
use crate::state::AppState;

pub fn is_valid_machine_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

pub fn create_project_on_disk(state: &AppState, name: &str, machine_name: &str) -> std::io::Result<()> {
    let project_dir = state.projects_dir.join(machine_name);
    fs::create_dir_all(project_dir.join("metadata"))?;
    fs::create_dir_all(project_dir.join("pages"))?;
    fs::create_dir_all(project_dir.join("sections"))?;

    let project = Project {
        name: name.to_string(),
        machine_name: machine_name.to_string(),
        abbrev: None,
        description: None,
        authors: vec![],
        published: None,
        ocr_language: None,
        flows: vec![],
        layouts: vec![],
        processing: None,
        editor_palette: crate::routes::projects::models::EditorPalette::default(),
        // Empty, not seeded: every tier falls back on
        // `LevelScheme::conventional` until the operator writes one down.
        levels: vec![],
    };

    let toml_str = toml::to_string(&project)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    fs::write(project_dir.join("metadata").join("project.toml"), toml_str)?;

    save_structure_db_atomic(&state.project_structuredb_path(machine_name), &StructureDb::default())
}

/// Path of a project's page database.
///
/// Mirrored by [`crate::state::AppState::project_pagesdb_path`]; this free
/// function exists for the code paths that hold only a `projects_dir`.
pub fn pagedb_path(projects_dir: &PathBuf, machine_name: &str) -> PathBuf {
    projects_dir
        .join(machine_name)
        .join("pages")
        .join("pagedata.json")
}

/// Path of a project's facts cache: what the last mapping sweep read out of
/// every page's hOCR.
///
/// `cache` is in the name on purpose. It sits beside the page database, which
/// is an authority, and nobody browsing `pages/` should have to work out which
/// of the two files they are allowed to delete.
pub fn factscache_path(projects_dir: &PathBuf, machine_name: &str) -> PathBuf {
    projects_dir
        .join(machine_name)
        .join("pages")
        .join("factscache.json")
}

/// Path of a project's structure database.
///
/// Mirrored by [`crate::state::AppState::project_structuredb_path`].
pub fn structuredb_path(projects_dir: &PathBuf, machine_name: &str) -> PathBuf {
    projects_dir
        .join(machine_name)
        .join("sections")
        .join("sectiondata.json")
}

/// Where a project keeps everything about its sections.
pub fn sections_dir(projects_dir: &PathBuf, machine_name: &str) -> PathBuf {
    projects_dir.join(machine_name).join("sections")
}

/// One derived mapping per section, named by `path_full`.
///
/// Named by `path_full` and not by an opaque id because the operator browses
/// this folder: `part1.ch7.json` is a filename they can read, and a section
/// that moves has its file renamed rather than orphaned under the old name.
pub fn mappings_dir(projects_dir: &PathBuf, machine_name: &str) -> PathBuf {
    sections_dir(projects_dir, machine_name).join("mappings")
}

/// One folder per compiled section, named by `path_full`.
pub fn compilations_dir(projects_dir: &PathBuf, machine_name: &str) -> PathBuf {
    sections_dir(projects_dir, machine_name).join("compilations")
}

/// Everything the Bindery has exported of one book.
///
/// Takes the exports directory rather than the projects directory, because an
/// export is not kept inside the book: see
/// [`crate::state::default_exports_dir`]. One folder per book, and inside it
/// one per format, so two exports of the same book never land on each other and
/// either can be deleted on its own.
pub fn exports_dir(exports_dir: &PathBuf, machine_name: &str) -> PathBuf {
    exports_dir.join(machine_name)
}

/// The scans themselves, as they were imported.
pub fn scans_dir(projects_dir: &PathBuf, machine_name: &str) -> PathBuf {
    projects_dir.join(machine_name).join("pages").join("scans")
}

/// One scan, by the file name `Page::scan` holds.
pub fn scan_path(projects_dir: &PathBuf, machine_name: &str, scan: &str) -> PathBuf {
    scans_dir(projects_dir, machine_name).join(scan)
}

pub fn load_page_db(path: &std::path::Path) -> PageDb {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_page_db(path: &std::path::Path, db: &PageDb) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(db)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    fs::write(path, json)
}

/// Read a project's structure database.
///
/// A missing file yields an empty database, which is the legitimate state of a
/// project whose structure has never been touched. Anything else -- an I/O
/// error, or JSON that will not parse -- is an error.
///
/// This is deliberately fallible. An earlier `load_structure_db` mapped a
/// parse failure to `StructureDb::default()`; now that the sync path writes
/// this file after every hOCR edit, reconciling-then-saving on a momentarily
/// unreadable file would have silently replaced the user's whole section tree
/// with an empty one.
pub fn try_load_structure_db(path: &std::path::Path) -> Result<StructureDb, String> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(StructureDb::default()),
        Err(e) => return Err(format!("could not read {}: {e}", path.display())),
    };
    serde_json::from_str(&raw).map_err(|e| format!("could not parse {}: {e}", path.display()))
}

/// Write the structure database so a crash cannot leave a half-written file.
///
/// Serialises to a sibling temporary file and renames it into place; `rename`
/// within a directory is atomic, so a reader sees either the old file or the new
/// one. Writing in place would be unsafe on this path, which runs after every
/// single hOCR edit.
pub fn save_structure_db_atomic(path: &std::path::Path, db: &StructureDb) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(db)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;

    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json)?;
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

#[allow(dead_code)]
pub fn add_page(db: &mut PageDb, scan: String, scan_width: u32, scan_height: u32, thumb: String, thumb_width: u32, thumb_height: u32, batch: u32, import_order: u32) {
    db.pages.push(Page { index: 0, name: String::new(), scan, scan_width, scan_height, thumb, thumb_width, thumb_height, batch, import_order, ..Page::default() });
}

#[allow(dead_code)]
pub fn remove_page(db: &mut PageDb, index: usize) {
    db.pages.retain(|p| p.index != index);
    reindex(db);
}

#[allow(dead_code)]
pub fn assign_name(db: &mut PageDb, index: usize, name: String) {
    if let Some(page) = db.pages.iter_mut().find(|p| p.index == index) {
        page.name = name;
    }
}

// Reassign consecutive indices from current Vec order. Call after any mutation.
pub fn reindex(db: &mut PageDb) {
    for (i, page) in db.pages.iter_mut().enumerate() {
        page.index = i;
    }
}

// Reset display order to the original import sequence, then reindex.
#[allow(dead_code)]
pub fn sort_by_import_order(db: &mut PageDb) {
    db.pages.sort_by(|a, b| a.import_order.cmp(&b.import_order).then_with(|| a.scan.cmp(&b.scan)));
    reindex(db);
}

pub fn check_service_status(state: &AppState) -> OcrServerStatus {
    state.ocr_status.read().unwrap().clone()
}

pub fn read_settings(state: &AppState) -> SettingsResponse {
    let secrets = state.secrets.read().unwrap();
    let settings = state.settings.read().unwrap();
    let ocr_status = state.ocr_status.read().unwrap();

    SettingsResponse {
        openai_api_key_set: secrets.openai_is_set(),
        perplexity_api_key_set: secrets.perplexity_is_set(),
        ocr_server_1: settings.ocr_server_1.as_ref().map(|s| OcrServerData { host: s.host.clone(), port: s.port }),
        ocr_server_2: settings.ocr_server_2.as_ref().map(|s| OcrServerData { host: s.host.clone(), port: s.port }),
        ocr_backend: settings.ocr_backend,
        ocr_local: settings.ocr_local.clone(),
        ocr_server_1_status: ocr_status.server_1.clone(),
        ocr_server_2_status: ocr_status.server_2.clone(),
        pdf: settings.pdf.clone(),
    }
}

pub fn write_settings(state: &AppState, payload: &SettingsUpdate) -> std::io::Result<()> {
    {
        let mut secrets = state.secrets.write().unwrap();

        if let Some(openai_api_key) = payload.openai_api_key.as_deref() {
            let openai_api_key = openai_api_key.trim();
            if !openai_api_key.is_empty() {
                secrets.openai_api_key = Some(Secret::new(openai_api_key.to_string()));
            }
        }

        if let Some(perplexity_api_key) = payload.perplexity_api_key.as_deref() {
            let perplexity_api_key = perplexity_api_key.trim();
            if !perplexity_api_key.is_empty() {
                secrets.perplexity_api_key = Some(Secret::new(perplexity_api_key.to_string()));
            }
        }

        crate::secrets::save(&secrets)?;
    }

    if let Some(ocr) = &payload.ocr {
        let mut settings = state.settings.write().unwrap();
        settings.ocr_server_1 = ocr.server_1.as_ref().map(|s| OcrServerConfig { host: s.host.clone(), port: s.port });
        settings.ocr_server_2 = ocr.server_2.as_ref().map(|s| OcrServerConfig { host: s.host.clone(), port: s.port });
        settings.ocr_backend = ocr.backend;
        settings.ocr_local = ocr.local.clone();
        crate::app_settings::save(&settings)?;
    }

    if let Some(pdf) = &payload.pdf {
        let mut settings = state.settings.write().unwrap();
        settings.pdf = pdf.clone();
        settings.pdf.default_dpi = settings
            .pdf
            .default_dpi
            .clamp(crate::pdf::MIN_DPI, crate::pdf::MAX_DPI);
        crate::app_settings::save(&settings)?;
    }

    Ok(())
}

pub fn read_projects(state: &AppState) -> Vec<Project> {
    let Ok(entries) = fs::read_dir(state.projects_dir.as_ref()) else {
        return vec![];
    };
    entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let toml_path = e.path().join("metadata").join("project.toml");
            let contents = fs::read_to_string(toml_path).ok()?;
            toml::from_str(&contents).ok()
        })
        .collect()
}

/// Every project, as the start screen lists them.
///
/// Sorted by name, case-folded, with the machine name breaking a tie:
/// `read_projects` yields `fs::read_dir` order, which is arbitrary and shuffles
/// between runs, so an unsorted list reorders itself under the user for no
/// reason they can see. The UI can sort it another way, but the order it
/// arrives in is already an order.
pub fn read_project_entries(state: &AppState) -> Vec<ProjectListEntry> {
    let mut entries: Vec<ProjectListEntry> = read_projects(state)
        .into_iter()
        .map(|project| ProjectListEntry {
            page_count: count_pages(&state.projects_dir, &project.machine_name),
            open_work_items: count_open_work_items(&state.projects_dir, &project.machine_name),
            name: project.name,
            machine_name: project.machine_name,
            abbrev: project.abbrev,
            description: project.description,
        })
        .collect();

    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.machine_name.cmp(&b.machine_name))
    });
    entries
}

/// Pages in a project, without keeping its page database around.
///
/// A missing file means a book nobody has ingested yet: zero pages. A file that
/// will not parse means the count is unknown -- see
/// [`ProjectListEntry::page_count`]. This is why it does not go through
/// [`load_page_db`], which folds both cases into an empty database.
fn count_pages(projects_dir: &PathBuf, machine_name: &str) -> Option<usize> {
    let path = pagedb_path(projects_dir, machine_name);
    match fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str::<PageDb>(&raw)
            .ok()
            .map(|db| db.pages.len()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(0),
        Err(_) => None,
    }
}

/// Work items still open on a project.
///
/// No lock: a save is a rename, so a reader sees one whole file or the other,
/// and a count that is a moment stale is harmless on a list page.
fn count_open_work_items(projects_dir: &Path, machine_name: &str) -> Option<usize> {
    let path = crate::routes::projects::worknotes::worknotes_path(projects_dir, machine_name);
    crate::routes::projects::worknotes::try_load(&path)
        .ok()
        .map(|notes| {
            notes
                .items
                .iter()
                .filter(|item| item.status == WorkStatus::Open)
                .count()
        })
}

pub fn read_project(projects_dir: &PathBuf, machine_name: &str) -> Result<Project, StatusCode> {
    let toml_path = projects_dir
        .join(&machine_name)
        .join("metadata")
        .join("project.toml");
    let Ok(contents) = fs::read_to_string(&toml_path) else {
        return Err(StatusCode::NOT_FOUND);
    };
    let Ok(project) = toml::from_str::<Project>(&contents) else {
        return Err(StatusCode::INTERNAL_SERVER_ERROR);
    };

    Ok(project)
}

pub fn write_project(projects_dir: &PathBuf, machine_name: &str, project: &Project) -> Result<(), StatusCode> {
    let toml_path = projects_dir
        .join(&machine_name)
        .join("metadata")
        .join("project.toml");

    fs::create_dir_all(toml_path.parent().unwrap())
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let toml_str = toml::to_string(&project)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    fs::write(&toml_path, toml_str)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub fn hocr_active_path(projects_dir: &PathBuf, machine_name: &str, stem: &str) -> Option<PathBuf> {
    let edited = hocr_edited_path(projects_dir, machine_name, stem);
    if edited.exists() { return Some(edited); }
    let original = hocr_original_path(projects_dir, machine_name, stem);
    if original.exists() { return Some(original); }
    None
}

pub fn list_scanned(projects_dir: &PathBuf, machine_name: &str, pages: &[crate::routes::projects::models::Page]) -> Vec<String> {
    pages.iter()
        .filter(|p| hocr_original_path(projects_dir, machine_name, &p.scan).exists())
        .map(|p| p.scan.clone())
        .collect()
}

fn hocr_dir(projects_dir: &PathBuf, machine_name: &str, scan: &str) -> PathBuf {
    let stem = Path::new(scan).file_stem()
        .and_then(|s| s.to_str()).unwrap_or(scan);
    projects_dir.join(machine_name).join("pages").join("hocr").join(stem)
}

pub fn hocr_original_path(projects_dir: &PathBuf, machine_name: &str, scan: &str) -> PathBuf {
    hocr_dir(projects_dir, machine_name, scan).join("original.html")
}

pub fn hocr_edited_path(projects_dir: &PathBuf, machine_name: &str, scan: &str) -> PathBuf {
    hocr_dir(projects_dir, machine_name, scan).join("edited.html")
}

pub fn save_hocr_original(projects_dir: &PathBuf, machine_name: &str, scan: &str, hocr: &str) -> std::io::Result<()> {
    let dir = hocr_dir(projects_dir, machine_name, scan);
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("original.html"), hocr)
}

pub fn save_hocr_edited(projects_dir: &PathBuf, machine_name: &str, scan: &str, hocr: &str) -> std::io::Result<()> {
    let dir = hocr_dir(projects_dir, machine_name, scan);
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("edited.html"), hocr)
}

/// Whether a page has been edited away from what OCR produced.
///
/// True when the page's `edited.html` exists and differs from its `original.html`.
/// Both files are on disk: there is no pending or in-memory state anywhere in
/// AetherGraph, and this says nothing about anything being unwritten. It answers
/// "has somebody worked on this page", which is why a forced rescan consults it
/// before overwriting the original.
///
/// An edited file byte-identical to the original counts as no edits, so restoring a
/// page from its original clears the flag without deleting anything.
pub fn has_edits(projects_dir: &PathBuf, machine_name: &str, scan: &str) -> bool {
    let edited = hocr_edited_path(projects_dir, machine_name, scan);
    let original = hocr_original_path(projects_dir, machine_name, scan);
    match (fs::read_to_string(&edited), fs::read_to_string(&original)) {
        (Ok(e), Ok(o)) => e != o,
        _ => false,
    }
}

pub fn job_status_path(projects_dir: &Path, machine_name: &str) -> PathBuf {
    projects_dir.join(machine_name).join("metadata").join("job-ocr-scan.json")
}

pub fn save_job_status(projects_dir: &Path, machine_name: &str, status: &ScanJobStatus) -> std::io::Result<()> {
    let path = job_status_path(projects_dir, machine_name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(status)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    fs::write(path, json)
}

pub fn load_job_status(projects_dir: &Path, machine_name: &str) -> Option<ScanJobStatus> {
    let path = job_status_path(projects_dir, machine_name);
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

/// Status of the "take the text from the PDF" job.
///
/// A file of its own rather than a flag inside the OCR status, so a user who
/// ran both can still see what each one did; the two jobs cannot run at the
/// same time, but their histories are independent.
pub fn pdf_text_job_status_path(projects_dir: &Path, machine_name: &str) -> PathBuf {
    projects_dir.join(machine_name).join("metadata").join("job-pdf-text.json")
}

pub fn save_pdf_text_job_status(
    projects_dir: &Path,
    machine_name: &str,
    status: &ScanJobStatus,
) -> std::io::Result<()> {
    let path = pdf_text_job_status_path(projects_dir, machine_name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(status)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    fs::write(path, json)
}

pub fn load_pdf_text_job_status(projects_dir: &Path, machine_name: &str) -> Option<ScanJobStatus> {
    let path = pdf_text_job_status_path(projects_dir, machine_name);
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}
// ── PDF ingestion ────────────────────────────────────────────────────────

/// Where source PDFs are kept.
///
/// The source is retained after import so a book can be re-rendered at a
/// different DPI without re-uploading, and so the later text-layer work has
/// something to read.
pub fn pdf_sources_dir(projects_dir: &Path, machine_name: &str) -> PathBuf {
    projects_dir.join(machine_name).join("pages").join("sources")
}

/// Full path of one source PDF. `name` must already be sanitised.
pub fn pdf_source_path(projects_dir: &Path, machine_name: &str, name: &str) -> PathBuf {
    pdf_sources_dir(projects_dir, machine_name).join(name)
}

/// Source PDFs currently held by a project, sorted by name.
pub fn list_pdf_sources(projects_dir: &Path, machine_name: &str) -> Vec<String> {
    let dir = pdf_sources_dir(projects_dir, machine_name);
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.to_ascii_lowercase().ends_with(".pdf"))
        .collect();
    out.sort();
    out
}

pub fn pdf_job_status_path(projects_dir: &Path, machine_name: &str) -> PathBuf {
    projects_dir
        .join(machine_name)
        .join("metadata")
        .join("job-pdf-import.json")
}

pub fn save_pdf_job_status(
    projects_dir: &Path,
    machine_name: &str,
    status: &PdfImportJobStatus,
) -> std::io::Result<()> {
    let path = pdf_job_status_path(projects_dir, machine_name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(status)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    fs::write(path, json)
}

pub fn load_pdf_job_status(
    projects_dir: &Path,
    machine_name: &str,
) -> Option<PdfImportJobStatus> {
    let path = pdf_job_status_path(projects_dir, machine_name);
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

/// Stems of every scan the project already holds, for collision checks.
///
/// Read from `pagedata.json` *and* from the scans directory: a file on disk
/// that no page references would still collide, because the thumbnail and the
/// `pages/hocr/<stem>/` directory are keyed by stem alone.
pub fn existing_scan_stems(projects_dir: &Path, machine_name: &str, db: &PageDb) -> HashSet<String> {
    fn stem_of(name: &str) -> String {
        Path::new(name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(name)
            .to_string()
    }

    let mut out: HashSet<String> = db.pages.iter().map(|p| stem_of(&p.scan)).collect();

    let scans_dir = projects_dir.join(machine_name).join("pages").join("scans");
    if let Ok(entries) = fs::read_dir(scans_dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            if let Some(name) = entry.file_name().to_str() {
                out.insert(stem_of(name));
            }
        }
    }

    out
}

#[cfg(test)]
mod tests;
