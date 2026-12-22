use super::*;

// ── HELPERS ──────────────────────────────────────────────────────────────────

/// A throwaway projects directory, removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "aethergraph-storage-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Scratch(path)
    }

    fn state(&self) -> AppState {
        AppState::for_tests(self.0.clone())
    }

    /// A project on disk with nothing in it but its metadata.
    fn project(&self, machine_name: &str, name: &str) {
        let metadata = self.0.join(machine_name).join("metadata");
        fs::create_dir_all(&metadata).unwrap();
        fs::create_dir_all(self.0.join(machine_name).join("pages")).unwrap();
        fs::write(
            metadata.join("project.toml"),
            format!("name = \"{name}\"\nmachine_name = \"{machine_name}\"\n"),
        )
        .unwrap();
    }

    fn write(&self, machine_name: &str, relative: &str, contents: &str) {
        let path = self.0.join(machine_name).join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Put `open` open items and `done` closed ones on a project, through the same
/// path the handlers use -- so the fixture cannot drift from the real file
/// shape.
fn file_work_items(state: &AppState, machine_name: &str, open: usize, done: usize) {
    use crate::routes::projects::models::{Actor, WorkItemKind, WorkTarget};
    use crate::routes::projects::worknotes::{self, NewWorkItem};

    let items: Vec<NewWorkItem> = (0..open + done)
        .map(|n| NewWorkItem {
            kind: WorkItemKind::Note,
            target: WorkTarget::default(),
            title: format!("item {n}"),
            body: None,
            excerpt: None,
            audience: None,
        })
        .collect();

    let filed = worknotes::with_worknotes(state, machine_name, |db| {
        Ok((worknotes::add(db, items, Actor::human())?, true))
    })
    .unwrap();

    for item in filed.iter().skip(open) {
        worknotes::with_worknotes(state, machine_name, |db| {
            Ok((
                worknotes::set_status(db, &item.id, WorkStatus::Done, Actor::human())?,
                true,
            ))
        })
        .unwrap();
    }
}

// ── LISTING ──────────────────────────────────────────────────────────────────

#[test]
fn entries_are_sorted_by_name_ignoring_case() {
    let scratch = Scratch::new("sorted");
    scratch.project("zebra", "zebra stripes");
    scratch.project("apple", "Apple Orchard");
    scratch.project("middle", "mIDDLE ground");

    let names: Vec<String> = read_project_entries(&scratch.state())
        .into_iter()
        .map(|e| e.machine_name)
        .collect();

    assert_eq!(names, vec!["apple", "middle", "zebra"]);
}

#[test]
fn a_project_with_no_pages_and_no_notes_counts_zero() {
    let scratch = Scratch::new("empty");
    scratch.project("fresh", "Fresh Book");

    let entries = read_project_entries(&scratch.state());

    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].page_count, Some(0));
    assert_eq!(entries[0].open_work_items, Some(0));
}

#[test]
fn counts_pages_and_open_work_items() {
    let scratch = Scratch::new("counts");
    scratch.project("book", "Book");

    let mut db = PageDb::default();
    for n in 0..3 {
        add_page(
            &mut db,
            format!("side-{n:03}.png"),
            100,
            200,
            format!("side-{n:03}-thumb.png"),
            50,
            100,
            1,
            n,
        );
    }
    save_page_db(&pagedb_path(&scratch.0, "book"), &db).unwrap();

    let state = scratch.state();
    file_work_items(&state, "book", 2, 5);

    let entries = read_project_entries(&state);

    assert_eq!(entries[0].page_count, Some(3));
    // Only the open ones: the five done items do not count.
    assert_eq!(entries[0].open_work_items, Some(2));
}

#[test]
fn a_damaged_file_leaves_its_count_unknown_rather_than_zero() {
    let scratch = Scratch::new("damaged");
    scratch.project("broken", "Broken Book");
    scratch.write("broken", "pages/pagedata.json", "{ this is not json");
    scratch.write("broken", "metadata/worknotes.json", "also not json");

    let entries = read_project_entries(&scratch.state());

    assert_eq!(entries[0].page_count, None);
    assert_eq!(entries[0].open_work_items, None);
}
