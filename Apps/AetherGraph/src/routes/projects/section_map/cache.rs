//! The facts a rebuild would otherwise read out of every HTML file in the book.
//!
//! A rebuild is whole-book and has to stay that way: a section's stream is cut
//! from the book's, so a heading appearing on page 12 changes what every later
//! page belongs to. But the build itself is pure and works on [`PageFacts`] --
//! ids, kinds, tracks and break verdicts. It is the *reading* of four hundred
//! HTML files to recover those facts that costs, and facts change one page at a
//! time.
//!
//! So they are kept: `pages/factscache.json`, beside the page database. **A
//! cache file carries `cache` in its name**, so that nobody browsing `pages/`
//! has to work out whether deleting it loses anything.
//!
//! # A cache in the full sense
//!
//! Nothing here is an authority. Every entry is what some page said, and the
//! page is still the only thing that says it:
//!
//! - Missing, corrupt, half-written or written by a build whose shape has since
//!   changed: a miss, never a failure. The pass parses and writes a new one.
//! - Deleting it at any moment is safe, and costs one sweep.
//! - Staleness is decided by the file, not by who called. A rescan, a PDF
//!   import, auto-flow and somebody editing `edited.html` in a text editor all
//!   write hOCR, and none of them will remember to tell a cache. What they
//!   cannot avoid is moving the file's mtime or its length.
//!
//! # Keyed by stem, stamped by file
//!
//! Entries are keyed by scan stem rather than page name: renaming a page does
//! not change a byte of its hOCR, and the page name is applied from the page
//! database when the facts are read back.
//!
//! The stamp names which of `edited.html` and `original.html` the facts came
//! from, because restoring an original deletes the edited file and makes a file
//! active again whose mtime and length are both older than the entry's.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::routes::projects::section_map::CareaFact;
use crate::routes::projects::storage;

/// The shape this build writes and will read back. A cache carrying any other
/// number is discarded unread: it is derived data, and re-deriving it costs one
/// sweep, where migrating it would cost a migration for every future change.
const VERSION: u32 = 1;

/// What the file an entry was taken from looked like when it was taken.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    /// `edited` or `original` -- which of the two was the page's active hOCR.
    pub file: String,
    /// Milliseconds since the epoch. Milliseconds because that is what every
    /// filesystem this runs on resolves, and a whole second is long enough for
    /// two writes to share one. `u64` and not `u128`: serde reads a flattened
    /// field through an intermediate value that has no 128-bit integer in it,
    /// so a `u128` here serialises and then refuses to come back -- a cache
    /// that silently never hit.
    pub mtime_ms: u64,
    pub len: u64,
}

/// One page's facts, and what they were read from.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Entry {
    #[serde(flatten)]
    pub stamp: Stamp,
    /// The careas of the page in document order, with their tracks, blocks,
    /// kinds and break verdicts: the whole of what the build reads, minus the
    /// page name, which belongs to the page database.
    pub careas: Vec<CareaFact>,
}

/// The facts of every page the last sweep read.
#[derive(Serialize, Deserialize, Debug)]
pub struct FactsCache {
    version: u32,
    pages: BTreeMap<String, Entry>,
}

impl Default for FactsCache {
    fn default() -> Self {
        FactsCache {
            version: VERSION,
            pages: BTreeMap::new(),
        }
    }
}

impl FactsCache {
    /// Read the cache, or hand back an empty one.
    ///
    /// Every failure is a miss: no file, unreadable, unparseable, half-written,
    /// or a version this build does not know. None of them is reported, because
    /// none of them is a fault -- the cost is one sweep, which is what the
    /// caller was about to do anyway.
    pub fn load(projects_dir: &PathBuf, machine_name: &str) -> Self {
        let path = storage::factscache_path(projects_dir, machine_name);
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        match serde_json::from_str::<FactsCache>(&raw) {
            Ok(cache) if cache.version == VERSION => cache,
            _ => Self::default(),
        }
    }

    /// The entry for `stem` if it was taken from the file that is there now,
    /// removed from the cache as it is handed over.
    ///
    /// Removing is what lets the caller build the next cache out of what it
    /// actually saw: whatever is left behind at the end of a sweep is a page
    /// the book no longer has.
    pub fn take_matching(&mut self, stem: &str, stamp: &Stamp) -> Option<Entry> {
        match self.pages.get(stem) {
            Some(entry) if &entry.stamp == stamp => self.pages.remove(stem),
            _ => None,
        }
    }

    pub fn put(&mut self, stem: String, stamp: Stamp, careas: Vec<CareaFact>) {
        self.pages.insert(stem, Entry { stamp, careas });
    }

    /// Write the cache, atomically, and say nothing about a failure.
    ///
    /// Temporary file and rename, so an interrupted write leaves the old cache
    /// rather than half of a new one. A failure to write it at all is not worth
    /// reporting up a call stack whose job was something else: the next pass
    /// reads what is there, and a missing cache is only slow.
    pub fn save(&self, projects_dir: &PathBuf, machine_name: &str) {
        let path = storage::factscache_path(projects_dir, machine_name);
        let Ok(json) = serde_json::to_string(self) else {
            return;
        };
        if path
            .parent()
            .is_some_and(|parent| std::fs::create_dir_all(parent).is_err())
        {
            return;
        }
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return;
        }
        if std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// What the page's active hOCR file looks like now, for comparing with an
/// entry's stamp.
///
/// `None` where the page has no hOCR at all, which is a page that has never
/// been recognised and contributes nothing either way.
pub fn stamp(projects_dir: &PathBuf, machine_name: &str, stem: &str) -> Option<Stamp> {
    let path = storage::hocr_active_path(projects_dir, machine_name, stem)?;
    stamp_of(&path)
}

/// The same, for a caller that already holds the path -- a writer restamping
/// the file it has just written.
pub fn stamp_of(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime_ms = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    Some(Stamp {
        file: path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default()
            .to_string(),
        mtime_ms,
        len: meta.len(),
    })
}
