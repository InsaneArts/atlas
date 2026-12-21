use super::{
    record::{Entry, Noted, OWNED, Record, VERSION},
    *,
};
use crate::handoff::Copies;
use crate::host_session::{Host, store::Store as Sessions};
use serde_json::json;
use std::{ffi::OsStr, fs, path::Path};

fn session(id: &str) -> Key {
    Key::of(Host::Codex, id)
}

fn task(id: &str, name: Option<&str>) -> Task {
    Task::of(&session(id), name).unwrap()
}

fn copy() -> Owned {
    Owned::Copy { id: Token::new() }
}

fn plan() -> Owned {
    Owned::Plan { id: Token::new() }
}

/// The claims `store` holds for `task`, with their states.
fn claimed(store: &Store, task: &Task) -> Vec<(Owned, State)> {
    store.load(task.key()).unwrap().claims().collect()
}

/// The bytes of `task`'s record file in `output`.
fn bytes(output: &Path, task: &Task) -> Vec<u8> {
    fs::read(output.join("tasks").join(format!("{}.json", task.key()))).unwrap()
}

#[test]
fn a_task_name_is_a_bounded_plain_label() {
    let key = session("one");
    for good in ["settings-sheet", "a.b_c:1", &"n".repeat(NAME_LIMIT)] {
        let task = Task::of(&key, Some(good)).unwrap();
        assert_eq!(task.name().map(Name::as_str), Some(good));
        assert_ne!(task.key(), &key);
    }
    for default in [None, Some("")] {
        let task = Task::of(&key, default).unwrap();
        assert_eq!((task.key(), task.name()), (&key, None), "{default:?}");
    }

    let long = "n".repeat(NAME_LIMIT + 1);
    for bad in [
        long.as_str(),
        "two words",
        "a/b",
        "café",
        "line\nbreak",
        "../x",
    ] {
        let error = Task::of(&key, Some(bad)).unwrap_err();
        assert_eq!(error.code, "usage", "{bad:?}");
    }
}

#[test]
fn the_same_name_in_two_sessions_is_two_tasks() {
    let (left, right) = (task("left", Some("probe")), task("right", Some("probe")));
    assert_ne!(left.key(), right.key());
    assert_eq!(left.key(), task("left", Some("probe")).key(), "stable");
    assert_eq!(
        left.key(),
        &Key::digest(&format!("task:{}:probe", session("left")))
    );
}

#[test]
fn a_command_without_a_host_session_has_no_task_even_with_a_name() {
    fn name(text: &str) -> Option<&OsStr> {
        Some(OsStr::new(text))
    }
    assert_eq!(Task::resolve(None, name("probe")).unwrap(), None);
    assert_eq!(Task::resolve(None, name("not plain")).unwrap(), None);

    let host = HostSession::new(Host::Named, "release").unwrap();
    let named = Task::resolve(Some(&host), name("probe")).unwrap().unwrap();
    assert_eq!(named.session(), host.key());
    assert!(Task::resolve(Some(&host), name("not plain")).is_err());
    let default = Task::resolve(Some(&host), None).unwrap().unwrap();
    assert_eq!(default.key(), host.key());
}

#[test]
fn a_task_name_that_is_not_text_is_refused_never_taken_for_the_default() {
    use std::os::unix::ffi::OsStrExt;

    let host = HostSession::new(Host::Named, "release").unwrap();
    let error = Task::resolve(Some(&host), Some(OsStr::from_bytes(b"probe\xff"))).unwrap_err();

    assert_eq!(error.code, "usage");
}

#[test]
fn a_claim_is_written_whole_and_settled_in_place() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::at(directory.path());
    let task = task("one", Some("probe"));
    let claims = Claims::in_store(Store::at(directory.path()), task.clone());
    let (first, second) = (copy(), plan());

    claims.claim(&first, State::Intent).unwrap();
    claims.claim(&second, State::Made).unwrap();
    claims.settle_all(&[(first.clone(), State::Made)]).unwrap();
    claims.settle_all(&[(first.clone(), State::Gone)]).unwrap();

    assert_eq!(
        claimed(&store, &task),
        [(first, State::Gone), (second, State::Made)]
    );
    let record = store.load(task.key()).unwrap();
    assert_eq!(record.version, VERSION);
    assert_eq!(record.session, *task.session());
    assert_eq!(record.name, task.name().cloned());
    let mode = |path: &Path| {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    };
    assert_eq!(mode(&directory.path().join("tasks")), 0o700);
    assert_eq!(
        mode(&directory.path().join(format!("tasks/{}.json", task.key()))),
        0o600
    );
}

#[test]
fn a_session_record_rewritten_by_an_older_build_loses_no_claim() {
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let output = client.output_dir().unwrap().to_owned();
    let host = HostSession::new(Host::Codex, "one").unwrap();
    let task = Task::of(host.key(), None).unwrap();
    Claims::in_store(Store::at(&output), task.clone())
        .claim(&copy(), State::Made)
        .unwrap();
    let before = bytes(&output, &task);

    // A build that knows only the session record rewrites it with its own
    // fields, as every command it records does.
    Sessions::at(&output)
        .update(&host, now_ms(), &client.controller, |record| {
            record.copies.clear();
            record.plans.clear();
        })
        .unwrap();

    assert_eq!(bytes(&output, &task), before);
}

#[test]
fn claims_from_two_commands_at_once_both_survive() {
    let directory = tempfile::tempdir().unwrap();
    let task = task("one", None);
    let made: Vec<Owned> = (0..8).map(|_| copy()).collect();

    std::thread::scope(|scope| {
        for owned in &made {
            let (output, task) = (directory.path(), task.clone());
            scope.spawn(move || {
                // A claim that waited its turn out on a slow disk is told
                // `busy`; it tries again, as nothing it wrote was lost.
                let claims = Claims::in_store(Store::at(output), task);
                let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
                loop {
                    match claims.claim(owned, State::Intent) {
                        Err(error)
                            if error.code == Code::Busy && std::time::Instant::now() < until => {}
                        claimed => break claimed.unwrap(),
                    }
                }
            });
        }
    });

    let kept = claimed(&Store::at(directory.path()), &task);
    assert_eq!(kept.len(), made.len());
    assert!(
        made.iter()
            .all(|owned| kept.iter().any(|(kept, _)| kept == owned))
    );
}

#[test]
fn a_full_record_drops_finished_entries_first_and_refuses_a_claim_when_none_are_finished() {
    let task = task("one", None);
    let mut record = Record::new(&task, 1);
    let first = copy();
    record.claim(&first, State::Made, 1).unwrap();
    let launch = Owned::Launch {
        app: "TextEdit".into(),
    };
    record.claim(&launch, State::Made, 2).unwrap();
    let gone = copy();
    record.claim(&gone, State::Gone, 3).unwrap();
    for at in 4..=u64::try_from(OWNED).unwrap() {
        record.claim(&copy(), State::Made, at).unwrap();
    }
    assert_eq!(record.owned.len(), OWNED);

    let held = |record: &Record, owned: &Owned| record.claims().any(|(kept, _)| kept == *owned);
    record.claim(&copy(), State::Intent, 1000).unwrap();
    assert!(!held(&record, &gone), "the finished one goes first");
    record.claim(&copy(), State::Intent, 1001).unwrap();
    assert!(!held(&record, &launch), "then an app only listed");

    let error = record.claim(&copy(), State::Intent, 1002).unwrap_err();
    assert_eq!(error.code, "state");
    assert_eq!(record.owned.len(), OWNED);
    assert!(held(&record, &first), "nothing unfinished is forgotten");

    record.claim(&launch, State::Made, 1003).unwrap_err();
    record.settle(&first, State::Gone, 1004);
    record.claim(&launch, State::Made, 1005).unwrap();
}

#[test]
fn settling_an_app_settles_every_open_that_the_task_recorded() {
    let mut record = Record::new(&task("one", None), 1);
    let launch = Owned::Launch {
        app: "Notes".into(),
    };
    let other = Owned::Launch {
        app: "TextEdit".into(),
    };
    record.claim(&launch, State::Made, 2).unwrap();
    record.claim(&other, State::Made, 3).unwrap();
    record.claim(&launch, State::Made, 4).unwrap();
    assert_eq!(
        record.timed_claims().collect::<Vec<_>>(),
        [
            (launch.clone(), State::Made, 2),
            (other.clone(), State::Made, 3),
            (launch.clone(), State::Made, 4),
        ]
    );
    assert_eq!(record.claimed_at(&launch), Some(4));
    assert!(record.settle(&launch, State::Gone, 5));
    assert_eq!(
        record.timed_claims().collect::<Vec<_>>(),
        [
            (launch.clone(), State::Gone, 5),
            (other, State::Made, 3),
            (launch, State::Gone, 5),
        ]
    );
}

#[test]
fn a_window_claim_is_written_with_its_process_and_number_and_read_back() {
    let mut record = Record::new(&task("one", None), 1);
    let window = Owned::Window {
        app: "Google Chrome".into(),
        pid: 812,
        start: [123, 456],
        number: 4821,
    };
    let known = copy();
    record.claim(&window, State::Made, 2).unwrap();
    record.claim(&known, State::Made, 3).unwrap();

    let written = serde_json::to_value(&record).unwrap();
    assert_eq!(
        written["owned"][0],
        json!({"kind": "window", "app": "Google Chrome", "pid": 812, "start": [123, 456],
            "window": 4821, "at": 2, "state": "made"})
    );
    let copied = written["owned"][1].as_object().unwrap();
    assert!(
        ["pid", "start", "window"]
            .iter()
            .all(|field| !copied.contains_key(*field))
    );

    let read: Record = serde_json::from_value(written).unwrap();
    assert_eq!(
        read.claims().collect::<Vec<_>>(),
        [(window, State::Made), (known, State::Made)]
    );
}

#[test]
fn a_window_is_the_same_by_its_process_and_number_alone() {
    let mut record = Record::new(&task("one", None), 1);
    let window = |pid, start, number| Owned::Window {
        app: "Google Chrome".into(),
        pid,
        start,
        number,
    };
    record
        .claim(&window(812, [123, 456], 4821), State::Made, 2)
        .unwrap();
    record
        .claim(&window(812, [123, 456], 4822), State::Made, 3)
        .unwrap();
    record
        .claim(&window(813, [123, 456], 4821), State::Made, 4)
        .unwrap();
    record
        .claim(&window(812, [124, 0], 4821), State::Made, 5)
        .unwrap();

    let renamed = Owned::Window {
        app: "Chrome".into(),
        pid: 812,
        start: [123, 456],
        number: 4821,
    };
    assert!(record.settle(&renamed, State::Gone, 6));
    assert_eq!(
        record.claims().collect::<Vec<_>>(),
        [
            (window(812, [123, 456], 4821), State::Gone),
            (window(812, [123, 456], 4822), State::Made),
            (window(813, [123, 456], 4821), State::Made),
            (window(812, [124, 0], 4821), State::Made),
        ]
    );
}

#[test]
fn a_missing_process_start_never_settles_a_window_that_may_still_be_open() {
    let directory = tempfile::tempdir().unwrap();
    let task = task("one", None);
    let store = Store::at(directory.path());
    let claims = Claims::in_store(Store::at(directory.path()), task.clone());
    let window = |number| Owned::Window {
        app: "Google Chrome".into(),
        pid: 812,
        start: [123, 456],
        number,
    };
    claims
        .claim_all(&[window(1), window(2)], State::Made)
        .unwrap();
    let open = atlas_core::screen::windows::from_reply(&json!({
        "ok": true, "starts": {},
        "windows": [{"number": 1, "pid": 812, "owner": "Google Chrome", "title": null,
          "layer": 0, "alpha": 1.0, "bounds": {"x": 0, "y": 0, "width": 100, "height": 100}}]
    }))
    .unwrap();
    claims.settle_closed_windows(&open);
    assert_eq!(
        claimed(&store, &task),
        [(window(1), State::Made), (window(2), State::Gone)]
    );
}

#[test]
fn a_window_claim_missing_its_number_or_process_start_is_kept_and_never_taken_for_finished() {
    let task = task("one", None);
    for claim in [
        json!({"kind": "window", "app": "Google Chrome", "pid": 812, "start": [123, 456],
            "at": 2, "state": "gone"}),
        json!({"kind": "window", "app": "Google Chrome", "pid": 812, "window": 4821,
            "at": 2, "state": "gone"}),
    ] {
        let written = json!({
            "version": VERSION, "key": task.key(), "session": task.session(), "name": null,
            "started": 1, "updated": 2, "owned": [claim],
        });

        let record: Record = serde_json::from_value(written).unwrap();
        assert_eq!(record.claims().count(), 0);
        assert!(record.holds_anything());
        assert_eq!(serde_json::to_value(&record).unwrap()["owned"][0], claim);
    }
}

#[test]
fn a_record_a_later_build_wrote_keeps_what_this_one_does_not_know() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::at(directory.path());
    let task = task("one", Some("probe"));
    let known = copy();
    let Owned::Copy { id } = &known else {
        unreachable!()
    };
    let mount = json!({"kind": "mount", "id": Token::new(), "app": "Probe",
        "at": 5, "state": "intent"});
    let written = json!({
        "version": VERSION, "key": task.key(), "session": task.session(), "name": "probe",
        "started": 1, "updated": 5,
        "owned": [
            {"kind": "copy", "id": id, "at": 2, "state": "made", "note": "later"},
            mount,
            {"kind": "plan", "id": Token::new(), "at": 3, "state": "detached"},
        ],
        "mounts": [{"id": "m1"}], "leases": [], "lease": null,
    });
    fs::create_dir(directory.path().join("tasks")).unwrap();
    fs::write(
        directory.path().join(format!("tasks/{}.json", task.key())),
        written.to_string(),
    )
    .unwrap();

    let claims = Claims::in_store(Store::at(directory.path()), task.clone());
    claims.settle_all(&[(known.clone(), State::Gone)]).unwrap();
    claims.claim(&plan(), State::Made).unwrap();

    let rewritten: serde_json::Value =
        serde_json::from_slice(&bytes(directory.path(), &task)).unwrap();
    assert_eq!(rewritten["mounts"], written["mounts"]);
    assert_eq!(rewritten["leases"], json!([]));
    assert!(rewritten.as_object().unwrap().contains_key("lease"));
    assert_eq!(rewritten["owned"][0]["note"], "later");
    assert_eq!(rewritten["owned"][0]["state"], "gone");
    assert_eq!(rewritten["owned"][1], mount);
    assert_eq!(rewritten["owned"][2], written["owned"][2]);
    assert_eq!(rewritten["owned"].as_array().unwrap().len(), 4);

    let record = store.load(task.key()).unwrap();
    assert!(matches!(record.owned[1], Entry::Later(_)));
    assert!(
        record.holds_anything(),
        "what it cannot read is never finished"
    );
}

#[test]
fn a_record_this_build_cannot_rewrite_is_left_as_it_is() {
    let directory = tempfile::tempdir().unwrap();
    let task = task("one", None);
    let folder = directory.path().join("tasks");
    fs::create_dir(&folder).unwrap();
    let path = folder.join(format!("{}.json", task.key()));
    let later = json!({"version": VERSION + 1, "key": task.key(), "session": task.session(),
        "name": null, "started": 1, "updated": 1, "owned": []})
    .to_string();

    for written in [later.as_str(), "{not json"] {
        fs::write(&path, written).unwrap();
        let claims = Claims::in_store(Store::at(directory.path()), task.clone());
        let error = claims.claim(&copy(), State::Intent).unwrap_err();
        assert_eq!(error.code, "state");
        assert_eq!(fs::read_to_string(&path).unwrap(), written);
    }
}

#[test]
fn a_rolled_back_plan_is_settled_in_every_task_that_claimed_it() {
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let output = client.output_dir().unwrap().to_owned();
    let (left, right) = (task("left", None), task("right", Some("probe")));
    let (undone, kept) = (Token::new(), Token::new());
    for task in [&left, &right] {
        let claims = Claims::in_store(Store::at(&output), task.clone());
        for id in [&undone, &kept] {
            claims
                .claim(&Owned::Plan { id: id.clone() }, State::Made)
                .unwrap();
        }
    }

    let changes = Kind::Environment { changes: true };
    let rolled_back = |id: &Token, kept: &[&str]| {
        Ok(
            json!({"ok": true, "planId": id, "phase": "rolledBack", "keptTargets": kept,
            "retainedDirectories": []}),
        )
    };
    settle_rolled_back(&client, changes, &rolled_back(&undone, &[])).unwrap();
    let facts = ReplyFacts::new(
        changes,
        &rolled_back(&kept, &[".config/probe"]),
        &Copies::in_shared_folder(),
    );
    settle_rolled_back_facts(&client, &facts).unwrap();
    let preview = Ok(json!({"ok": true, "planId": undone, "phase": "rolledBack", "preview": true}));
    settle_rolled_back(&client, changes, &preview).unwrap();

    let store = Store::at(&output);
    for task in [&left, &right] {
        assert_eq!(
            claimed(&store, task),
            [
                (Owned::Plan { id: undone.clone() }, State::Gone),
                (Owned::Plan { id: kept.clone() }, State::Kept),
            ]
        );
    }
}

#[test]
fn an_unconfirmed_rollback_leaves_pending_task_claims_unchanged() {
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let output = client.output_dir().unwrap();
    let task = task("pending", None);
    let owned = plan();
    Claims::in_store(Store::at(output), task.clone())
        .claim(&owned, State::Intent)
        .unwrap();
    let Owned::Plan { id } = owned else {
        unreachable!()
    };
    let before = bytes(output, &task);
    for result in [
        Err(Error::new(Code::Transport, "No reply").uncertain()),
        Ok(json!({"ok": false, "uncertain": true, "planId": id, "phase": "rollingBack"})),
        Ok(json!({"ok": false, "code": "busy", "planId": id, "phase": "rolledBack"})),
        Ok(json!({"planId": id, "phase": "rolledBack"})),
        Ok(json!({"ok": true, "planId": id, "phase": "future"})),
        Ok(json!({"ok": true, "planId": id, "phase": null})),
        Ok(json!({"ok": true, "planId": "private canary", "phase": "rolledBack"})),
        Ok(json!({"ok": true, "planId": id, "phase": "rolledBack", "preview": true})),
    ] {
        let facts = ReplyFacts::new(
            Kind::Environment { changes: true },
            &result,
            &Copies::in_shared_folder(),
        );
        settle_rolled_back_facts(&client, &facts).unwrap();
        assert_eq!(bytes(output, &task), before);
    }
}

#[test]
fn a_finished_task_goes_once_its_session_record_has_gone() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::at(directory.path());
    let (finished, unfinished) = (task("gone", Some("a")), task("gone", Some("b")));
    let claims = |task: &Task| Claims::in_store(Store::at(directory.path()), task.clone());
    let made = copy();
    claims(&finished).claim(&made, State::Made).unwrap();
    claims(&finished)
        .settle_all(&[(made.clone(), State::Gone)])
        .unwrap();
    claims(&unfinished).claim(&copy(), State::Made).unwrap();

    // A new record is made, and the others are looked over.
    claims(&task("new", None))
        .claim(&copy(), State::Intent)
        .unwrap();

    assert!(store.load(finished.key()).is_none());
    assert!(store.load(unfinished.key()).is_some());
    assert_eq!(store.of_session(&session("gone")).len(), 1);
}

#[test]
fn a_finished_task_stays_while_its_session_record_is_preserved() {
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let output = client.output_dir().unwrap();
    let host = HostSession::new(Host::Codex, "preserved").unwrap();
    let sessions = Sessions::at(output);
    sessions
        .update(&host, 1, &client.controller, |_| {})
        .unwrap();
    let record = sessions.read(host.key()).unwrap();
    let mut future = serde_json::to_value(&record).unwrap();
    future["version"] = json!(record.version + 1);
    future["futureField"] = json!("private durable canary");
    let mut mismatched = serde_json::to_value(&record).unwrap();
    mismatched["key"] = json!(session("different"));
    let path = output.join(format!("sessions/{}.json", host.key()));
    let finished = Task::of(host.key(), Some("finished")).unwrap();
    let store = Store::at(output);
    store.update(&finished, 1, |_| Ok(())).unwrap();
    let before = bytes(output, &finished);

    for (n, preserved) in [
        serde_json::to_vec(&future).unwrap(),
        b"{malformed private durable canary".to_vec(),
        serde_json::to_vec(&mismatched).unwrap(),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(&path, &preserved).unwrap();
        store
            .update(&task("new", Some(&format!("task-{n}"))), 2, |_| Ok(()))
            .unwrap();
        assert_eq!(bytes(output, &finished), before);
        assert_eq!(fs::read(&path).unwrap(), preserved);
    }

    fs::remove_file(&path).unwrap();
    store.update(&task("last", None), 3, |_| Ok(())).unwrap();
    assert!(store.load(finished.key()).is_none());
}

#[test]
fn a_record_holding_work_this_build_cannot_read_outlives_its_session() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("tasks");
    fs::create_dir(&folder).unwrap();
    let finished = json!({"kind": "copy", "id": Token::new(), "at": 2, "state": "gone"});
    let written = [
        (
            "cleanup",
            json!({"cleanups": [{"id": Token::new(), "state": "incomplete", "updated": 2}]}),
            json!([finished]),
        ),
        ("mount", json!({"mounts": []}), json!([finished])),
        (
            "mount kind",
            json!({}),
            json!([{"kind": "mount", "id": Token::new(), "at": 2, "state": "gone"}]),
        ),
        (
            "claim field",
            json!({}),
            json!([{"kind": "copy", "id": Token::new(), "at": 2,
            "state": "gone", "detach": "pending"}]),
        ),
        (
            "claim kind",
            json!({}),
            json!([{"kind": "install", "id": Token::new(), "at": 2,
            "state": "gone"}]),
        ),
    ];
    let later: Vec<Task> = written
        .iter()
        .map(|(what, fields, owned)| {
            let task = task("downgraded", Some(&what.replace(' ', "-")));
            let mut record = json!({"version": VERSION, "key": task.key(),
                "session": task.session(), "name": task.name(), "started": 1, "updated": 2,
                "owned": owned});
            record
                .as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            fs::write(
                folder.join(format!("{}.json", task.key())),
                record.to_string(),
            )
            .unwrap();
            task
        })
        .collect();

    // A new record is made by this older build, and the others are looked
    // over; none of the downgraded session's records is finished to it.
    Claims::in_store(Store::at(directory.path()), task("new", None))
        .claim(&copy(), State::Intent)
        .unwrap();

    let store = Store::at(directory.path());
    for (task, (what, ..)) in later.iter().zip(&written) {
        assert!(store.load(task.key()).is_some(), "{what}");
    }
}

#[test]
fn work_a_session_record_lists_without_a_task_record_belongs_to_the_default_task() {
    use crate::{environment::Phase, host_session::record::PlanNote};

    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let output = client.output_dir().unwrap().to_owned();
    let host = HostSession::new(Host::Codex, "older").unwrap();
    let (copied, planned, claimed) = (Token::new(), Token::new(), Token::new());
    Sessions::at(&output)
        .update(&host, now_ms(), &client.controller, |record| {
            record.copied([copied.clone(), claimed.clone()]);
            record.plans.push(PlanNote {
                plan_id: planned.clone(),
                phase: Phase::Applied,
                at: 1,
            });
        })
        .unwrap();
    let probe = Task::of(host.key(), Some("probe")).unwrap();
    Claims::in_store(Store::at(&output), probe.clone())
        .claim(
            &Owned::Copy {
                id: claimed.clone(),
            },
            State::Intent,
        )
        .unwrap();

    let work = everyone(&output);

    let of = |owned: Owned| {
        work.iter()
            .filter(|work| work.owned == owned)
            .map(|work| (work.session.clone(), work.task.clone(), work.state))
            .collect::<Vec<_>>()
    };
    let default = (host.key().clone(), host.key().clone(), State::Made);
    assert_eq!(
        of(Owned::Copy { id: copied }),
        std::slice::from_ref(&default)
    );
    assert_eq!(of(Owned::Plan { id: planned }), [default]);
    assert_eq!(
        of(Owned::Copy { id: claimed }),
        [(host.key().clone(), probe.key().clone(), State::Intent)],
        "listed once, as its task claims it"
    );
}

#[test]
fn a_commands_claims_go_to_its_own_tasks_record_and_nowhere_without_one() {
    let directory = tempfile::tempdir().unwrap();
    let mut client = crate::test_support::client(directory.path());
    let output = client.output_dir().unwrap().to_owned();
    let made = copy();

    Claims::of(&client).claim(&made, State::Intent).unwrap();
    assert!(Store::at(&output).all().is_empty(), "no task, no record");

    let named = task("client", Some("probe"));
    client.task = Some(named.clone());
    Claims::of(&client)
        .claim_all(&[made.clone(), plan()], State::Intent)
        .unwrap();
    Claims::of(&client)
        .settle_all(&[(made.clone(), State::Made)])
        .unwrap();

    let kept = claimed(&Store::at(&output), &named);
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0], (made, State::Made));
}

fn job_entry(id: &str, state: atlas_core::protocol::JobState) -> record::JobEntry {
    record::JobEntry {
        id: atlas_core::protocol::JobId::parse(id).unwrap(),
        name: "web".into(),
        started_at: 1,
        expected: atlas_core::protocol::Expected {
            boot: "B".into(),
            pid: 4312,
            start: [1, 2],
            pgid: 4312,
        },
        state: state.into(),
        how: None,
        ended_at: None,
        later: serde_json::Map::new(),
    }
}

#[test]
fn a_running_job_keeps_its_record_and_collections_do_not() {
    use atlas_core::protocol::JobState;

    let mut record = Record::new(&task("jobs", None), 1);
    record.noted_output(record::OutputEntry {
        receipt: crate::collect::ReceiptId::parse("1-a1b2c3").unwrap(),
        at: 1,
        files: 1,
        bytes: 3,
        later: serde_json::Map::new(),
    });
    assert!(!record.holds_anything(), "a collection is on this Mac");

    record.noted_job(job_entry("7c2e91a04b3f", JobState::Running));
    assert!(record.holds_anything());
    record.noted_job(job_entry("7c2e91a04b3f", JobState::Ended));
    assert_eq!(record.jobs.len(), 1, "the same job is noted once");
    assert!(!record.holds_anything());

    let written = serde_json::to_value(&record).unwrap();
    assert_eq!(written["jobs"][0]["expected"]["pgid"], 4312);
    assert_eq!(written["outputs"][0]["receipt"], "1-a1b2c3");
    let read: Record = serde_json::from_value(written).unwrap();
    assert_eq!(read, record);

    let empty = serde_json::to_value(Record::new(&task("none", None), 1)).unwrap();
    assert!(empty.get("jobs").is_none() && empty.get("outputs").is_none());
}

#[test]
fn a_job_that_may_still_run_is_never_forgotten_to_make_room() {
    use atlas_core::protocol::JobState;

    let mut record = Record::new(&task("full", None), 1);
    for n in 0..64 {
        assert_eq!(
            record.noted_job(job_entry(&format!("{n:012x}"), JobState::Running)),
            Noted::Yes
        );
    }
    assert_eq!(
        record.noted_job(job_entry("ffffffffffff", JobState::Running)),
        Noted::Full
    );
    assert_eq!(record.jobs.len(), 64);
    assert_eq!(
        record.noted_job(job_entry("000000000000", JobState::Ended)),
        Noted::Yes
    );
    assert_eq!(
        record.noted_job(job_entry("ffffffffffff", JobState::Running)),
        Noted::Yes
    );
    assert!(
        record
            .job(&atlas_core::protocol::JobId::parse("000000000000").unwrap())
            .is_none()
    );
}

#[test]
fn a_jobs_first_identity_is_kept_and_only_how_far_it_got_changes() {
    use atlas_core::protocol::JobState;

    let mut record = Record::new(&task("identity", None), 1);
    record.noted_job(job_entry("7c2e91a04b3f", JobState::Running));
    let mut other = job_entry("7c2e91a04b3f", JobState::Ended);
    other.expected.start = [9, 9];
    assert_eq!(record.noted_job(other), Noted::Disagrees);
    assert_eq!(record.jobs[0].expected.start, [1, 2]);
    assert_eq!(record.jobs[0].state, JobState::Running.into());

    assert_eq!(
        record.noted_job(job_entry("7c2e91a04b3f", JobState::Ended)),
        Noted::Yes
    );
    assert!(record.jobs[0].ended());
}

#[test]
fn a_job_state_a_later_build_wrote_is_kept_and_never_taken_for_ended() {
    let mut written = serde_json::to_value(job_entry(
        "7c2e91a04b3f",
        atlas_core::protocol::JobState::Running,
    ))
    .unwrap();
    written["state"] = json!("paused");
    written["how"] = json!("leader-gone");
    written["expected"]["since"] = json!(5);
    let read: record::JobEntry = serde_json::from_value(written.clone()).unwrap();
    assert!(!read.ended());
    assert_eq!(serde_json::to_value(&read).unwrap()["state"], "paused");
    assert_eq!(serde_json::to_value(&read).unwrap()["how"], "leader-gone");

    let mut record = Record::new(&task("later", None), 1);
    record.noted_job(read);
    assert!(record.holds_anything());
}

#[tokio::test]
async fn another_tasks_input_protects_only_the_targeted_window_before_activity_is_logged() {
    use atlas_core::actions::Expect;
    let directory = tempfile::tempdir().unwrap();
    let mut client = crate::test_support::client(directory.path());
    let owner = task("one", Some("browse"));
    let output = client.output_dir().unwrap().to_owned();
    let claims = Claims::in_store(Store::at(&output), owner.clone());
    let window = |number| Owned::Window {
        app: "Google Chrome".into(),
        pid: 812,
        start: [123, 456],
        number,
    };
    claims
        .claim_all(&[window(1), window(2)], State::Made)
        .unwrap();
    let shared = |number| {
        Store::at(&output)
            .window_claims()
            .unwrap()
            .into_iter()
            .find(|claim| claim.work.owned == window(number))
            .map(|claim| claim.shared)
    };
    client.task = Some(owner.clone());
    WindowUse::Input(None).protect(&client).await.unwrap();
    assert_eq!(shared(1), Some(false));
    client.task = Some(task("one", Some("other")));
    let input = Expect::new(812).unwrap().in_window(2).unwrap();
    WindowUse::Input(Some(input))
        .protect(&client)
        .await
        .unwrap();
    assert_eq!(shared(1), Some(false));
    assert_eq!(shared(2), Some(true));
    WindowUse::Open(Some("TextEdit".into()))
        .protect(&client)
        .await
        .unwrap();
    assert_eq!(shared(1), Some(false));
    WindowUse::Open(Some("com.google.Chrome".into()))
        .protect(&client)
        .await
        .unwrap();
    assert_eq!(shared(1), Some(true));
    assert_eq!(shared(2), Some(true));
    claims.claim(&window(3), State::Made).unwrap();
    client.actor = crate::client::Actor::Viewer;
    client.task = Some(owner.clone());
    WindowUse::Input(None).protect(&client).await.unwrap();
    assert_eq!(shared(3), Some(true));

    client.actor = crate::client::Actor::Agent;
    client.task = Some(task("one", Some("other")));
    claims
        .claim_all(&[window(4), window(5)], State::Made)
        .unwrap();
    let window_four = Expect::new(812).unwrap().in_window(4).unwrap();
    let keys = json!([{"type":"key","key":"cmd+w"},{"type":"key","key":"cmd+t"}]);
    let keys = atlas_core::actions::Batch::decode(&keys).unwrap();
    WindowUse::input(Some(&window_four), keys.actions())
        .protect(&client)
        .await
        .unwrap();
    assert_eq!(shared(4), Some(true));
    assert_eq!(shared(5), Some(true));
}
