use crate::app_settings::AppSettings;
use crate::ocr_poll::OcrServerStatus;
use crate::secrets::AppSecrets;
use minijinja::{Environment, Value};
use minijinja_autoreload::AutoReloader;
use rust_embed::RustEmbed;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
    time::SystemTime,
};
use tokio::task::AbortHandle;

#[derive(RustEmbed)]
#[folder = "templates/"]
#[allow(dead_code)]
struct EmbeddedTemplates;

/// Where an agent says it is working, so the UI can follow along and show that
/// the AI is driving.
///
/// In-memory only and never persisted: it describes a live session, not the book.
#[derive(Clone, Debug)]
pub struct AgentFocus {
    pub machine_name: String,
    /// Scan stem, e.g. `prolog-5` — never the printed page name.
    pub stem: String,
    /// A folio mode: assist, crop, hint, recognise, edit or bridge.
    pub mode: String,
    /// Bumped on every set so the UI can tell "moved again" from "unchanged".
    pub seq: u64,
    pub updated_at: SystemTime,
}

/// Where exports go when `EXPORTS_DIR` says nothing: `exports/` beside
/// `projects/`.
///
/// Beside rather than inside, because an export is not part of a book. It is
/// made to be handed to something else -- a reader, a static site, a publisher
/// -- and a folder the operator can hand over whole is worth more than one
/// buried in the project it came from. `./projects` has `.` for a parent, which
/// is a real directory and gives `./exports`; only a path with no parent at all
/// falls back.
pub fn default_exports_dir(projects_dir: &std::path::Path) -> PathBuf {
    match projects_dir.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join("exports"),
        _ => PathBuf::from("./exports"),
    }
}

#[derive(Clone)]
pub struct AppState {
    pub projects_dir: Arc<PathBuf>,
    /// Where the Bindery writes, from `EXPORTS_DIR` or
    /// [`default_exports_dir`].
    ///
    /// Its own field rather than derived at the point of use: an export is
    /// written outside every project, and a reader that had to work out where
    /// from `projects_dir` would be the second place that decision lived.
    pub exports_dir: Arc<PathBuf>,
    pub templates: Arc<AutoReloader>,
    pub secrets: Arc<RwLock<AppSecrets>>,
    pub settings: Arc<RwLock<AppSettings>>,
    pub ocr_status: Arc<RwLock<OcrServerStatus>>,
    pub active_jobs: Arc<RwLock<HashMap<String, AbortHandle>>>,
    pub agent_focus: Arc<RwLock<Option<AgentFocus>>>,
    /// Serialises every read-modify-write of a project's `worknotes.json`.
    ///
    /// Axum serialises nothing: two overlapping writes -- the user ticking a
    /// note while an agent files ten items -- would both read the file, both
    /// mutate their own copy, and the second rename would discard the first's
    /// work. The atomic rename prevents a torn file, not a lost item.
    ///
    /// One lock for every project, because the whole critical section is a
    /// small synchronous read, edit and rename, and the MCP tools share this
    /// state with the REST handlers, so one lock covers both callers. A
    /// `std::sync::Mutex` rather than Tokio's: nothing inside the section
    /// awaits, so it cannot block the runtime, and it needs no async machinery.
    /// See `routes::projects::worknotes::with_worknotes`, the only place it is
    /// taken.
    pub worknotes_lock: Arc<Mutex<()>>,
}

impl AppState {
    #[allow(dead_code)]
    pub fn projects_dir(&self) -> PathBuf {
        self.projects_dir.as_ref().clone()
    }

    #[allow(dead_code)]
    pub fn projects_toml_path(&self, machine_name: &str) -> PathBuf {
        self.projects_dir
            .join(machine_name)
            .join("metadata")
            .join("project.toml")
    }

    pub fn project_pagesdb_path(&self, machine_name: &str) -> PathBuf {
        crate::routes::projects::storage::pagedb_path(&self.projects_dir, machine_name)
    }

    pub fn project_structuredb_path(&self, machine_name: &str) -> PathBuf {
        crate::routes::projects::storage::structuredb_path(&self.projects_dir, machine_name)
    }

    pub fn project_worknotes_path(&self, machine_name: &str) -> PathBuf {
        crate::routes::projects::worknotes::worknotes_path(&self.projects_dir, machine_name)
    }
}

fn date_filter(value: Value, format: &str) -> Result<String, minijinja::Error> {
    let input = value.to_string();

    let input_format = time::macros::format_description!("[year]-[month]-[day]");
    let date = time::Date::parse(&input, input_format).map_err(|err| {
        minijinja::Error::new(
            minijinja::ErrorKind::InvalidOperation,
            format!("failed to parse date '{input}': {err}"),
        )
    })?;

    let output_format = match format {
        "Y-m-d" => time::macros::format_description!("[year]-[month]-[day]"),
        _ => {
            return Err(minijinja::Error::new(
                minijinja::ErrorKind::InvalidOperation,
                format!("unsupported date format '{format}'"),
            ));
        }
    };

    date.format(output_format).map_err(|err| {
        minijinja::Error::new(
            minijinja::ErrorKind::InvalidOperation,
            format!("failed to format date: {err}"),
        )
    })
}

#[cfg(debug_assertions)]
fn build_template_reloader() -> AutoReloader {
    AutoReloader::new(|notifier| {
        let mut env = Environment::new();
        notifier.watch_path("templates", true);
        env.set_loader(minijinja::path_loader("templates"));
        env.add_filter("date", date_filter);
        Ok(env)
    })
}

#[cfg(not(debug_assertions))]
fn build_template_reloader() -> AutoReloader {
    AutoReloader::new(|_notifier| {
        let mut env = Environment::new();

        for path in EmbeddedTemplates::iter() {
            let path = path.to_string();

            if !path.ends_with(".html") {
                continue;
            }

            let file = EmbeddedTemplates::get(&path).ok_or_else(|| {
                minijinja::Error::new(
                    minijinja::ErrorKind::TemplateNotFound,
                    format!("embedded template not found: {path}"),
                )
            })?;

            let source = std::str::from_utf8(file.data.as_ref()).map_err(|err| {
                minijinja::Error::new(
                    minijinja::ErrorKind::InvalidOperation,
                    format!("embedded template is not valid UTF-8: {path}: {err}"),
                )
            })?;

            env.add_template_owned(path, source.to_owned())?;
        }

        env.add_filter("date", date_filter);
        Ok(env)
    })
}

impl AppState {
    pub fn from_env() -> Self {
        let projects_dir = std::env::var("PROJECTS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("./projects"));
        let exports_dir = std::env::var("EXPORTS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| default_exports_dir(&projects_dir));

        let reloader = build_template_reloader();

        let settings = Arc::new(RwLock::new(crate::app_settings::load()));
        let ocr_status = Arc::new(RwLock::new(OcrServerStatus::default()));
        crate::ocr_poll::spawn_poller(Arc::clone(&settings), Arc::clone(&ocr_status));

        Self {
            projects_dir: Arc::new(projects_dir),
            exports_dir: Arc::new(exports_dir),
            templates: Arc::new(reloader),
            secrets: Arc::new(RwLock::new(crate::secrets::load())),
            settings,
            ocr_status,
            active_jobs: Arc::new(RwLock::new(HashMap::new())),
            agent_focus: Arc::new(RwLock::new(None)),
            worknotes_lock: Arc::new(Mutex::new(())),
        }
    }

    /// State over a scratch projects directory, for tests.
    ///
    /// Not `from_env`: that reads the developer's own settings and secrets and spawns the
    /// OCR poller, so a test using it would depend on the machine it runs on and need a
    /// Tokio runtime to construct state it never asks a question of.
    #[cfg(test)]
    pub fn for_tests(projects_dir: PathBuf) -> Self {
        let exports_dir = default_exports_dir(&projects_dir);
        Self {
            projects_dir: Arc::new(projects_dir),
            exports_dir: Arc::new(exports_dir),
            templates: Arc::new(build_template_reloader()),
            secrets: Arc::new(RwLock::new(AppSecrets::default())),
            settings: Arc::new(RwLock::new(AppSettings::default())),
            ocr_status: Arc::new(RwLock::new(OcrServerStatus::default())),
            active_jobs: Arc::new(RwLock::new(HashMap::new())),
            agent_focus: Arc::new(RwLock::new(None)),
            worknotes_lock: Arc::new(Mutex::new(())),
        }
    }
}
