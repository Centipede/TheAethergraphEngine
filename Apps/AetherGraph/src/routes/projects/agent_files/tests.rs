use super::*;

// ── HELPERS ──────────────────────────────────────────────────────────────────

/// A throwaway projects directory, removed when the test ends.
///
/// The same shape as the work-items tests use: these functions take real paths
/// and the point of most of them is what happens on a real filesystem, so there
/// is nothing worth faking here.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "aethergraph-agentfiles-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Scratch(path)
    }

    fn dir(&self) -> &Path {
        &self.0
    }

    /// A project directory, as `create_project_on_disk` would leave it minus
    /// the parts these tests never look at.
    fn project(&self, machine_name: &str) -> PathBuf {
        let dir = self.0.join(machine_name);
        fs::create_dir_all(dir.join("metadata")).unwrap();
        dir
    }

    fn write(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn save(text: &str, from: &NoteDoc) -> NoteSave {
    NoteSave {
        text: text.to_string(),
        base_modified: from.modified.clone(),
        base_bytes: Some(from.bytes),
    }
}

// ── READING NOTES ────────────────────────────────────────────────────────────

#[test]
fn missing_notes_are_not_an_error() {
    let scratch = Scratch::new("missing");
    scratch.project("book");

    let doc = read_note(
        scratch.dir(),
        &project_notes_path(scratch.dir(), "book"),
    )
    .expect("a project without notes is an ordinary project");

    assert!(!doc.exists);
    assert_eq!(doc.text, "");
    assert_eq!(doc.modified, None);
    assert_eq!(doc.path, "book/agent/NOTES.md");
}

#[test]
fn notes_are_read_with_their_path_and_time() {
    let scratch = Scratch::new("read");
    scratch.project("book");
    scratch.write("book/agent/NOTES.md", "# Pol-Rus\n\nFootnotes are in Latin.\n");

    let doc = read_note(scratch.dir(), &project_notes_path(scratch.dir(), "book")).unwrap();

    assert!(doc.exists);
    assert!(doc.text.contains("Footnotes are in Latin"));
    assert_eq!(doc.bytes, doc.text.len() as u64);
    assert!(doc.modified.is_some(), "a file on disk has a modification time");
}

#[test]
fn a_directory_in_place_of_the_notes_is_refused() {
    let scratch = Scratch::new("notafile");
    scratch.project("book");
    fs::create_dir_all(scratch.dir().join("book/agent/NOTES.md")).unwrap();

    let err = read_note(scratch.dir(), &project_notes_path(scratch.dir(), "book")).unwrap_err();

    assert_eq!(err.status(), StatusCode::BAD_REQUEST);
}

#[test]
fn the_shared_brief_sits_beside_the_projects() {
    let scratch = Scratch::new("shared");
    scratch.write("CLAUDE.md", "Check <project>/agent/NOTES.md first.\n");

    let doc = read_note(scratch.dir(), &shared_notes_path(scratch.dir())).unwrap();

    assert_eq!(doc.path, "CLAUDE.md");
    assert!(doc.text.starts_with("Check"));
}

// ── WRITING NOTES ────────────────────────────────────────────────────────────

#[test]
fn a_first_save_creates_the_folder_and_the_file() {
    let scratch = Scratch::new("create");
    scratch.project("book");
    let path = project_notes_path(scratch.dir(), "book");

    let saved = write_note(
        scratch.dir(),
        &path,
        &NoteSave {
            text: "# Notes\n".into(),
            base_modified: None,
            base_bytes: None,
        },
    )
    .expect("writing the first notes creates agent/");

    assert!(saved.exists);
    assert!(saved.modified.is_some());
    assert_eq!(fs::read_to_string(&path).unwrap(), "# Notes\n");
}

#[test]
fn a_save_leaves_no_temp_file_behind() {
    let scratch = Scratch::new("tmp");
    scratch.project("book");
    let path = project_notes_path(scratch.dir(), "book");

    write_note(
        scratch.dir(),
        &path,
        &NoteSave { text: "one".into(), base_modified: None, base_bytes: None },
    )
    .unwrap();

    let left: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();

    assert_eq!(left, vec!["NOTES.md".to_string()]);
}

#[test]
fn a_save_from_a_stale_read_is_refused() {
    let scratch = Scratch::new("stale");
    scratch.project("book");
    let path = scratch.write("book/agent/NOTES.md", "what the agent learned\n");

    let err = write_note(
        scratch.dir(),
        &path,
        &NoteSave {
            text: "what the user typed\n".into(),
            base_modified: Some("2020-01-01T00:00:00Z".into()),
            base_bytes: Some(22),
        },
    )
    .unwrap_err();

    assert_eq!(err.status(), StatusCode::CONFLICT);
    assert!(err.message().contains("agent"), "the message names the likely writer");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "what the agent learned\n",
        "a refused save changes nothing"
    );
}

#[test]
fn a_first_save_over_a_file_that_appeared_is_refused() {
    let scratch = Scratch::new("appeared");
    scratch.project("book");
    let path = scratch.write("book/agent/NOTES.md", "the agent got there first\n");

    let err = write_note(
        scratch.dir(),
        &path,
        &NoteSave { text: "mine\n".into(), base_modified: None, base_bytes: None },
    )
    .unwrap_err();

    assert_eq!(err.status(), StatusCode::CONFLICT);
}

#[test]
fn a_save_over_a_file_of_a_different_length_is_refused() {
    let scratch = Scratch::new("length");
    scratch.project("book");
    let path = scratch.write("book/agent/NOTES.md", "first\n");
    let read = read_note(scratch.dir(), &path).unwrap();

    // The agent rewrites it within the same second, so the truncated time still
    // matches; the length is what gives it away.
    fs::write(&path, "first, and a good deal more\n").unwrap();

    let err = write_note(scratch.dir(), &path, &save("mine\n", &read)).unwrap_err();

    assert_eq!(err.status(), StatusCode::CONFLICT);
}

#[test]
fn a_save_from_a_current_read_goes_through() {
    let scratch = Scratch::new("roundtrip");
    scratch.project("book");
    let path = scratch.write("book/agent/NOTES.md", "first\n");
    let read = read_note(scratch.dir(), &path).unwrap();

    let saved = write_note(scratch.dir(), &path, &save("second\n", &read)).unwrap();

    assert_eq!(saved.text, "second\n");
    assert_eq!(fs::read_to_string(&path).unwrap(), "second\n");
}

#[test]
fn a_save_the_size_of_a_data_dump_is_refused() {
    let scratch = Scratch::new("huge");
    scratch.project("book");
    let path = project_notes_path(scratch.dir(), "book");

    let err = write_note(
        scratch.dir(),
        &path,
        &NoteSave {
            text: "x".repeat(MAX_NOTE_BYTES as usize + 1),
            base_modified: None,
            base_bytes: None,
        },
    )
    .unwrap_err();

    assert_eq!(err.status(), StatusCode::BAD_REQUEST);
    assert!(!path.exists(), "nothing is written when the text is refused");
}

// ── TOOLS ────────────────────────────────────────────────────────────────────

#[test]
fn a_project_without_a_tools_folder_lists_nothing() {
    let scratch = Scratch::new("notools");
    scratch.project("book");

    let listing = list_tools(&tools_dir(scratch.dir(), "book")).unwrap();

    assert!(!listing.exists);
    assert!(listing.files.is_empty());
    assert!(!listing.truncated);
}

#[test]
fn tools_are_listed_by_path_including_subfolders() {
    let scratch = Scratch::new("tools");
    scratch.project("book");
    scratch.write("book/agent/tools/fix_footnotes.py", "print('hi')\n");
    scratch.write("book/agent/tools/hocr/split_columns.py", "pass\n");

    let listing = list_tools(&tools_dir(scratch.dir(), "book")).unwrap();

    assert!(listing.exists);
    let paths: Vec<_> = listing.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, vec!["fix_footnotes.py", "hocr/split_columns.py"]);
    assert!(listing.files.iter().all(|f| f.readable));
    assert!(listing.files.iter().all(|f| f.modified.is_some()));
}

#[test]
fn a_tool_too_big_to_show_is_still_listed() {
    let scratch = Scratch::new("bigtool");
    scratch.project("book");
    scratch.write(
        "book/agent/tools/corpus.json",
        &"x".repeat(MAX_TOOL_BYTES as usize + 1),
    );

    let listing = list_tools(&tools_dir(scratch.dir(), "book")).unwrap();

    assert_eq!(listing.files.len(), 1);
    assert!(!listing.files[0].readable);

    let err = read_tool(&tools_dir(scratch.dir(), "book"), "corpus.json").unwrap_err();
    assert_eq!(err.status(), StatusCode::BAD_REQUEST);
}

#[test]
fn a_tool_is_read_by_its_relative_path() {
    let scratch = Scratch::new("readtool");
    scratch.project("book");
    scratch.write("book/agent/tools/hocr/split_columns.py", "# split\n");

    let doc = read_tool(&tools_dir(scratch.dir(), "book"), "hocr/split_columns.py").unwrap();

    assert_eq!(doc.text, "# split\n");
    assert_eq!(doc.path, "hocr/split_columns.py");
}

#[test]
fn a_tool_that_is_not_text_is_refused_rather_than_mangled() {
    let scratch = Scratch::new("binary");
    scratch.project("book");
    let path = scratch.dir().join("book/agent/tools/blob.bin");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, [0x00, 0xff, 0xfe, 0x00]).unwrap();

    let err = read_tool(&tools_dir(scratch.dir(), "book"), "blob.bin").unwrap_err();

    assert_eq!(err.status(), StatusCode::BAD_REQUEST);
    assert!(err.message().contains("still there on disk"));
}

#[test]
fn a_path_out_of_the_tools_folder_is_refused() {
    let scratch = Scratch::new("escape");
    scratch.project("book");
    scratch.write("book/agent/tools/keep.py", "pass\n");
    scratch.write("book/agent/NOTES.md", "secrets\n");
    scratch.write("CLAUDE.md", "the shared brief\n");

    let dir = tools_dir(scratch.dir(), "book");

    for attempt in [
        "../NOTES.md",
        "../../../CLAUDE.md",
        "hocr/../../NOTES.md",
        "/etc/passwd",
        "",
        "   ",
        ".",
    ] {
        let err = read_tool(&dir, attempt).unwrap_err();
        assert!(
            matches!(err.status(), StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND),
            "'{attempt}' should not be readable, got {:?}",
            err.status()
        );
    }
}

#[cfg(unix)]
#[test]
fn a_symlink_out_of_the_tools_folder_is_refused() {
    let scratch = Scratch::new("symlink");
    scratch.project("book");
    scratch.write("book/agent/tools/keep.py", "pass\n");
    scratch.write("book/agent/NOTES.md", "secrets\n");

    std::os::unix::fs::symlink(
        scratch.dir().join("book/agent/NOTES.md"),
        scratch.dir().join("book/agent/tools/sneaky.md"),
    )
    .unwrap();

    let err = read_tool(&tools_dir(scratch.dir(), "book"), "sneaky.md").unwrap_err();

    assert_eq!(err.status(), StatusCode::BAD_REQUEST);
}

#[cfg(unix)]
#[test]
fn a_symlinked_folder_is_not_walked() {
    let scratch = Scratch::new("symdir");
    scratch.project("book");
    scratch.write("book/agent/tools/keep.py", "pass\n");
    scratch.write("elsewhere/private.txt", "not yours\n");

    std::os::unix::fs::symlink(
        scratch.dir().join("elsewhere"),
        scratch.dir().join("book/agent/tools/out"),
    )
    .unwrap();

    let listing = list_tools(&tools_dir(scratch.dir(), "book")).unwrap();

    let paths: Vec<_> = listing.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, vec!["keep.py", "out"], "the link is a file, not a door");
    assert!(
        listing.files.iter().find(|f| f.path == "out").is_some_and(|f| !f.readable),
        "and it is not offered for reading"
    );
}

#[test]
fn a_deep_tree_is_cut_off_and_says_so() {
    let scratch = Scratch::new("deep");
    scratch.project("book");
    scratch.write("book/agent/tools/a/b/c/d/deep.py", "pass\n");

    let listing = list_tools(&tools_dir(scratch.dir(), "book")).unwrap();

    assert!(listing.truncated);
    assert!(listing.files.is_empty());
}
