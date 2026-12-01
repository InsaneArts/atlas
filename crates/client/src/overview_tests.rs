//! The overview's checks: each mode, state and headline, the sessions a
//! status lists, and how each logged row is shown.
use super::{activity::*, sessions::*, *};
use crate::host_session::reading::{SessionReading, first_command_running};
use std::{collections::BTreeMap, fs};

fn host_sessions(client: &Client, facts: SessionFacts) -> HostSessions {
    SessionReading::collect_with(
        client.output_dir().ok(),
        &client.controller,
        |_, instances| {
            crate::host_session::liveness::Snapshot::sample(instances, |instance| instance.state())
        },
    )
    .unwrap()
    .summary(facts)
}

/// The facts of a status with `pending` whether an outcome is unknown,
/// at `now`.
fn facts(pending: bool, now: u128) -> SessionFacts {
    SessionFacts {
        pending,
        agent_holds: false,
        now,
    }
}

const NOW: u128 = 100_000_000_000;

/// `value` as a logged row.
fn logged(value: Value) -> Row {
    Row::parse(&value).unwrap()
}

/// The logged row `row` as every app shows it, at `now`.
fn shown(row: &Value, now: u128) -> Value {
    json!(super::shown(&logged(row.clone()), now, Called::Helper))
}

#[test]
fn every_screenshot_refusal_has_a_plain_reason_in_the_activity_list() {
    for (code, words) in [
        ("capture", "The screen couldn't be read"),
        ("identity", "Atlas couldn't reach the helper"),
        ("on-console", "Atlas couldn't reach the helper"),
        ("permission", "The helper can't record the screen"),
        ("session-changed", "The helper's screen changed meanwhile"),
        ("no-window", "The app had no window on screen"),
    ] {
        let row = json!({"operation": "screenshot", "ok": false, "code": code});
        assert_eq!(shown(&row, NOW)["reason"], words, "{code}");
    }
    for (operation, words) in [
        ("input", "The helper can't use the mouse and keyboard"),
        ("run", "The helper doesn't have permission"),
    ] {
        let row = json!({"operation": operation, "ok": false, "code": "permission"});
        assert_eq!(shown(&row, NOW)["reason"], words, "{operation}");
    }
}

#[test]
fn activity_rows_carry_their_session_and_capture() {
    let row = json!({"at": "99000000000", "operation": "screenshot", "ok": true,
        "actor": "agent", "verb": "screenshot", "command": "0123456789ab",
        "session": "3f9a1c07b2e4", "capture": "1761660429000123456-capture.png"});
    let seen = shown(&row, NOW);
    assert_eq!(seen["session"], "3f9a1c07b2e4");
    assert_eq!(seen["capture"], "1761660429000123456-capture.png");

    let plain = shown(
        &json!({"at": "99000000000", "operation": "input", "ok": true}),
        NOW,
    );
    assert_eq!(plain["session"], Value::Null);
    assert_eq!(plain["capture"], Value::Null);
}

#[test]
fn shown_rows_never_carry_a_task() {
    let row = json!({"at": "99000000000", "operation": "input", "ok": true,
        "actor": "agent", "verb": "click", "session": "3f9a1c07b2e4",
        "task": "5be0d1a2c3f4"});
    let shown = shown(&row, NOW);

    assert!(shown.get("task").is_none());
    assert!(!shown.to_string().contains("5be0d1a2c3f4"));
}

#[test]
fn the_status_lists_recent_host_sessions_and_who_holds_the_helper() {
    use crate::host_session::{
        Host, HostSession,
        store::{Kind, note},
    };

    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let session = |id: String| HostSession::new(Host::Codex, &id).unwrap();
    let worked = |session: &HostSession| {
        let doing = crate::doing::Doing::new("click");
        note(
            &client,
            session,
            Kind::Other,
            Some(&doing),
            &Ok(json!({"ok": true})),
        )
        .unwrap();
    };
    let sessions: Vec<HostSession> = (0..10).map(|n| session(format!("worker-{n}"))).collect();
    let recent = atlas_core::time::now_ms() - 1_000;
    for (index, each) in sessions.iter().enumerate() {
        worked(each);
        let at = recent + index as u64;
        crate::host_session::store::Store::at(client.output_dir().unwrap())
            .update(each, at, &client.controller, |record| {
                record.started = at;
                record.last_seen = at;
            })
            .unwrap();
    }

    // One long idle, with an unknown outcome of its own.
    let idle = session("idle".into());
    worked(&idle);
    let path = client
        .output_dir()
        .unwrap()
        .join(format!("sessions/{}.json", idle.key()));
    let mut record: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    record["lastSeen"] = json!(1_000);
    fs::write(&path, record.to_string()).unwrap();
    drop(
        client
            .controller
            .clone()
            .labelled(Some(&idle))
            .quarantine()
            .unwrap(),
    );
    let holding = client
        .controller
        .clone()
        .labelled(Some(&sessions[9]))
        .acquire(true)
        .unwrap();

    let listed = host_sessions(&client, facts(true, atlas_core::time::timestamp()));
    assert_eq!(listed.sessions.len(), 8);
    assert_eq!(listed.more, 3);
    assert!(listed.shown, "ten live sessions");
    assert_eq!(listed.holder.as_deref(), Some(sessions[9].key().as_str()));
    let sessions_listed: Vec<_> = listed.sessions.iter().map(|(_, entry)| entry).collect();
    assert_eq!(
        sessions_listed[0]["key"],
        idle.key().as_str(),
        "the one needing the person first, however long idle"
    );
    assert_eq!(sessions_listed[0]["state"], "needsYou");
    assert_eq!(sessions_listed[0]["live"], false);
    let first = &sessions_listed[1];
    assert_eq!(
        first["key"],
        sessions[9].key().as_str(),
        "then the one acting"
    );
    assert_eq!(first["state"], "acting");
    assert_eq!(first["holdsHelper"], true);
    assert_eq!(sessions_listed[2]["holdsHelper"], false);
    assert_eq!(
        sessions_listed[2]["key"],
        sessions[8].key().as_str(),
        "then newest first"
    );
    assert_eq!(first["host"], "codex");
    assert_eq!(first["hostLabel"], "Codex");
    assert_eq!(first["hostSession"], "worker-9");
    assert_eq!(first["active"], true);
    assert_eq!(first["uncertain"], 0);
    assert_eq!(first["leftovers"], json!({"copies": 0, "plans": 0}));
    assert_eq!(first["waitingFor"], Value::Null);
    assert!(first["name"].as_str().unwrap().starts_with("Codex"));
    drop(holding);

    let listed = host_sessions(
        &client,
        facts(true, atlas_core::time::timestamp() + 2 * 3_600_000_000_000),
    );
    assert_eq!(
        listed.sessions.len(),
        1,
        "only the one with an unknown outcome, hours later"
    );
    assert!(!listed.shown, "one live session speaks of none");
    assert_eq!(listed.holder, None);
    let only = &listed.sessions[0].1;
    assert_eq!(only["key"], idle.key().as_str());
    assert_eq!(only["uncertain"], 1);
    assert_eq!(only["active"], false);
}

#[test]
fn the_agents_commands_no_host_named_are_listed_as_terminal_beside_the_hosts() {
    use crate::host_session::{Host, HostSession, store::note};

    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let output = client.output_dir().unwrap().to_path_buf();
    let session = HostSession::new(Host::Claude, "left").unwrap();
    note(
        &client,
        &session,
        crate::host_session::store::Kind::Other,
        Some(&crate::doing::Doing::new("click")),
        &Ok(json!({"ok": true})),
    )
    .unwrap();
    let now = atlas_core::time::timestamp();
    let rows = [
        json!({"at": (now - 1_000_000_000).to_string(), "operation": "input", "ok": true,
            "actor": "agent", "verb": "click", "app": "Notes", "command": "000000000001"}),
        json!({"at": (now - 2_000_000_000).to_string(), "operation": "input", "ok": true,
            "actor": "agent", "verb": "type", "app": "Opie", "command": "000000000002",
            "session": session.key()}),
    ];
    let log: String = rows.iter().rev().map(|row| format!("{row}\n")).collect();
    fs::write(output.join(activity_log::FILE), log).unwrap();

    let listed = host_sessions(&client, facts(false, now));
    assert!(listed.shown, "a host's session and Terminal make two");
    let names: Vec<&str> = listed
        .sessions
        .iter()
        .map(|(_, entry)| entry)
        .map(|entry| entry["name"].as_str().unwrap())
        .collect();
    assert!(
        names[0].starts_with("Claude Code"),
        "its record was seen last"
    );
    assert_eq!(names[1], "Terminal");
    let terminal = &listed.sessions[1].1;
    assert_eq!(terminal["key"], "");
    assert_eq!(terminal["host"], "none");
    assert_eq!(terminal["state"], "idle");
    assert_eq!(terminal["latest"]["says"], "clicked in Notes");
    assert!(terminal.get("hostSession").is_none());
    assert_eq!(listed.sessions[0].1["latest"]["says"], "typed in Opie");
}

#[test]
fn a_session_on_its_first_command_is_listed_from_its_note() {
    use crate::host_session::{Host, HostSession};

    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let session = HostSession::new(Host::Codex, "first").unwrap();
    let holding = client
        .controller
        .clone()
        .labelled(Some(&session))
        .acquire(true)
        .unwrap();

    let listed = host_sessions(&client, facts(false, atlas_core::time::timestamp()));
    assert_eq!(listed.sessions.len(), 1);
    let entry = &listed.sessions[0].1;
    assert_eq!(entry["key"], session.key().as_str());
    assert_eq!(entry["name"], "Codex");
    assert_eq!(entry["state"], "acting");
    assert!(entry.get("hostSession").is_none());
    assert_eq!(listed.holder.as_deref(), Some(session.key().as_str()));
    drop(holding);

    let listed = host_sessions(&client, facts(false, atlas_core::time::timestamp()));
    assert!(listed.sessions.is_empty(), "gone with its note");
}

#[test]
fn a_session_on_its_first_command_is_named_by_its_host_and_folder_as_its_record_will_be() {
    use crate::host_session::{Host, HostSession, store::note};

    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let first = HostSession::new(Host::Codex, "first")
        .unwrap()
        .in_folder(Some("left"));
    let holding = client
        .controller
        .clone()
        .labelled(Some(&first))
        .acquire(true)
        .unwrap();

    let listed = host_sessions(&client, facts(false, atlas_core::time::timestamp()));
    let entry = &listed.sessions[0].1;
    assert_eq!(entry["name"], "Codex · left");
    assert_eq!(entry["folder"], "left");

    // Another session of that host in that folder: both gain their
    // start times, as two records would.
    let other = HostSession::new(Host::Codex, "other")
        .unwrap()
        .in_folder(Some("left"));
    note(
        &client,
        &other,
        crate::host_session::store::Kind::Other,
        Some(&crate::doing::Doing::new("click")),
        &Ok(json!({"ok": true})),
    )
    .unwrap();
    let listed = host_sessions(&client, facts(false, atlas_core::time::timestamp()));
    let names: BTreeMap<&str, &str> = listed
        .sessions
        .iter()
        .map(|(_, entry)| entry)
        .map(|entry| {
            (
                entry["key"].as_str().unwrap(),
                entry["name"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(names.len(), 2);
    for key in [first.key(), other.key()] {
        assert!(
            names[key.as_str()].starts_with("Codex · left · "),
            "{names:?}"
        );
    }
    assert_ne!(names[first.key().as_str()], names[other.key().as_str()]);
    drop(holding);

    let named = HostSession::new(Host::Named, "release")
        .unwrap()
        .in_folder(Some("left"));
    let holding = client
        .controller
        .clone()
        .labelled(Some(&named))
        .acquire(true)
        .unwrap();
    let listed = host_sessions(&client, facts(false, atlas_core::time::timestamp()));
    let entry = listed
        .sessions
        .iter()
        .map(|(_, entry)| entry)
        .find(|entry| entry["key"] == named.key().as_str())
        .unwrap();
    assert_eq!(
        entry["name"], "release · left",
        "a named session by its label"
    );
    drop(holding);
}

#[test]
fn a_first_commands_name_stays_once_its_record_is_written() {
    use crate::host_session::{Host, HostSession, Instance, store::note};

    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let worked = |session: &HostSession| {
        note(
            &client,
            session,
            crate::host_session::store::Kind::Other,
            Some(&crate::doing::Doing::new("click")),
            &Ok(json!({"ok": true})),
        )
        .unwrap();
    };
    let other = HostSession::new(Host::Codex, "other")
        .unwrap()
        .in_folder(Some("left"));
    worked(&other);
    // This test process stands for the first command: its notes and
    // its record both start when it did.
    let first = HostSession::new(Host::Codex, "first")
        .unwrap()
        .in_folder(Some("left"))
        .begun(Instance::current().map(|process| process.started_ms()));
    let holding = client
        .controller
        .clone()
        .labelled(Some(&first))
        .acquire(true)
        .unwrap();
    let name = |listed: &HostSessions| {
        listed
            .sessions
            .iter()
            .map(|(_, entry)| entry)
            .find(|entry| entry["key"] == first.key().as_str())
            .map(|entry| (entry["name"].clone(), entry["started"].clone()))
            .unwrap()
    };

    let before = name(&host_sessions(
        &client,
        facts(false, atlas_core::time::timestamp()),
    ));
    assert!(before.0.as_str().unwrap().starts_with("Codex · left · "));
    worked(&first);
    let after = name(&host_sessions(
        &client,
        facts(false, atlas_core::time::timestamp()),
    ));
    assert_eq!(after, before);
    drop(holding);
}

#[test]
fn a_session_running_its_first_command_is_listed_acting_by_its_name() {
    use crate::host_session::{Host, HostSession};

    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let agent = HostSession::new(Host::Named, "agent-a")
        .unwrap()
        .in_folder(Some("left"));
    // A command started with `run` lets go of control once sent: no
    // holder note names it, and its session has no record yet.
    let command = client
        .controller
        .clone()
        .labelled(Some(&agent))
        .quarantine_command()
        .unwrap();
    assert!(client.controller.holder_note().is_none());

    let listed = host_sessions(&client, facts(false, atlas_core::time::timestamp()));
    let entry = listed
        .sessions
        .iter()
        .map(|(_, entry)| entry)
        .find(|entry| entry["key"] == agent.key().as_str())
        .expect("listed from its running command's note");
    assert_eq!(entry["name"], "agent-a · left");
    assert_eq!(entry["state"], "acting");
    assert_eq!(entry["ended"], Value::Null);
    assert_eq!(pending(&client.controller).0.commands, 1);
    assert!(first_command_running(
        client.output_dir().ok(),
        &client.controller,
        &[]
    ));

    client.controller.clear_if(&command).unwrap();
    drop(command);
    let listed = host_sessions(&client, facts(false, atlas_core::time::timestamp()));
    assert!(
        listed
            .sessions
            .iter()
            .map(|(_, entry)| entry)
            .all(|entry| entry["key"] != agent.key().as_str()),
        "nothing lists it once its command ends with no record"
    );
}

#[test]
fn a_session_at_work_has_never_ended_whatever_its_record_says() {
    use crate::host_session::{
        Host, HostSession, Instance,
        store::{Kind, note, touch},
    };

    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let first = HostSession::new(Host::Claude, "resumed")
        .unwrap()
        .run_by(Some(Instance::new(i32::MAX, [1, 0])));
    note(
        &client,
        &first,
        Kind::Other,
        Some(&crate::doing::Doing::new("click")),
        &Ok(json!({"ok": true})),
    )
    .unwrap();
    let listed = host_sessions(&client, facts(false, atlas_core::time::timestamp()));
    assert!(listed.sessions.is_empty(), "the process it names is gone");

    // Resumed in a new process, the one this command runs in: its
    // command holds the helper before anything is recorded.
    let parent = nix::unistd::getppid().as_raw();
    let host = atlas_core::host::ancestry::process(parent).unwrap();
    let resumed = HostSession::new(Host::Claude, "resumed")
        .unwrap()
        .run_by(Some(host.instance));
    let holding = client
        .controller
        .clone()
        .labelled(Some(&resumed))
        .acquire(true)
        .unwrap();
    let listed = host_sessions(&client, facts(false, atlas_core::time::timestamp()));
    let entry = &listed.sessions[0].1;
    assert_eq!(entry["state"], "acting");
    assert_eq!(
        (&entry["live"], &entry["ended"], &entry["active"]),
        (&json!(true), &Value::Null, &json!(true))
    );
    drop(holding);

    // Any command of it refreshes its record, a read too.
    touch(&client, &resumed).unwrap();
    let listed = host_sessions(&client, facts(false, atlas_core::time::timestamp()));
    let entry = &listed.sessions[0].1;
    assert_eq!(entry["state"], "idle");
    assert_eq!(
        (&entry["live"], &entry["ended"], &entry["active"]),
        (&json!(true), &Value::Null, &json!(true))
    );
}

#[test]
fn an_ended_session_waits_for_no_recovery() {
    use crate::host_session::{Host, HostSession, store::note};

    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let session = HostSession::new(Host::Codex, "done").unwrap();
    note(
        &client,
        &session,
        crate::host_session::store::Kind::Other,
        Some(&crate::doing::Doing::new("click")),
        &Ok(json!({"ok": true})),
    )
    .unwrap();
    let output = client.output_dir().unwrap().to_path_buf();
    let now = atlas_core::time::timestamp();
    let row = json!({"at": (now - 1_000_000_000).to_string(), "operation": "input",
        "ok": true, "actor": "agent", "verb": "click", "session": session.key()});
    fs::write(output.join(activity_log::FILE), format!("{row}\n")).unwrap();

    let listed = host_sessions(&client, facts(true, now));
    assert_eq!(listed.sessions[0].1["waitingFor"], "recovery");

    let path = output.join(format!("sessions/{}.json", session.key()));
    let mut record: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    record["ended"] = record["lastSeen"].clone();
    // Renamed into place, as every record is written, so status reads
    // see the folder changed.
    let partial = path.with_extension("json.partial");
    fs::write(&partial, record.to_string()).unwrap();
    fs::rename(&partial, &path).unwrap();
    let listed = host_sessions(&client, facts(true, now));
    assert!(listed.sessions.is_empty(), "{:?}", listed.sessions);
}

#[test]
fn ended_sessions_are_neither_listed_nor_counted_as_more() {
    use crate::host_session::{Host, HostSession, store::note};

    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let sessions: Vec<HostSession> = (0..12)
        .map(|n| HostSession::new(Host::Codex, &format!("worker-{n}")).unwrap())
        .collect();
    for session in &sessions {
        note(
            &client,
            session,
            crate::host_session::store::Kind::Other,
            Some(&crate::doing::Doing::new("click")),
            &Ok(json!({"ok": true})),
        )
        .unwrap();
    }
    let folder = client.output_dir().unwrap().join("sessions");
    for session in &sessions[2..] {
        let path = folder.join(format!("{}.json", session.key()));
        let mut record: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        record["ended"] = record["lastSeen"].clone();
        fs::write(&path, record.to_string()).unwrap();
    }

    let listed = host_sessions(&client, facts(false, atlas_core::time::timestamp()));
    assert_eq!(listed.sessions.len(), 2, "ten ended");
    assert_eq!(listed.more, 0);
    assert!(
        listed
            .sessions
            .iter()
            .map(|(_, entry)| entry)
            .all(|entry| entry["live"] == true)
    );
}

#[test]
fn an_overview_with_no_records_has_no_sessions() {
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let listed = host_sessions(&client, facts(false, atlas_core::time::timestamp()));
    assert!(listed.sessions.is_empty() && !listed.shown);
    assert_eq!((listed.more, listed.holder), (0, None));
}

#[test]
fn a_focus_refusal_has_a_plain_reason() {
    let row = json!({"operation": "input", "ok": false, "code": "focus-changed",
        "verb": "type", "app": "TextEdit"});
    let shown = shown(&row, NOW);
    assert_eq!(shown["reason"], "Another app was in front");
    assert_eq!(shown["says"], "didn't type in TextEdit");
}

#[test]
fn a_focus_refusal_atlas_could_not_read_says_so_rather_than_blaming_another_app() {
    let reason = |why: &str| {
        let row = json!({"operation": "input", "ok": false, "code": "focus-changed",
            "verb": "click", "reason": why});
        shown(&row, NOW)["reason"].clone()
    };
    assert_eq!(
        reason("unreadable"),
        "Atlas couldn't read which app was in front"
    );
    for other in ["app", "point"] {
        assert_eq!(reason(other), "Another app was in front", "{other}");
    }
    for partial in [false, true] {
        let unreadable = shown(
            &json!({"operation": "input", "ok": false, "code": "focus-changed",
                "reason": "unreadable", "partial": partial}),
            NOW,
        );
        assert_eq!(
            unreadable["reason"],
            "Atlas couldn't read which app was in front"
        );
        assert_eq!(unreadable["nothingSent"], !partial);
        assert_eq!(unreadable["partial"], partial);
        assert_eq!(unreadable["uncertain"], false);
    }
}

#[test]
fn a_partial_focus_refusal_is_not_nothing_sent_and_is_not_uncertain() {
    let refused = shown(
        &json!({"operation": "input", "ok": false, "code": "focus-changed",
            "verb": "type", "app": "Notes", "partial": true}),
        NOW,
    );
    assert_eq!(refused["ok"], false, "older apps still show it as not done");
    assert_eq!(refused["nothingSent"], false);
    assert_eq!(refused["partial"], true);
    assert_eq!(refused["uncertain"], false);
    assert_eq!(refused["says"], "stopped typing in Notes");

    let whole = shown(
        &json!({"operation": "input", "ok": false, "code": "focus-changed",
            "partial": false}),
        NOW,
    );
    assert_eq!(whole["nothingSent"], true);
    assert_eq!(whole["partial"], false);

    let unknown = shown(
        &json!({"operation": "input", "ok": false, "code": "uncertain", "verb": "click"}),
        NOW,
    );
    assert_eq!(unknown["nothingSent"], false);
    assert_eq!(unknown["partial"], false);
    assert_eq!(unknown["uncertain"], true);
}

fn report(reachable: bool, ready: bool) -> Value {
    json!({
        "ready": ready,
        "nextSteps": ["Run atlas start-input"],
        "capabilities": {"nativeDialogs": {"state": "failed"}},
        "session": {"ok": reachable, "user": {"name": "atlastest"},
            "inputService": {"controlActive": false}},
    })
}

fn row(seconds_ago: u128) -> Row {
    logged(
        json!({"at": (NOW - seconds_ago * 1_000_000_000).to_string(),
        "operation": "input", "ok": true, "actionCount": 1}),
    )
}

fn unresolved(count: usize) -> Pending {
    Pending {
        unresolved: count,
        ..Pending::default()
    }
}

fn mode(report: &Value, lease: bool, pending: usize, activity: &[Row]) -> Value {
    overview(report, lease, unresolved(pending), activity, NOW)["mode"].clone()
}

#[test]
fn a_not_ready_helper_shows_only_valid_display_geometry() {
    let mut report = report(true, false);
    for display in [
        json!({"width": 1e100, "height": 1, "scale": 1}),
        json!({"width": 1, "height": 32769, "scale": 1}),
        json!({"width": 0, "height": 1, "scale": 1}),
        json!({"width": 1, "height": 1, "scale": 9}),
        json!({"width": f64::INFINITY, "height": 1, "scale": 1}),
    ] {
        report["session"]["display"] = display;
        let shown = overview(&report, false, unresolved(0), &[], NOW);
        assert_eq!(shown["state"], "notReady");
        assert!(shown["display"].is_null());
    }
    let display = json!({"width": 32768, "height": 1, "scale": 8});
    report["session"]["display"] = display.clone();
    assert_eq!(
        overview(&report, false, unresolved(0), &[], NOW)["display"],
        display
    );
}

#[test]
fn every_mode_has_one_of_the_states_agent_apps_show() {
    let ready = report(true, true);
    let state = |report: &Value, lease: bool, pending: usize, activity: &[Row]| {
        let summary = overview(report, lease, unresolved(pending), activity, NOW);
        (summary["state"].clone(), summary["label"].clone())
    };

    assert_eq!(
        state(&ready, false, 0, &[row(2)]),
        (json!("working"), json!("Working"))
    );
    assert_eq!(state(&ready, false, 0, &[]), (json!("idle"), json!("Idle")));
    assert_eq!(
        state(&ready, true, 0, &[]),
        (json!("control"), json!("You have control"))
    );
    assert_eq!(
        state(&ready, false, 1, &[]),
        (json!("needsYou"), json!("Needs you"))
    );

    let mut stopped = report(true, false);
    stopped["nextSteps"] = json!([atlas_core::session::START_INPUT]);
    assert_eq!(
        state(&stopped, false, 0, &[]).0,
        "needsYou",
        "Recover fixes it"
    );
    assert_eq!(state(&report(true, false), false, 0, &[]).0, "notReady");
    assert_eq!(state(&report(false, false), false, 0, &[]).0, "notReady");
}

#[test]
fn the_headline_is_the_newest_thing_an_agent_did() {
    let ready = report(true, true);
    let mut save = row(2);
    save.verb = Some("click".into());
    save.app = Some("TextEdit".into());
    save.label = Some("Save".into());
    let mut own = row(1);
    own.actor = Some("viewer".into());

    let summary = overview(&ready, false, unresolved(0), &[own, save], NOW);
    assert_eq!(summary["headline"], "Clicked Save in TextEdit");
    assert_eq!(summary["activity"][1]["says"], "clicked Save in TextEdit");
    assert_eq!(summary["activity"][0]["says"], "sent 1 action");

    let quiet = overview(&ready, false, unresolved(0), &[], NOW);
    assert_eq!(quiet["headline"], quiet["reason"], "nothing done yet");

    let unsure = overview(&ready, false, unresolved(1), &[row(2)], NOW);
    assert_eq!(
        unsure["headline"], unsure["reason"],
        "why it needs the person"
    );
}

#[test]
fn a_stop_shows_until_resumed_but_an_unknown_outcome_comes_first() {
    let mut held = report(true, true);
    held["session"]["inputService"]["held"] = json!(true);

    let summary = overview(&held, false, unresolved(0), &[row(1)], NOW);
    assert_eq!(
        (&summary["mode"], &summary["state"], &summary["label"]),
        (&json!("stopped"), &json!("stopped"), &json!("Stopped"))
    );
    assert_eq!(
        summary["headline"],
        "You stopped the agent. It waits until you resume it"
    );
    assert_eq!(
        mode(&held, true, 0, &[]),
        "controlling",
        "the person may take over"
    );
    assert_eq!(mode(&held, false, 1, &[]), "recovering");
}

#[test]
fn input_failure_after_a_stop_offers_recovery_and_keeps_agents_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let controller = Controller::at(505, dir.path());
    controller.note_stop(true).unwrap();
    let mut held = report(true, true);
    held["session"]["inputService"]["held"] = json!(true);
    assert_eq!(mode(&held, false, 0, &[]), "stopped");

    held["ready"] = json!(false);
    held["nextSteps"] = json!([atlas_core::session::START_INPUT]);
    let summary = overview(&held, false, pending(&controller).0, &[], NOW);
    assert_eq!(summary["mode"], "blocked");
    assert_eq!(summary["state"], "needsYou");
    assert_eq!(summary["recoveryHelps"], true);
    assert!(controller.stop_noted());
    assert_eq!(held["session"]["inputService"]["held"], true);

    held["ready"] = json!(true);
    let recovered = overview(&held, false, pending(&controller).0, &[], NOW);
    assert_eq!(recovered["mode"], "stopped");
    assert_eq!(recovered["recoveryHelps"], false);
    assert!(controller.stop_noted());
    assert_eq!(held["session"]["inputService"]["held"], true);

    controller.note_stop(false).unwrap();
    held["session"]["inputService"]["held"] = json!(false);
    assert_eq!(mode(&held, false, 0, &[]), "observing");
}

#[test]
fn a_permission_failure_after_a_stop_shows_what_must_be_allowed_before_resuming() {
    let dir = tempfile::tempdir().unwrap();
    let controller = Controller::at(505, dir.path());
    controller.note_stop(true).unwrap();
    let mut held = report(true, true);
    held["session"]["inputService"]["held"] = json!(true);
    assert_eq!(mode(&held, false, 0, &[]), "stopped");

    held["ready"] = json!(false);
    held["nextSteps"] = json!(["Turn on Accessibility for Atlas in the helper first."]);
    let summary = overview(&held, false, pending(&controller).0, &[], NOW);
    assert_eq!(summary["mode"], "blocked");
    assert_eq!(summary["state"], "notReady");
    assert_eq!(summary["reason"], held["nextSteps"][0]);
    assert_eq!(summary["recoveryHelps"], false);
    assert!(controller.stop_noted());
    assert_eq!(held["session"]["inputService"]["held"], true);

    held["ready"] = json!(true);
    assert_eq!(mode(&held, false, 0, &[]), "stopped");
}

#[test]
fn an_unknown_outcome_keeps_its_claim_while_recovery_waits_for_a_prerequisite() {
    let dir = tempfile::tempdir().unwrap();
    let controller = Controller::at(505, dir.path());
    drop(controller.quarantine().unwrap());
    let claims = controller.pending().unwrap();
    let mut report = report(true, true);
    let summary = overview(&report, false, pending(&controller).0, &[], NOW);
    assert_eq!(summary["mode"], "recovering");
    assert_eq!(summary["recoveryHelps"], true);

    for step in [
        "Turn on Accessibility for Atlas in the helper first.",
        "Allow Screen Recording for Atlas in the helper first.",
        "Switch back to your own account without logging the helper out.",
    ] {
        report["ready"] = json!(false);
        report["nextSteps"] = json!([step]);
        let summary = overview(&report, false, pending(&controller).0, &[], NOW);
        assert_eq!(summary["mode"], "recovering");
        assert_eq!(summary["state"], "needsYou");
        assert_eq!(summary["pending"], 1);
        assert_eq!(summary["reason"], step);
        assert_eq!(summary["recoveryHelps"], false);
        assert_eq!(controller.pending().unwrap(), claims);
    }

    report["nextSteps"] = json!([atlas_core::session::START_INPUT]);
    let summary = overview(&report, false, pending(&controller).0, &[], NOW);
    assert_eq!(summary["mode"], "recovering");
    assert_eq!(summary["recoveryHelps"], true);
    assert_eq!(controller.pending().unwrap(), claims);

    report["ready"] = json!(true);
    assert_eq!(mode(&report, false, 1, &[]), "recovering");
    controller.clear().unwrap();
    assert_eq!(
        overview(&report, false, pending(&controller).0, &[], NOW)["mode"],
        "observing"
    );
}

#[test]
fn an_idle_headline_says_what_was_done_last() {
    let mut save = row(60);
    save.verb = Some("click".into());
    save.label = Some("Save".into());

    let summary = overview(&report(true, true), false, unresolved(0), &[save], NOW);
    assert_eq!(summary["state"], "idle");
    assert_eq!(summary["headline"], "Last: clicked Save");
}

#[test]
fn input_that_recover_restarts_is_offered_as_recover_not_a_command() {
    let mut stopped = report(true, false);
    stopped["nextSteps"] = json!([atlas_core::session::START_INPUT]);
    let summary = overview(&stopped, false, unresolved(0), &[], NOW);
    assert_eq!(summary["mode"], "blocked");
    assert_eq!(summary["recoverable"], true);
    assert!(!summary["reason"].as_str().unwrap().contains("atlas "));

    let mut settings = report(true, false);
    settings["nextSteps"] = json!(["Turn on Accessibility for Atlas in the helper first."]);
    let summary = overview(&settings, false, unresolved(0), &[], NOW);
    assert_eq!(summary["recoverable"], false);
    assert_eq!(summary["reason"], settings["nextSteps"][0]);
}

#[test]
fn modes_follow_reachability_uncertainty_readiness_and_control() {
    let ready = report(true, true);
    assert_eq!(mode(&report(false, false), false, 0, &[]), "unavailable");
    assert_eq!(
        mode(&ready, true, 1, &[]),
        "recovering",
        "uncertainty first"
    );
    assert_eq!(mode(&report(true, false), false, 0, &[]), "blocked");
    assert_eq!(mode(&ready, true, 0, &[]), "controlling");
    assert_eq!(mode(&ready, false, 0, &[row(2)]), "agent");
    assert_eq!(mode(&ready, false, 0, &[row(30)]), "observing");

    let mut own = row(1);
    own.actor = Some("viewer".into());
    let mut restart = row(1);
    restart.operation = Some(Op::Restart);

    assert_eq!(
        mode(&ready, false, 0, &[own.clone(), restart, row(30)]),
        "observing",
        "the person's input and recovery are not an agent"
    );
    assert_eq!(mode(&ready, false, 0, &[own, row(2)]), "agent");

    let mut native = report(true, true);
    native["session"]["inputService"]["controlActive"] = json!(true);
    assert_eq!(mode(&native, false, 0, &[]), "agent");

    let working = Pending {
        in_flight: 1,
        ..Pending::default()
    };

    assert_eq!(
        overview(&ready, false, working, &[], NOW)["mode"],
        "agent",
        "work in progress is not an unknown outcome"
    );
    assert_eq!(
        overview(&ready, true, working, &[], NOW)["mode"],
        "controlling"
    );
    assert_eq!(
        overview(&report(true, false), false, working, &[], NOW)["mode"],
        "agent",
        "an input start or upgrade in progress is not a blocked helper"
    );

    let blocked = overview(&report(true, false), false, unresolved(0), &[], NOW);
    assert_eq!(blocked["reason"], "Run atlas start-input");
    assert_eq!(
        overview(&ready, false, unresolved(0), &[row(30)], NOW)["activity"][0]["ageSeconds"],
        30
    );
}

#[test]
fn recovery_says_it_waits_for_a_running_command() {
    let ready = report(true, true);
    let waiting = Pending {
        unresolved: 1,
        in_flight: 1,
        commands: 1,
    };

    let shown = overview(&ready, false, waiting, &[], NOW);
    assert_eq!(shown["mode"], "recovering");
    assert_eq!(shown["commands"], 1);
    assert_eq!(shown["recoveryHelps"], false, "recovery waits for it");
    assert_eq!(
        overview(&ready, false, unresolved(1), &[], NOW)["recoveryHelps"],
        true
    );
    assert_eq!(
        shown["reason"],
        "An action's outcome is unknown; recovery waits for the running command to end"
    );
    assert_eq!(
        overview(&ready, false, unresolved(1), &[], NOW)["reason"],
        "An action's outcome is unknown; recover before taking control",
        "without a running command recovery can go ahead"
    );
}

#[test]
fn control_says_a_command_is_still_running() {
    let ready = report(true, true);
    let running = Pending {
        in_flight: 1,
        commands: 1,
        ..Pending::default()
    };
    let input = Pending {
        in_flight: 1,
        ..Pending::default()
    };

    let shown = overview(&ready, true, running, &[], NOW);
    assert_eq!(shown["mode"], "controlling");
    assert_eq!(
        shown["reason"],
        "You have control. A command an agent started is still running"
    );
    assert_eq!(
        overview(&ready, true, input, &[], NOW)["reason"],
        "You have control. The agent waits",
        "the person's own input under way is no command"
    );
    assert_eq!(
        overview(&ready, false, running, &[], NOW)["reason"],
        "Work is in progress in the helper"
    );
}

#[test]
fn a_silent_helper_is_explained_without_commands() {
    let mut silent = report(false, false);
    silent["absence"] = json!("loggedOut");
    silent["account"] = json!("atlas");
    let logged_out = overview(&silent, false, unresolved(1), &[], NOW);
    assert_eq!(logged_out["mode"], "loggedOut", "before any recovery");
    assert_eq!(logged_out["account"], "atlas");

    silent["absence"] = json!("missing");
    assert_eq!(mode(&silent, false, 0, &[]), "unavailable");

    for absence in [json!("missing"), Value::Null] {
        silent["absence"] = absence;
        let reason = overview(&silent, false, unresolved(0), &[], NOW)["reason"].clone();
        assert!(!reason.as_str().unwrap().contains("atlas "), "{reason}");
    }
}

#[test]
fn older_and_partial_rows_keep_their_values_when_ordered_by_time() {
    let dir = tempfile::tempdir().unwrap();
    let log = [
        // A row with no outcome, actor or step: from before any of them.
        r#"{"at":"40000000000","operation":"run"}"#,
        // Whole-number milliseconds and a field no build reads.
        r#"{"at":"50000000000","operation":"input","ok":true,"elapsedMs":12,"actionCount":3,"verb":"key","label":"⌘S","app":"TextEdit","extra":{"x":1}}"#,
        r#"{"operation":7}"#,
        "not json",
        r#"{"at":"soon","operation":"screenshot","ok":false,"code":"permission","actor":"viewer","capture":"1-capture.png"}"#,
        r#"{"at":"90000000000","operation":"input","ok":false,"code":"focus-changed","reason":"sheet","partial":true,"verb":"type","session":"0123456789ab","command":"c1"}"#,
        r#"{"at":"95000000000","operation":"input","ok":null,"started":true,"verb":"type","command":"c2","task":"ba9876543210"}"#,
        r#"{"at":"99000000000","operation":"run","ok":false,"code":"uncertain","verb":"open","app":"Calculator","command":"c3"}"#,
    ]
    .join("\n");
    fs::write(dir.path().join(activity_log::FILE), format!("{log}\n")).unwrap();
    let rows = activity_log::recent(dir.path(), 10);
    let shown: Vec<String> = rows
        .iter()
        .map(|row| json!(super::shown(row, NOW, Called::Helper)).to_string())
        .collect();
    assert_eq!(
        shown,
        [
            r#"{"actionCount":null,"actor":"agent","ageSeconds":1,"app":"Calculator","bundleId":null,"capture":null,"id":"436d0e30331dd417","label":null,"nothingSent":false,"ok":false,"operation":"run","partial":false,"reason":"It may not have finished","says":"couldn't open Calculator","session":null,"started":false,"uncertain":true,"verb":"open"}"#,
            r#"{"actionCount":null,"actor":"agent","ageSeconds":5,"app":null,"bundleId":null,"capture":null,"id":"78ca8deb5a96fe76","label":null,"nothingSent":false,"ok":true,"operation":"input","partial":false,"reason":null,"says":"running a command…","session":null,"started":true,"uncertain":false,"verb":"type"}"#,
            r#"{"actionCount":null,"actor":"agent","ageSeconds":10,"app":null,"bundleId":null,"capture":null,"id":"182c45e5106ca226","label":null,"nothingSent":false,"ok":false,"operation":"input","partial":true,"reason":"A sheet was open over the window","says":"stopped typing","session":"0123456789ab","started":false,"uncertain":false,"verb":"type"}"#,
            r#"{"actionCount":3,"actor":"agent","ageSeconds":50,"app":"TextEdit","bundleId":null,"capture":null,"id":"355e7aff1bb0ef3c","label":"⌘S","nothingSent":false,"ok":true,"operation":"input","partial":false,"reason":null,"says":"pressed ⌘S in TextEdit","session":null,"started":false,"uncertain":false,"verb":"key"}"#,
            r#"{"actionCount":null,"actor":"agent","ageSeconds":60,"app":null,"bundleId":null,"capture":null,"id":"6f5d59054d040875","label":null,"nothingSent":false,"ok":false,"operation":"run","partial":false,"reason":null,"says":"couldn't run a command","session":null,"started":false,"uncertain":false,"verb":null}"#,
            r#"{"actionCount":null,"actor":"viewer","ageSeconds":null,"app":null,"bundleId":null,"capture":"1-capture.png","id":"07e383625bdf0af1","label":null,"nothingSent":false,"ok":false,"operation":"screenshot","partial":false,"reason":"The helper can't record the screen","says":"couldn't take a screenshot","session":null,"started":false,"uncertain":false,"verb":null}"#,
        ]
    );
}

#[test]
fn an_incomplete_job_inventory_is_never_shown_as_no_jobs() {
    let mut ready = report(true, true);
    ready["session"]["daemon"] = json!({"jobs":
        {"running": 0, "launching": 0, "unresolved": 0, "incomplete": true}});
    assert_eq!(
        overview(&ready, false, unresolved(0), &[], NOW)["jobs"],
        json!({"running": 0, "launching": 0, "unresolved": 0, "incomplete": true})
    );
    for incomplete in [json!(false), json!("yes"), Value::Null] {
        ready["session"]["daemon"]["jobs"]["incomplete"] = incomplete;
        assert!(
            overview(&ready, false, unresolved(0), &[], NOW)["jobs"]
                .get("incomplete")
                .is_none()
        );
    }
}

#[test]
fn the_overview_counts_running_jobs() {
    let mut ready = report(true, true);
    assert_eq!(
        overview(&ready, false, unresolved(0), &[], NOW)["jobs"],
        json!({"running": 0, "launching": 0, "unresolved": 0})
    );
    ready["session"]["daemon"] = json!({"jobs": {"running": 3, "launching": 1, "unresolved": 2}});
    assert_eq!(
        overview(&ready, false, unresolved(0), &[], NOW)["jobs"],
        json!({"running": 3, "launching": 1, "unresolved": 2})
    );
    let refused = logged(json!({"ok": false, "code": "job", "operation": "job"}));
    assert_eq!(
        reason(&refused, Called::Helper).as_deref(),
        Some("A background job was refused")
    );
    let refused = logged(json!({"ok": false, "code": "collect", "operation": "collect"}));
    assert_eq!(
        reason(&refused, Called::Helper).as_deref(),
        Some("A file could not be collected")
    );
}

#[test]
fn candidate_collection_and_projection_share_one_bounded_process_batch() {
    use crate::host_session::{
        Host, HostSession, Instance,
        store::{Kind, note},
    };
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let own = HostSession::new(Host::Claude, "root")
        .unwrap()
        .run_by(Instance::current());
    note(
        &client,
        &own,
        Kind::Other,
        Some(&crate::doing::Doing::new("click")),
        &Ok(json!({"ok": true})),
    )
    .unwrap();
    let controller = client.controller.clone().labelled(Some(&own));
    let hold = controller.acquire(true).unwrap();
    let ((reading, entries), samples) = atlas_core::process::measure_states(|| {
        let reading = SessionReading::collect_with(
            client.output_dir().ok(),
            &client.controller,
            |_, instances| {
                crate::host_session::liveness::Snapshot::sample(instances, |instance| {
                    instance.state()
                })
            },
        )
        .unwrap();
        let entries = reading.entries(facts(false, atlas_core::time::timestamp()));
        (reading, entries)
    });
    assert_eq!(samples, 1, "the holder and record share one exact identity");
    assert_eq!(entries[0]["state"], "acting");
    assert!(reading.processes.running(own.process().unwrap()));
    drop(hold);
}

#[test]
fn an_ended_causer_is_visible_without_being_live() {
    use crate::host_session::{
        Host, HostSession, Instance,
        store::{Kind, note},
    };
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let own = HostSession::new(Host::Codex, "gone")
        .unwrap()
        .run_by(Some(Instance::new(i32::MAX, [1, 0])));
    note(
        &client,
        &own,
        Kind::Other,
        Some(&crate::doing::Doing::new("click")),
        &Ok(json!({"ok": true})),
    )
    .unwrap();
    drop(
        client
            .controller
            .clone()
            .labelled(Some(&own))
            .quarantine()
            .unwrap(),
    );
    let listed = host_sessions(&client, facts(true, atlas_core::time::timestamp()));
    let entry = &listed.sessions[0].1;
    assert!(entry["ended"].is_number());
    assert_eq!(entry["live"], false);
    assert_eq!(entry["active"], false);
    assert_eq!(entry["state"], "needsYou");
    assert_eq!(entry["uncertain"], 1);
    assert_eq!(entry["holdsHelper"], false);
}

fn surviving_work(explicit: bool) {
    use crate::host_session::{
        Host, HostSession, Instance,
        store::{Kind, note},
    };
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let process = Instance::new(i32::MAX, [1, 0]);
    let own = HostSession::new(Host::Codex, "gone")
        .unwrap()
        .run_by(Some(process));
    note(
        &client,
        &own,
        Kind::Other,
        Some(&crate::doing::Doing::new("run")),
        &Ok(json!({"ok": true})),
    )
    .unwrap();
    let output = client.output_dir().unwrap();
    if explicit {
        let path = output.join("sessions").join(format!("{}.json", own.key()));
        let mut record: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        record["ended"] = json!(123);
        fs::write(path, serde_json::to_vec(&record).unwrap()).unwrap();
    }
    let controller = client.controller.clone().labelled(Some(&own));
    let claim = controller.quarantine_command().unwrap();
    let read = || {
        SessionReading::collect_with(
            client.output_dir().ok(),
            &client.controller,
            |_, instances| {
                crate::host_session::liveness::Snapshot::sample(instances, |instance| {
                    instance.state()
                })
            },
        )
        .unwrap()
    };
    let reading = read();
    let facts = facts(false, atlas_core::time::timestamp());
    let entries = reading.entries(facts);
    let entry = entries
        .iter()
        .find(|entry| entry["key"] == own.key().as_str())
        .unwrap();
    assert_eq!(entry["state"], "acting");
    assert_eq!(entry["live"], !explicit);
    assert_eq!(entry["active"], !explicit);
    assert_eq!(entry["workInProgress"], true);
    assert_eq!(entry["holdsHelper"], false);
    assert_eq!(
        entry["ended"],
        if explicit { json!(123) } else { Value::Null }
    );
    let activity = crate::host_session::activity::list(
        &client,
        Some(&own),
        crate::host_session::activity::Scope::Own,
        10,
    )
    .unwrap();
    assert_eq!(activity["session"]["ended"], entry["ended"]);
    assert_eq!(activity["session"]["live"], !explicit);
    let records: Vec<_> = reading
        .seen
        .iter()
        .map(|seen| seen.record.clone())
        .collect();
    let history = crate::session_view::HistorySource {
        records: &records,
        rows: &[],
        captures: &Default::default(),
        copies: &Default::default(),
        tasks: &[],
        now: atlas_core::time::now_ms(),
    }
    .history_with(&reading.processes, |key| reading.work(key, facts));
    assert_eq!(history[0]["endedAt"], entry["ended"]);
    drop(claim);
    let reading = read();
    let entries = reading.entries(facts);
    assert!(
        !entries
            .iter()
            .any(|entry| entry["key"] == own.key().as_str())
    );
    assert!(
        controller
            .pending_causes()
            .unwrap()
            .iter()
            .any(|cause| cause.session.as_ref() == Some(own.key()))
    );
}

#[test]
fn a_gone_host_stays_live_while_its_verified_command_runs() {
    surviving_work(false);
}

#[test]
fn an_explicit_end_retains_surviving_work_without_reviving() {
    surviving_work(true);
}

#[test]
fn a_verified_idle_host_does_not_expire_while_it_runs() {
    use crate::host_session::{Host, HostSession, Instance, record::Record};
    let own = HostSession::new(Host::Codex, "idle")
        .unwrap()
        .run_by(Instance::current());
    let record = Record::new(&own, 1, None);
    for state in [
        atlas_core::process::State::Running,
        atlas_core::process::State::Stopped,
    ] {
        let processes = crate::host_session::liveness::Snapshot::sample(own.process(), |_| state);
        let scene = crate::session_view::Scene {
            rows: &[],
            processes: &processes,
            holder: None,
            waiting: &[],
            running: &[],
            causes: &[],
            pending: false,
            agent_holds: false,
            now: atlas_core::time::timestamp(),
            called: crate::overview::Called::Helper,
        };
        let (shown, lifetime) = scene.project(&record);
        assert!(shown.live && shown.relevant());
        assert_eq!(shown.state, crate::session_view::SessionState::Idle);
        assert!(!lifetime.active);
        assert_eq!(lifetime.ended, None);
    }
}

#[test]
fn marker_contention_preserves_a_gone_hosts_verified_running_work() {
    use crate::{
        host_session::{
            Host, HostSession, Instance, liveness::Snapshot, record::Record, store::Store,
        },
        session_view::HistorySource,
    };

    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let old = Instance::new(i32::MAX, [1, 0]);
    let own = HostSession::new(Host::Codex, "running")
        .unwrap()
        .run_by(Some(old));
    Store::at(client.output_dir().unwrap())
        .update(&own, atlas_core::time::now_ms(), &client.controller, |_| {})
        .unwrap();
    let controller = client.controller.clone().labelled(Some(&own));
    let claim = controller.quarantine_command().unwrap();
    let lock_path = fs::read_dir(directory.path().join("state"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().ends_with(".state.lock"))
        .unwrap();
    let lock = atlas_core::files::LockFile(fs::File::open(lock_path).unwrap());
    atlas_core::files::lock_within(&lock, atlas_core::files::Lock::Exclusive, Duration::ZERO)
        .expect("the marker lock is available");
    let read = || {
        SessionReading::collect_with(
            client.output_dir().ok(),
            &client.controller,
            |_, instances| {
                Snapshot::sample(instances, |instance| {
                    if instance == old {
                        atlas_core::process::State::Gone
                    } else {
                        atlas_core::process::State::Running
                    }
                })
            },
        )
        .unwrap()
    };
    let reading = read();
    let now = atlas_core::time::timestamp();
    let facts = facts(false, now);
    let entries = reading.entries(facts);
    let entry = entries
        .iter()
        .find(|entry| entry["key"] == own.key().as_str())
        .unwrap();
    assert_eq!(entry["state"], "acting");
    assert_eq!(entry["live"], true);
    assert_eq!(entry["active"], true);
    assert_eq!(entry["workInProgress"], true);
    assert_eq!(entry["ended"], Value::Null);
    let records: Vec<Record> = reading
        .seen
        .iter()
        .map(|seen| seen.record.clone())
        .collect();
    let history = HistorySource {
        records: &records,
        rows: &[],
        captures: &Default::default(),
        copies: &Default::default(),
        tasks: &[],
        now: u64::try_from(now / 1_000_000).unwrap(),
    }
    .history_with(&reading.processes, |key| reading.work(key, facts));
    assert_eq!(history[0]["endedAt"], Value::Null);
    drop(claim);
    assert!(read().entries(facts).is_empty());
    drop(lock);
}

// Legacy JSON fixtures enter the typed core through this test-only adapter.
fn overview(report: &Value, lease: bool, pending: Pending, activity: &[Row], now: u128) -> Value {
    let mut diagnosis = atlas_core::session::diagnosis(report["session"].clone(), 502);
    diagnosis.ready = report["ready"] == true;
    diagnosis.first_step = report["nextSteps"][0]
        .as_str()
        .unwrap_or("The helper is not ready")
        .into();
    diagnosis.value = report.clone();
    let absence = match report["absence"].as_str() {
        Some("loggedOut") => Some(atlas_core::session::Absence::LoggedOut(String::new())),
        Some("missing") => Some(atlas_core::session::Absence::Missing),
        _ => None,
    };
    let doctor = crate::capability::Doctor {
        diagnosis,
        native: crate::capability::NativeState::Failed,
        absence,
        vm: None,
    };
    super::overview(&doctor, lease, pending, activity, now).value
}

#[test]
fn overview_decisions_survive_a_tampered_doctor_projection() {
    let mut diagnosis = atlas_core::session::diagnosis(json!({"ok": true}), 502);
    diagnosis.ready = false;
    diagnosis.first_step = atlas_core::session::Guidance::StartInput;
    let mut doctor = crate::capability::Doctor {
        diagnosis,
        native: crate::capability::NativeState::Failed,
        absence: None,
        vm: None,
    };
    doctor.diagnosis.value["ready"] = json!(true);
    doctor.diagnosis.value["nextSteps"] = json!(["invented guidance"]);
    doctor.diagnosis.value["session"]["ok"] = json!(false);
    doctor.diagnosis.value["capabilities"]["nativeDialogs"]["state"] = json!("passed");
    let summary = super::overview(&doctor, false, Pending::default(), &[], NOW);
    assert_eq!(summary.state, State::NeedsYou);
    assert_eq!(summary.value["mode"], "blocked");
    assert_eq!(summary.value["nativeDialogs"], "failed");
    assert_eq!(summary.value["recoverable"], true);
    assert_eq!(
        summary.value["reason"],
        "Mouse and keyboard stopped in the helper. Recover starts them again."
    );
    let mut summary = summary;
    summary.value["mode"] = json!("agent");
    summary.value["pending"] = json!(1);
    let facts = SessionFacts::of(&summary, NOW);
    assert!(!facts.pending);
    assert!(!facts.agent_holds);
}

#[test]
fn externally_supplied_recovery_words_keep_the_existing_recovery_decision() {
    let diagnosis = atlas_core::session::diagnosis(
        json!({
            "ok": true,
            "sessionProof": {"error": atlas_core::session::START_INPUT},
            "permissions": {"screenCapture": true}
        }),
        502,
    );
    assert_eq!(
        diagnosis.value["nextSteps"][0],
        atlas_core::session::START_INPUT
    );
    assert!(matches!(
        diagnosis.first_step,
        atlas_core::session::Guidance::StartInput
    ));
    let mut doctor = crate::capability::Doctor {
        diagnosis,
        native: crate::capability::NativeState::Unknown,
        absence: None,
        vm: None,
    };
    doctor.diagnosis.value["nextSteps"] = json!(["different words"]);
    assert_eq!(
        super::overview(&doctor, false, Pending::default(), &[], NOW).state,
        State::NeedsYou
    );
}

fn pending_counts(controller: &Controller) -> (usize, usize, usize) {
    let (pending, total) = pending(controller);
    (total, pending.unresolved, pending.in_flight)
}

#[test]
fn reporting_pending_claims_never_settles_them_or_admits_control() {
    let directory = tempfile::tempdir().unwrap();
    let controller = Controller::at(505, directory.path());
    let observer = Controller::at(505, directory.path());
    let report = |expected| {
        let before = fs::read(controller.marker_path()).ok();
        assert_eq!(pending_counts(&observer), expected);
        assert_eq!(fs::read(controller.marker_path()).ok(), before);
    };

    report((0, 0, 0));
    let abandoned = controller.quarantine().unwrap();
    let generation = abandoned.to_string();
    report((1, 0, 1));
    assert!(observer.unresolved().unwrap().is_empty());
    assert_eq!(observer.acquire(false).unwrap_err().code, "uncertain");

    drop(abandoned);
    report((1, 1, 0));
    assert_eq!(observer.unresolved().unwrap(), vec![generation.clone()]);
    assert_eq!(observer.acquire(false).unwrap_err().code, "uncertain");

    let working = controller.quarantine().unwrap();
    report((2, 1, 1));
    assert_eq!(observer.unresolved().unwrap(), vec![generation.clone()]);
    controller.clear_if(&working).unwrap();
    drop(working);
    report((1, 1, 0));
    assert_eq!(observer.pending().unwrap(), vec![generation]);
    assert_eq!(observer.acquire(false).unwrap_err().code, "uncertain");

    controller.clear().unwrap();
    report((0, 0, 0));
    assert!(observer.acquire(false).is_ok());
}

#[test]
fn reporting_empty_legacy_and_malformed_markers_preserves_their_contents() {
    let directory = tempfile::tempdir().unwrap();
    let controller = Controller::at(505, directory.path());
    for (contents, generations) in [
        ("[]", vec![]),
        ("not JSON", vec!["legacy-unknown"]),
        (
            r#"["1234.legacy","5678.legacy"]"#,
            vec!["1234.legacy", "5678.legacy"],
        ),
    ] {
        fs::write(controller.marker_path(), contents).unwrap();
        assert_eq!(
            pending_counts(&controller),
            (generations.len(), generations.len(), 0)
        );
        assert_eq!(controller.pending().unwrap(), generations);
        assert_eq!(controller.unresolved().unwrap(), generations);
        assert_eq!(
            fs::read_to_string(controller.marker_path()).unwrap(),
            contents
        );
        assert_eq!(controller.acquire(false).unwrap_err().code, "uncertain");
    }
}

#[test]
fn unreadable_markers_and_unopenable_locks_are_reported_as_unresolved() {
    for marker_fails in [true, false] {
        let directory = tempfile::tempdir().unwrap();
        let controller = Controller::at(505, directory.path());
        let blocked = if marker_fails {
            controller.marker_path()
        } else {
            controller.marker_lock_path()
        };
        fs::create_dir(blocked).unwrap();
        assert!(controller.pending().is_err());
        assert!(controller.unresolved().is_err());
        assert_eq!(pending_counts(&controller), (1, 1, 0));
        assert!(blocked.is_dir());
    }
}

#[test]
fn the_overview_says_the_helpers_sound_only_as_its_daemon_did() {
    let mut ready = report(true, true);
    assert_eq!(
        overview(&ready, false, unresolved(0), &[], NOW)["sound"],
        Value::Null
    );

    let sound = json!({"helperSound": "muted", "reason": null, "wanted": true});
    ready["session"]["sound"] = sound.clone();
    assert_eq!(
        overview(&ready, false, unresolved(0), &[], NOW)["sound"],
        sound
    );
}

#[test]
fn only_the_persons_rows_name_the_account_and_say_a_browsers_action_on_its_site() {
    let row = Row::parse(&json!({"at": "1", "operation": "input", "ok": true,
        "actor": "agent", "verb": "click", "label": "Merge", "app": "Google Chrome",
        "account": {"name": "github.com",
            "key": {"kind": "site", "id": "github.com", "browser": "com.google.Chrome"}},
        "allowed": "task"}))
    .unwrap();

    let anyone = serde_json::to_value(activity::shown(&row, 1, Called::Helper)).unwrap();
    assert!(anyone.get("account").is_none() && anyone.get("allowed").is_none());
    assert_eq!(anyone["says"], "clicked Merge in Google Chrome");

    let person = serde_json::to_value(shown_to_person(&row, 1, Called::Helper)).unwrap();
    assert_eq!(person["says"], "clicked Merge on github.com");
    assert_eq!(person["app"], "Google Chrome");
    assert_eq!(person["allowed"], "task");
    assert_eq!(
        person["account"],
        json!({"name": "github.com",
            "key": {"kind": "site", "id": "github.com", "browser": "com.google.Chrome"}})
    );

    // An app account keeps the app's name in its words.
    let slack = Row::parse(&json!({"at": "1", "operation": "input", "ok": true,
        "verb": "click", "label": "Send", "app": "Slack",
        "account": {"name": "Slack", "key": {"kind": "app", "id": "com.tinyspeck.slackmacgap"}},
        "allowed": "trusted"}))
    .unwrap();
    let person = serde_json::to_value(shown_to_person(&slack, 1, Called::Helper)).unwrap();
    assert_eq!(person["says"], "clicked Send in Slack");
    assert_eq!(person["allowed"], "trusted");
}

#[test]
fn typing_in_a_listed_site_is_said_on_the_site_to_the_person_alone() {
    let site = json!({"name": "github.com",
        "key": {"kind": "site", "id": "github.com", "browser": "com.google.Chrome"}});
    let typed = Row::parse(&json!({"at": "1", "operation": "input", "ok": true,
        "verb": "type", "app": "Google Chrome", "account": site}))
    .unwrap();
    assert_eq!(
        shown_to_person(&typed, 1, Called::Helper).says,
        "typed on github.com"
    );
    assert_eq!(
        activity::shown(&typed, 1, Called::Helper).says,
        "typed in Google Chrome"
    );

    let stopped = Row::parse(&json!({"at": "1", "operation": "input", "ok": false,
        "code": "focus-changed", "partial": true, "verb": "type",
        "app": "Google Chrome", "account": site}))
    .unwrap();
    assert_eq!(
        shown_to_person(&stopped, 1, Called::Helper).says,
        "stopped typing on github.com"
    );
    assert_eq!(
        activity::shown(&stopped, 1, Called::Helper).says,
        "stopped typing in Google Chrome"
    );
}

#[test]
fn the_console_name_is_reused_for_fifteen_seconds() {
    assert_eq!(CONSOLE_NAME.fresh_for(), Duration::from_secs(15));
}

#[test]
fn a_vm_desktops_overview_gives_its_one_refusal_never_the_helpers_troubleshooting() {
    let dir = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(dir.path(), Some("main"));
    let refused = client.unreachable();
    let doctor = crate::capability::Doctor::unreached(json!(refused), client.unreachable());

    let shown = super::overview(&doctor, false, unresolved(0), &[], NOW).value;

    assert_eq!(shown["mode"], "unavailable");
    assert_eq!(shown["reason"], json!(refused.error));
}

#[test]
fn a_vms_mode_comes_from_its_guests_own_stop_never_from_proof() {
    let dir = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(dir.path(), None);
    let live = |stop: &str| {
        json!({"ok": true, "proven": false,
            "keeper": {"live": true, "report": {"stop": {"state": "unknown"}}},
            "guest": {"ok": true, "stop": {"state": stop}}})
    };
    let shown = |status: Value| {
        let doctor = crate::capability::Doctor::vm(status, client.unreachable());
        assert!(!doctor.diagnosis.ready);
        super::overview(&doctor, false, unresolved(0), &[], NOW).value
    };

    let stopped = shown(live("stopped"));
    assert_eq!(stopped["mode"], "stopped");
    assert_eq!(stopped["state"], "stopped");

    let clear = shown(live("clear"));
    assert_eq!(clear["mode"], "unavailable");
    assert_eq!(clear["reason"], json!(client.unreachable().error));

    let from_keeper = shown(json!({"ok": true, "proven": false,
        "keeper": {"live": false, "why": "The guest fell silent.",
            "report": {"stop": {"state": "stopped"}}},
        "guest": {"ok": false, "code": "transport"}}));
    assert_eq!(
        from_keeper["mode"], "stopped",
        "the last report the keeper read"
    );

    let silent = shown(json!({"ok": true, "proven": false,
        "keeper": {"live": false, "why": "The guest fell silent.",
            "report": {"stop": {"state": "unknown"}}},
        "guest": {"ok": false}}));
    assert_eq!(silent["mode"], "unavailable");
    assert_eq!(silent["reason"], "The guest fell silent.");

    let unreached = shown(json!(
        client
            .unreachable()
            .with("why", json!("work's session keeper is not running"))
    ));
    assert_eq!(unreached["mode"], "unavailable");
    assert_eq!(unreached["reason"], "work's session keeper is not running");
}

#[test]
fn a_vm_an_update_is_still_handing_over_says_so_as_its_reason() {
    let dir = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(dir.path(), None);
    let stopped = json!({"ok": true, "proven": false,
        "keeper": {"live": true, "report": {"stop": {"state": "stopped"}}},
        "guest": {"ok": true, "stop": {"state": "stopped"}}});
    let why = "An Atlas update is still handing work's session to the new build; run atlas \
               update again.";

    let doctor = crate::capability::Doctor::vm(stopped.clone(), client.unreachable())
        .handing_over(Some(why.to_owned()));
    let shown = super::overview(&doctor, false, unresolved(0), &[], NOW).value;

    assert_eq!(shown["mode"], "unavailable");
    assert_eq!(shown["reason"], why);
    let doctor = crate::capability::Doctor::vm(stopped, client.unreachable()).handing_over(None);
    let shown = super::overview(&doctor, false, unresolved(0), &[], NOW).value;
    assert_eq!(shown["mode"], "stopped", "none under way");
}

#[test]
fn a_vms_overview_says_its_guests_work_and_whether_any_may_still_run_once_proven() {
    let dir = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(dir.path(), None);
    let status = |proven: bool, jobs: Value, leftovers: &str| {
        json!({"ok": true, "proven": proven, "proof": {"input": true},
            "keeper": {"live": true},
            "guest": {"ok": true, "stop": {"state": "clear"},
                "permissions": {"screenCapture": true}},
            "stop": {"state": "clear"},
            "work": {"state": "running", "jobs": jobs, "changes": 1, "supervisors": 0},
            "leftovers": leftovers})
    };
    let shown = |status: Value| {
        let doctor = crate::capability::Doctor::vm(status, client.unreachable());
        super::overview(&doctor, false, unresolved(0), &[], NOW).value
    };

    let running = shown(status(true, json!(2), "running"));
    let unknown = shown(status(true, json!("unknown"), "unknown"));
    let none = shown(status(true, json!(0), "none"));
    let unproven = shown(status(false, json!(2), "running"));

    assert_eq!(running["guest"]["leftovers"], "running", "{running}");
    assert_eq!(running["guest"]["work"]["jobs"], 2);
    assert_eq!(running["guest"]["stop"]["state"], "clear");
    assert_eq!(
        running["jobs"],
        json!({"running": 2, "launching": 0, "unresolved": 0})
    );
    let reason = running["reason"].as_str().unwrap();
    assert!(
        reason.ends_with("Work an agent started is still running there."),
        "{reason}"
    );
    assert_eq!(unknown["jobs"]["incomplete"], true, "{unknown}");
    assert!(
        unknown["reason"]
            .as_str()
            .unwrap()
            .ends_with("Whether work an agent started still runs there is not known."),
        "{unknown}"
    );
    assert_eq!(none["reason"], json!(client.unreachable().error), "{none}");
    assert_eq!(
        unproven["reason"],
        json!(client.unreachable().error),
        "nothing said of work before its proof"
    );
}

#[test]
fn a_reached_vm_whose_work_may_still_run_offers_the_persons_stop_and_one_with_none_need_not() {
    let dir = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(dir.path(), None);
    let status = |live: bool, stop: &str, work: &str, leftovers: &str| {
        json!({"ok": true, "proven": true, "proof": {"input": true},
            "keeper": {"live": live, "why": "The guest fell silent."},
            "guest": {"ok": true, "stop": {"state": stop},
                "permissions": {"screenCapture": true}},
            "stop": {"state": stop}, "work": {"state": work}, "leftovers": leftovers})
    };
    let offered = |status: Value| {
        let doctor = crate::capability::Doctor::vm(status, client.unreachable());
        let overview = super::overview(&doctor, false, unresolved(0), &[], NOW).value;
        assert_eq!(overview["mode"], "unavailable", "never ready: {overview}");
        overview["workMayRun"].clone()
    };

    assert_eq!(offered(status(true, "clear", "running", "running")), true);
    assert_eq!(
        offered(status(true, "clear", "none", "unknown")),
        true,
        "not known"
    );
    assert_eq!(offered(status(true, "clear", "unknown", "none")), true);
    assert_eq!(offered(status(true, "clear", "none", "none")), false);
    assert_eq!(
        offered(status(false, "clear", "running", "running")),
        false,
        "not reached"
    );
    let stopped = crate::capability::Doctor::vm(
        status(true, "stopped", "running", "running"),
        client.unreachable(),
    );
    let stopped = super::overview(&stopped, false, unresolved(0), &[], NOW).value;
    assert_eq!(stopped["mode"], "stopped", "Resume takes its place");
    assert_eq!(stopped["workMayRun"], false);
}

#[test]
fn a_vms_activity_names_the_vm_where_a_helpers_names_the_helper() {
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(directory.path(), None);
    let rows = [
        json!({"operation": "input", "ok": false, "code": "permission"}),
        json!({"operation": "screenshot", "ok": false, "code": "permission"}),
        json!({"operation": "run", "ok": false, "code": "permission"}),
        json!({"operation": "input", "ok": false, "code": "session-changed"}),
        json!({"operation": "input", "ok": false, "code": "transport"}),
    ];
    for (row, said) in rows.iter().zip([
        "work can't use the mouse and keyboard",
        "work can't record the screen",
        "work doesn't have permission",
        "work's screen changed meanwhile",
        "Atlas couldn't reach work",
    ]) {
        let row = logged(row.clone());
        assert_eq!(
            super::shown(&row, NOW, client.called()).reason.as_deref(),
            Some(said)
        );
        assert!(
            super::shown(&row, NOW, Called::Helper)
                .reason
                .unwrap()
                .contains("helper")
        );
    }
    let output = client.output_dir().unwrap();
    for (at, row) in rows.iter().enumerate() {
        let mut row = row.clone();
        row["at"] = json!((NOW + u128::try_from(at).unwrap()).to_string());
        row["actor"] = json!("agent");
        crate::activity_log::append(output, &logged(row)).unwrap();
    }

    let listed = crate::host_session::activity::list(
        &client,
        None,
        crate::host_session::activity::Scope::Everyone,
        10,
    )
    .unwrap();

    let text = listed.to_string();
    assert!(
        text.contains("work can't use the mouse and keyboard"),
        "{listed}"
    );
    assert!(text.contains("Atlas couldn't reach work"), "{listed}");
    assert!(!text.to_lowercase().contains("helper"), "{listed}");
}

#[test]
fn a_vm_that_does_not_answer_in_time_is_said_to_by_its_name() {
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(directory.path(), None);

    let late = late(&client);
    let doctor = crate::capability::Doctor::vm(json!(late), client.unreachable());
    let shown = super::overview(&doctor, false, Pending::default(), &[], NOW).value;

    assert_eq!(late.error, "work did not answer in time");
    assert_eq!(shown["reason"], "work did not answer in time", "{shown}");
    assert!(
        !shown.to_string().to_lowercase().contains("the helper"),
        "{shown}"
    );
}

#[test]
fn a_ready_vms_mode_says_what_happens_there_by_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(dir.path(), None);
    let mut doctor = crate::capability::Doctor::vm(
        json!({"ok": true, "proven": true, "desktop": {"kind": "vm", "name": "work"},
            "keeper": {"live": true}, "guest": {"ok": true, "stop": {"state": "clear"}}}),
        client.unreachable(),
    );
    assert_ne!(
        doctor.vm,
        Some(crate::capability::VmMode::Ready),
        "readiness decides it"
    );
    doctor.vm = Some(crate::capability::VmMode::Ready);
    let shown = |pending: Pending, activity: &[Row]| {
        super::overview(&doctor, false, pending, activity, NOW).value
    };
    let acted = logged(json!({"operation": "input", "ok": true, "actor": "agent",
        "at": NOW.to_string()}));

    let idle = shown(Pending::default(), &[]);
    let acting = shown(Pending::default(), &[acted]);
    let in_flight = shown(
        Pending {
            in_flight: 1,
            commands: 1,
            ..Pending::default()
        },
        &[],
    );
    let unknown = shown(unresolved(1), &[]);

    assert_eq!(idle["mode"], "observing", "{idle}");
    assert_eq!(idle["reason"], "Nothing is happening in work");
    assert_eq!(acting["mode"], "agent", "{acting}");
    assert_eq!(acting["reason"], "An agent is acting in work");
    assert_eq!(in_flight["mode"], "agent", "{in_flight}");
    assert_eq!(unknown["mode"], "recovering", "{unknown}");
    for overview in [idle, acting, in_flight, unknown] {
        assert!(
            !overview.to_string().to_lowercase().contains("helper"),
            "{overview}"
        );
    }
}

#[test]
fn a_vms_activity_and_headline_say_what_was_done_of_the_vm_never_the_helper() {
    let dir = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(dir.path(), None);
    let mut doctor = crate::capability::Doctor::vm(
        json!({"ok": true, "proven": true, "desktop": {"kind": "vm", "name": "work"},
            "keeper": {"live": true}, "guest": {"ok": true, "stop": {"state": "clear"}}}),
        client.unreachable(),
    );
    doctor.vm = Some(crate::capability::VmMode::Ready);

    for (operation, ok, said) in [
        ("read", true, "did something in work"),
        ("frobnicate", true, "did something in work"),
        ("logout", true, "logged out work"),
        ("restart", false, "couldn't recover work"),
    ] {
        let row = logged(json!({"operation": operation, "ok": ok, "actor": "agent",
            "at": NOW.to_string()}));
        let rows = [row.clone()];

        let shown = super::overview(&doctor, false, Pending::default(), &rows, NOW).value;

        assert_eq!(shown["activity"][0]["says"], said, "{shown}");
        assert_eq!(
            super::shown_to_person(&row, NOW, client.called()).says,
            said
        );
        assert_eq!(super::listed(&row, NOW, client.called()).says, said);
        for words in [&shown["headline"], &shown["reason"], &shown["activity"]] {
            assert!(
                !words.to_string().to_lowercase().contains("helper"),
                "{operation}: {words}"
            );
        }
        assert!(
            super::shown(&row, NOW, Called::Helper)
                .says
                .contains("the helper"),
            "Second Login's words are kept"
        );
    }
}

#[test]
fn a_vm_under_maintenance_shows_its_maintenance_before_its_guests_stop_and_offers_no_resume() {
    let dir = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(dir.path(), None);
    let reason = "work is under maintenance: its window takes your input and agents wait. End \
                  it with atlas desktop maintain work --end.";
    let ending = "work's maintenance is ending, but its window's input off is not confirmed \
                  yet. Run atlas desktop maintain work --end again.";
    let unknown = "Whether work is under maintenance cannot be read, so agents wait.";
    for (said, words) in [
        (json!({"state": "on", "reason": reason}), reason),
        (json!({"state": "ending", "reason": ending}), ending),
        (json!({"state": "unknown", "reason": unknown}), unknown),
    ] {
        let doctor = crate::capability::Doctor::vm(
            json!({"ok": true, "proven": false, "desktop": {"kind": "vm", "name": "work"},
                "keeper": {"live": true}, "guest": {"ok": true, "stop": {"state": "stopped",
                    "why": "control-lost"}},
                "stop": {"state": "stopped", "why": "control-lost"},
                "station": {"maintenance": said}}),
            client.unreachable(),
        );

        let shown = super::overview(&doctor, false, Pending::default(), &[], NOW).value;

        assert_eq!(
            doctor.vm,
            Some(crate::capability::VmMode::Maintained(words.to_owned()))
        );
        assert_eq!(shown["mode"], "unavailable", "{shown}");
        let said = match said["state"].as_str() {
            Some("on") => "work is open for maintenance.",
            Some("ending") => "work's maintenance is ending. Agents wait until it does.",
            _ => "Whether work is open for maintenance cannot be read, so agents wait.",
        };
        assert_eq!(shown["reason"], said, "{shown}");
        assert_eq!(
            shown["guest"]["stop"]["state"], "stopped",
            "the Stop said apart: {shown}"
        );
        assert!(!shown.to_string().contains("resume it"), "{shown}");
    }
}

/// A VM's keeper trusted whoever listens.
struct Trusting;

impl crate::link::Trust for Trusting {
    fn trusts(
        &self,
        _: &atlas_core::desktop::DesktopId,
        _: &std::path::Path,
        _: &std::os::unix::net::UnixStream,
    ) -> atlas_core::error::Result<()> {
        Ok(())
    }
}

/// A keeper on `socket` that says its own hello and never answers a read of
/// its guest's: every connection asking one is held open, unanswered.
fn stalling_keeper(socket: &std::path::Path) -> tokio::task::JoinHandle<()> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let listener = tokio::net::UnixListener::bind(socket).unwrap();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            let mut stream = tokio::io::BufReader::new(stream);
            let mut line = String::new();
            if stream.read_line(&mut line).await.is_err() {
                continue;
            }
            let asked: Value = serde_json::from_str(&line).unwrap_or_default();
            if asked["op"] == "hello" {
                let hello = json!({"ok": true, "op": "hello", "live": true,
                    "keeper": {"protocol": crate::vm::keeper::PROTOCOL}});
                let _ = stream
                    .get_mut()
                    .write_all(format!("{hello}\n").as_bytes())
                    .await;
            } else {
                held.push(stream);
            }
        }
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_vms_overview_keeps_its_maintenance_when_its_status_comes_too_late() {
    use crate::vm::lifecycle::record::Phase;
    let on = "work is under maintenance: its window takes your input and agents wait. End it \
              with atlas desktop maintain work --end.";
    let ending = "work's maintenance is ending, but its window's input off is not confirmed \
                  yet. Run atlas desktop maintain work --end again.";
    for (phase, state, words) in [(Phase::Open, "on", on), (Phase::Closing, "ending", ending)] {
        let dir = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
        let mut client = crate::test_support::vm_client(dir.path(), None);
        crate::test_support::under_maintenance(dir.path(), &client.desktop().id(), phase);
        let socket = dir.path().join("keeper.sock");
        let _keeper = stalling_keeper(&socket);
        client.link = crate::link::Link::Keeper(
            crate::link::Keeper::at(
                std::sync::Arc::new(client.selected.clone()),
                client.desktop().id(),
                socket,
                Duration::from_secs(30),
                std::sync::Arc::new(Trusting),
            )
            .with_lifecycle(client.lifecycle.clone()),
        );

        let until = Instant::now() + Duration::from_millis(300);
        let doctor = helper_report(&client, until, crate::idle_time::Look::Only).await;
        let shown = super::overview(&doctor, false, Pending::default(), &[], NOW).value;

        let status = &doctor.diagnosis.value;
        assert_eq!(status["ok"], false, "{phase:?}: {status}");
        assert!(
            status["error"]
                .as_str()
                .unwrap()
                .contains("did not answer in time"),
            "{status}"
        );
        assert_eq!(status["station"]["maintenance"]["state"], state, "{status}");
        assert_eq!(
            doctor.vm,
            Some(crate::capability::VmMode::Maintained(words.to_owned()))
        );
        assert_eq!(shown["mode"], "unavailable", "{shown}");
        let said = match state {
            "on" => "work is open for maintenance.",
            _ => "work's maintenance is ending. Agents wait until it does.",
        };
        assert_eq!(shown["reason"], said, "{shown}");
    }
}

#[test]
fn a_vm_atlas_vm_says_is_stopped_shows_it_starts_when_needed_and_is_said_off() {
    let dir = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(dir.path(), None);
    let doctor = crate::capability::Doctor::vm(
        json!({"ok": true, "proven": false, "desktop": {"kind": "vm", "name": "work"},
            "keeper": {"live": false, "report": {"stop": {"state": "stopped",
                "why": "control-lost"}}},
            "runner": {"ok": true, "power": "stopped", "confirmed": true},
            "station": {"maintenance": {"state": "none"}}}),
        client.unreachable(),
    );

    let shown = super::overview(&doctor, false, Pending::default(), &[], NOW).value;

    assert_eq!(doctor.vm, Some(crate::capability::VmMode::Off));
    assert_eq!(shown["vm"], "off", "{shown}");
    assert_eq!(shown["mode"], "unavailable", "{shown}");
    assert_eq!(shown["reason"], "work is stopped.", "{shown}");
}

#[test]
fn a_vms_own_stop_is_said_as_its_guest_says_it_never_as_the_persons() {
    let dir = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(dir.path(), None);
    let held = |why: &str| {
        crate::capability::Doctor::vm(
            json!({"ok": true, "proven": true, "desktop": {"kind": "vm", "name": "work"},
                "keeper": {"live": true}, "guest": {"ok": true,
                    "stop": {"state": "stopped", "why": why}},
                "station": {"maintenance": {"state": "none"}}}),
            client.unreachable(),
        )
    };

    let lost = super::overview(&held("control-lost"), false, Pending::default(), &[], NOW).value;
    let persons = super::overview(&held("person"), false, Pending::default(), &[], NOW).value;

    assert_eq!(lost["mode"], "stopped", "{lost}");
    assert_eq!(lost["vm"], "held", "{lost}");
    assert_eq!(
        lost["reason"],
        "work lost its connection to this Mac, so agents wait until you resume them.",
        "{lost}"
    );
    assert_eq!(persons["vm"], "stopped", "{persons}");
    assert_eq!(
        persons["reason"], "You stopped the agent. It waits until you resume it.",
        "{persons}"
    );
}

#[test]
fn this_macs_stop_on_a_vm_is_said_before_its_power_with_start_or_resume() {
    let dir = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(dir.path(), None);
    let held = |why: &str, power: &str| {
        crate::capability::Doctor::vm(
            json!({"ok": true, "proven": false, "desktop": {"kind": "vm", "name": "work"},
                "keeper": {"live": power == "running"},
                "runner": {"ok": true, "power": power, "confirmed": true},
                "station": {"stop": {"state": "stopped", "why": why},
                    "maintenance": {"state": "none"}}}),
            client.unreachable(),
        )
    };
    let shown = |doctor| super::overview(&doctor, false, Pending::default(), &[], NOW).value;

    let persons_off = shown(held("person", "stopped"));
    let update_on = shown(held("update", "running"));
    let update_off = shown(held("update", "stopped"));

    assert_eq!(persons_off["mode"], "stopped", "{persons_off}");
    assert_eq!(persons_off["vm"], "stoppedOff", "{persons_off}");
    assert_eq!(
        persons_off["reason"], "You stopped agents on work. Start it, then Resume.",
        "{persons_off}"
    );
    assert_eq!(
        update_on["vm"], "held",
        "an update's Stop is told: {update_on}"
    );
    assert_eq!(
        update_on["reason"], "Atlas in work was updated, so agents wait until you resume them.",
        "{update_on}"
    );
    assert!(
        !update_on.to_string().contains("You stopped"),
        "{update_on}"
    );
    assert_eq!(update_off["vm"], "stoppedOff", "{update_off}");
}

#[test]
fn a_vm_still_being_added_waits_for_its_resume_and_is_never_said_held() {
    let dir = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(dir.path(), None);
    let doctor = crate::capability::Doctor::vm(
        json!({"ok": true, "proven": false, "desktop": {"kind": "vm", "name": "work"},
            "setup": "done", "keeper": {"live": false},
            "guest": {"ok": true, "stop": {"state": "stopped", "why": "setup"}},
            "station": {"maintenance": {"state": "none"}}}),
        client.unreachable(),
    );

    let shown = super::overview(&doctor, false, Pending::default(), &[], NOW).value;

    assert_eq!(shown["vm"], "setup", "{shown}");
    assert_eq!(shown["reason"], crate::vm::add::READY, "{shown}");
}

#[test]
fn a_vm_open_for_maintenance_says_its_window_beside_it_and_no_command() {
    let dir = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(dir.path(), None);
    let doctor = crate::capability::Doctor::vm(
        json!({"ok": true, "proven": false, "desktop": {"kind": "vm", "name": "work"},
            "keeper": {"live": true},
            "station": {"maintenance": {"state": "on", "window": "closed",
                "reason": "work is under maintenance, but its window is closed."}}}),
        client.unreachable(),
    );

    let shown = super::overview(&doctor, false, Pending::default(), &[], NOW).value;

    assert_eq!(shown["reason"], "work is open for maintenance.", "{shown}");
    assert_eq!(shown["vmWindow"], "closed", "{shown}");
    assert!(
        !shown["reason"].as_str().unwrap().contains("atlas "),
        "{shown}"
    );
}

#[test]
fn an_update_still_under_way_is_said_as_updating_with_no_resume_until_it_is_done() {
    let dir = tempfile::tempdir().unwrap();
    let client = crate::test_support::vm_client(dir.path(), None);
    let held = |phase: &str, power: &str| {
        crate::capability::Doctor::vm(
            json!({"ok": true, "proven": false, "desktop": {"kind": "vm", "name": "work"},
                "keeper": {"live": power == "running", "update": {"phase": phase}},
                "guest": {"ok": power == "running"},
                "runner": {"ok": true, "power": power, "confirmed": true},
                "station": {"stop": {"state": "stopped", "why": "update"},
                    "maintenance": {"state": "none"}}}),
            client.unreachable(),
        )
    };
    let shown = |doctor| super::overview(&doctor, false, Pending::default(), &[], NOW).value;

    for phase in ["intended", "staging", "staged", "asked", "settling"] {
        let updating = shown(held(phase, "running"));
        assert_eq!(updating["mode"], "stopped", "{phase}: {updating}");
        assert_eq!(updating["vm"], "updating", "{phase}: {updating}");
        assert_eq!(
            updating["reason"], "Atlas in work is being updated; agents wait until it is done.",
            "{phase}: {updating}"
        );
    }
    let updating_off = shown(held("asked", "stopped"));
    let done = shown(held("done", "running"));

    assert_eq!(updating_off["vm"], "stoppedOff", "{updating_off}");
    assert_eq!(
        updating_off["reason"],
        "Atlas in work is being updated. Start it so the update can finish.",
        "{updating_off}"
    );
    assert_eq!(done["vm"], "held", "{done}");
    assert_eq!(
        done["reason"], "Atlas in work was updated, so agents wait until you resume them.",
        "{done}"
    );

    // Owed to a guest Atlas cannot reach: why it cannot be reached is said,
    // never an update that has not begun.
    let unreached = crate::capability::Doctor::vm(
        json!({"ok": true, "proven": false, "desktop": {"kind": "vm", "name": "work"},
            "notReady": "work was not dialled: it still runs a copy of Atlas that was removed.",
            "keeper": {"live": true, "update": {"phase": "intended"}},
            "guest": {"ok": false, "code": "identity"},
            "runner": {"ok": true, "power": "running", "confirmed": true},
            "station": {"stop": {"state": "stopped", "why": "update"},
                "maintenance": {"state": "none"}}}),
        client.unreachable(),
    );
    let unreached = shown(unreached);
    assert_eq!(unreached["mode"], "unavailable", "{unreached}");
    assert_eq!(
        unreached["reason"],
        "work was not dialled: it still runs a copy of Atlas that was removed.",
        "{unreached}"
    );
}
