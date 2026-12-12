use super::*;
use crate::routes::projects::models::WorkItemKind;

// ── HELPERS ──────────────────────────────────────────────────────────────────

/// A throwaway projects directory, removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "aethergraph-worknotes-{tag}-{}-{:?}",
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
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn note(title: &str) -> NewWorkItem {
    NewWorkItem {
        kind: WorkItemKind::Note,
        target: WorkTarget::default(),
        title: title.to_string(),
        body: None,
        excerpt: None,
        audience: None,
    }
}

fn page_item(kind: WorkItemKind, title: &str, ids: &[&str]) -> NewWorkItem {
    NewWorkItem {
        kind,
        target: WorkTarget {
            scope: WorkScope::Page,
            page: Some("side-011".to_string()),
            section: None,
            element_ids: ids.iter().map(|id| id.to_string()).collect(),
        },
        title: title.to_string(),
        body: None,
        excerpt: None,
        audience: None,
    }
}

// ── LOADING AND SAVING ───────────────────────────────────────────────────────

#[test]
fn a_project_with_no_file_has_no_work_items() {
    let scratch = Scratch::new("missing");
    let db = try_load(&worknotes_path(&scratch.0, "book")).expect("a missing file is empty");

    assert!(db.items.is_empty());
    assert_eq!(db.next_id, 1);
    assert_eq!(db.version, WORK_NOTES_VERSION);
}

#[test]
fn unreadable_json_is_an_error_and_never_an_empty_list() {
    // Reporting damaged JSON as "no work items" would invite the next write to
    // replace the user's notes with nothing.
    let scratch = Scratch::new("damaged");
    let path = worknotes_path(&scratch.0, "book");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{ this is not json").unwrap();

    let err = try_load(&path).expect_err("damaged JSON must not read as empty");
    assert!(matches!(err, WorkError::Io(_)));
    assert!(err.message().contains("could not parse"));
}

#[test]
fn the_file_is_created_on_first_write() {
    let scratch = Scratch::new("create");
    let state = scratch.state();
    let path = state.project_worknotes_path("book");
    assert!(!path.exists());

    with_worknotes(&state, "book", |db| {
        let created = add(db, vec![note("Check the gutter on the plates")], Actor::human())?;
        Ok((created, true))
    })
    .unwrap();

    assert!(path.exists(), "the write should have created metadata/worknotes.json");
    assert_eq!(try_load(&path).unwrap().items.len(), 1);
}

#[test]
fn nothing_is_written_when_the_closure_reports_no_change() {
    let scratch = Scratch::new("nochange");
    let state = scratch.state();

    with_worknotes(&state, "book", |_db| Ok(((), false))).unwrap();

    assert!(
        !state.project_worknotes_path("book").exists(),
        "a read-only pass must not create the file"
    );
}

#[test]
fn ids_keep_rising_across_a_save_and_reload() {
    // An id in a chat transcript has to keep meaning what it meant, so a
    // deleted item's number is never handed out again.
    let scratch = Scratch::new("ids");
    let state = scratch.state();

    with_worknotes(&state, "book", |db| {
        let created = add(db, vec![note("one"), note("two")], Actor::human())?;
        Ok((created, true))
    })
    .unwrap();

    with_worknotes(&state, "book", |db| {
        let gone = remove(db, "wi-2")?;
        Ok((gone, true))
    })
    .unwrap();

    let created = with_worknotes(&state, "book", |db| {
        let created = add(db, vec![note("three")], Actor::human())?;
        Ok((created, true))
    })
    .unwrap();

    assert_eq!(created[0].id, "wi-3");

    let ids: Vec<String> = try_load(&state.project_worknotes_path("book"))
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.id)
        .collect();
    assert_eq!(ids, vec!["wi-1", "wi-3"]);
}

#[test]
fn two_threads_writing_at_once_both_keep_their_item() {
    // The test that fails without AppState::worknotes_lock. Axum serialises
    // nothing, so this is the real shape of the user ticking a note while an
    // agent files items: both read, both mutate, and without the lock the
    // second rename discards the first's work.
    let scratch = Scratch::new("race");
    let state = scratch.state();

    let handles: Vec<_> = (0..2)
        .map(|n| {
            let state = state.clone();
            std::thread::spawn(move || {
                for i in 0..10 {
                    with_worknotes(&state, "book", |db| {
                        let created =
                            add(db, vec![note(&format!("thread {n} item {i}"))], Actor::human())?;
                        Ok((created, true))
                    })
                    .unwrap();
                }
            })
        })
        .collect();

    for handle in handles {
        handle.join().unwrap();
    }

    let db = try_load(&state.project_worknotes_path("book")).unwrap();
    assert_eq!(db.items.len(), 20, "no item may be lost to an overlapping write");
    assert_eq!(db.next_id, 21, "and no id may be handed out twice");

    let mut ids: Vec<String> = db.items.iter().map(|i| i.id.clone()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 20);
}

// ── VALIDATION ───────────────────────────────────────────────────────────────

#[test]
fn a_rescan_is_refused_at_book_scope() {
    // "Rescan this page" says nothing about which page.
    let err = validate(NewWorkItem {
        kind: WorkItemKind::Rescan,
        target: WorkTarget::default(),
        title: "Rescan".to_string(),
        body: None,
        excerpt: None,
        audience: None,
    })
    .expect_err("a rescan needs a page");

    assert!(matches!(err, WorkError::Invalid(_)));
    assert!(err.message().contains("scope \"page\""));
}

#[test]
fn notes_and_messages_are_the_only_kinds_allowed_off_a_page() {
    for kind in WorkItemKind::ALL {
        let ok = validate(NewWorkItem {
            kind,
            target: WorkTarget::default(),
            title: "t".to_string(),
            body: None,
            excerpt: None,
            audience: None,
        })
        .is_ok();

        let expected = matches!(kind, WorkItemKind::Note | WorkItemKind::Message);
        assert_eq!(ok, expected, "{} at book scope", kind.json_name());
    }
}

#[test]
fn fix_hocr_and_interpret_word_need_element_ids() {
    for kind in [WorkItemKind::FixHocr, WorkItemKind::InterpretWord] {
        let err = validate(page_item(kind, "Something is wrong here", &[]))
            .expect_err("this kind is meaningless without ids");
        assert!(err.message().contains("element_ids"), "{}", err.message());
    }

    // A rescan, by contrast, means the whole page when it names nothing.
    let whole_page = validate(page_item(WorkItemKind::Rescan, "Rescan this page", &[])).unwrap();
    assert!(whole_page.target.element_ids.is_empty());
}

#[test]
fn a_page_item_needs_a_stem_and_the_message_says_so() {
    let err = validate(NewWorkItem {
        kind: WorkItemKind::Rescan,
        target: WorkTarget {
            scope: WorkScope::Page,
            page: None,
            section: None,
            element_ids: vec![],
        },
        title: "Rescan".to_string(),
        body: None,
        excerpt: None,
        audience: None,
    })
    .expect_err("no page given");

    // The stem/printed-name confusion is the single commonest mistake an agent
    // makes against this codebase, so the message has to name it.
    assert!(err.message().contains("scan stem"));
    assert!(err.message().contains("list_pages"));
}

#[test]
fn element_ids_are_trimmed_deduplicated_and_kept_in_order() {
    let item = validate(page_item(
        WorkItemKind::FixHocr,
        "Lines belong to the footnote",
        &[" par_1_4 ", "par_1_3", "par_1_4", "   "],
    ))
    .unwrap();

    assert_eq!(item.target.element_ids, vec!["par_1_4", "par_1_3"]);
}

#[test]
fn a_blank_title_is_refused_and_blank_prose_becomes_absence() {
    let err = validate(note("   ")).expect_err("a title is required");
    assert!(err.message().contains("needs a title"));

    let mut item = note("  Tidy the plates  ");
    item.body = Some("   ".to_string());
    item.excerpt = Some(String::new());
    let checked = validate(item).unwrap();

    assert_eq!(checked.title, "Tidy the plates");
    assert_eq!(checked.body, None, "an empty body must not look like a written one");
    assert_eq!(checked.excerpt, None);
}

#[test]
fn element_ids_are_refused_away_from_a_page() {
    let mut item = note("A thought");
    item.target.element_ids = vec!["par_1_1".to_string()];

    let err = validate(item).expect_err("ids belong to a page");
    assert!(err.message().contains("scope \"page\""));
}

// ── MUTATIONS ────────────────────────────────────────────────────────────────

#[test]
fn one_bad_item_in_a_batch_writes_nothing() {
    // Filing items is the tail end of a long sweep; a half-written queue is
    // worse than none, and the caller has to be able to correct and retry.
    let scratch = Scratch::new("batch");
    let state = scratch.state();

    let result = with_worknotes(&state, "book", |db| {
        let created = add(
            db,
            vec![
                page_item(WorkItemKind::FixHocr, "fine", &["par_1_1"]),
                page_item(WorkItemKind::FixHocr, "no ids", &[]),
            ],
            Actor::agent(Some("Claude".to_string())),
        )?;
        Ok((created, true))
    });

    let err = result.expect_err("the batch must be refused whole");
    assert!(err.message().contains("Item 2"));
    assert!(err.message().contains("NOTHING was written"));
    assert!(
        !state.project_worknotes_path("book").exists(),
        "a refused batch must not even create the file"
    );
}

#[test]
fn closing_and_reopening_records_who_did_it() {
    let scratch = Scratch::new("close");
    let state = scratch.state();

    with_worknotes(&state, "book", |db| {
        add(db, vec![note("Look at the frontispiece")], Actor::human())?;
        Ok(((), true))
    })
    .unwrap();

    let closed = with_worknotes(&state, "book", |db| {
        let item = set_status(db, "wi-1", WorkStatus::Done, Actor::agent(None))?;
        Ok((item, true))
    })
    .unwrap();

    assert_eq!(closed.status, WorkStatus::Done);
    assert_eq!(
        closed.closed_by,
        Some(Worker::Agent),
        "an agent closing the user's note has to be visible"
    );
    assert!(closed.closed_at.is_some());

    let reopened = with_worknotes(&state, "book", |db| {
        let item = set_status(db, "wi-1", WorkStatus::Open, Actor::human())?;
        Ok((item, true))
    })
    .unwrap();

    assert_eq!(reopened.status, WorkStatus::Open);
    assert_eq!(reopened.closed_by, None, "reopening clears the closure");
    assert_eq!(reopened.closed_at, None);
}

#[test]
fn a_patch_touches_only_the_fields_it_names() {
    let scratch = Scratch::new("patch");
    let state = scratch.state();

    with_worknotes(&state, "book", |db| {
        let mut item = page_item(WorkItemKind::FixHocr, "Original title", &["par_1_3"]);
        item.body = Some("Original body".to_string());
        item.excerpt = Some("…what the scan said".to_string());
        add(db, vec![item], Actor::agent(None))?;
        Ok(((), true))
    })
    .unwrap();

    let patched = with_worknotes(&state, "book", |db| {
        let item = patch(
            db,
            "wi-1",
            WorkItemPatch {
                title: Some("Better title".to_string()),
                ..Default::default()
            },
            Actor::human(),
        )?;
        Ok((item, true))
    })
    .unwrap();

    assert_eq!(patched.title, "Better title");
    assert_eq!(patched.body.as_deref(), Some("Original body"));
    assert_eq!(patched.excerpt.as_deref(), Some("…what the scan said"));
    assert_eq!(patched.target.element_ids, vec!["par_1_3"]);
    assert_eq!(patched.status, WorkStatus::Open);
}

#[test]
fn a_patch_cannot_leave_an_item_in_a_shape_add_would_have_refused() {
    let scratch = Scratch::new("patch-invalid");
    let state = scratch.state();

    with_worknotes(&state, "book", |db| {
        add(
            db,
            vec![page_item(WorkItemKind::FixHocr, "Fix this", &["par_1_3"])],
            Actor::human(),
        )?;
        Ok(((), true))
    })
    .unwrap();

    let result = with_worknotes(&state, "book", |db| {
        let item = patch(
            db,
            "wi-1",
            WorkItemPatch {
                target: Some(WorkTarget {
                    scope: WorkScope::Page,
                    page: Some("side-011".to_string()),
                    section: None,
                    element_ids: vec![],
                }),
                ..Default::default()
            },
            Actor::human(),
        )?;
        Ok((item, true))
    });

    assert!(result.is_err(), "a fix_hocr item must not end up with no ids");
    let kept = try_load(&state.project_worknotes_path("book")).unwrap();
    assert_eq!(kept.items[0].target.element_ids, vec!["par_1_3"]);
}

#[test]
fn an_empty_string_clears_a_body_but_an_absent_field_does_not() {
    let scratch = Scratch::new("clear");
    let state = scratch.state();

    with_worknotes(&state, "book", |db| {
        let mut item = note("A note");
        item.body = Some("Something".to_string());
        add(db, vec![item], Actor::human())?;
        Ok(((), true))
    })
    .unwrap();

    let cleared = with_worknotes(&state, "book", |db| {
        let item = patch(
            db,
            "wi-1",
            WorkItemPatch {
                body: Some(String::new()),
                ..Default::default()
            },
            Actor::human(),
        )?;
        Ok((item, true))
    })
    .unwrap();

    assert_eq!(cleared.body, None);
}

#[test]
fn a_reply_lands_on_the_item_with_its_author() {
    let scratch = Scratch::new("reply");
    let state = scratch.state();

    with_worknotes(&state, "book", |db| {
        add(
            db,
            vec![page_item(
                WorkItemKind::InterpretWord,
                "What does this word say?",
                &["word_1_12"],
            )],
            Actor::agent(Some("Claude Opus 5".to_string())),
        )?;
        Ok(((), true))
    })
    .unwrap();

    let answered = with_worknotes(&state, "book", |db| {
        let item = append_reply(db, "wi-1", Actor::human(), "  It says Vindruer.  ")?;
        Ok((item, true))
    })
    .unwrap();

    assert_eq!(answered.replies.len(), 1);
    assert_eq!(answered.replies[0].text, "It says Vindruer.");
    assert_eq!(answered.replies[0].author.by, Worker::Human);
    assert_eq!(
        answered.author.label.as_deref(),
        Some("Claude Opus 5"),
        "a reply must not disturb who asked"
    );
}

#[test]
fn an_empty_reply_is_refused() {
    let scratch = Scratch::new("empty-reply");
    let state = scratch.state();

    with_worknotes(&state, "book", |db| {
        add(db, vec![note("A note")], Actor::human())?;
        Ok(((), true))
    })
    .unwrap();

    let result = with_worknotes(&state, "book", |db| {
        let item = append_reply(db, "wi-1", Actor::human(), "   ")?;
        Ok((item, true))
    });

    assert!(result.is_err());
}

#[test]
fn removing_hands_the_whole_item_back() {
    // The deleted item is not kept anywhere, so the caller's own copy is the
    // only way to put it back.
    let scratch = Scratch::new("remove");
    let state = scratch.state();

    with_worknotes(&state, "book", |db| {
        add(db, vec![note("Burn after reading")], Actor::human())?;
        Ok(((), true))
    })
    .unwrap();

    let gone = with_worknotes(&state, "book", |db| {
        let item = remove(db, "wi-1")?;
        Ok((item, true))
    })
    .unwrap();

    assert_eq!(gone.title, "Burn after reading");
    assert!(try_load(&state.project_worknotes_path("book")).unwrap().items.is_empty());
}

#[test]
fn an_unknown_id_says_where_the_real_ones_come_from() {
    let scratch = Scratch::new("unknown");
    let state = scratch.state();

    let err = with_worknotes(&state, "book", |db| {
        let item = set_status(db, "wi-99", WorkStatus::Done, Actor::agent(None))?;
        Ok((item, true))
    })
    .expect_err("no such item");

    assert!(matches!(err, WorkError::NotFound(_)));
    assert_eq!(err.status(), StatusCode::NOT_FOUND);
    assert!(err.message().contains("list_work_items"));
}
