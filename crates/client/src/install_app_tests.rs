use super::*;
use crate::{
    host_session::{Host, HostSession},
    test_support::Helper,
};
use atlas_core::test_support::UID;
use serde_json::json;
use std::os::unix::fs::DirBuilderExt;

/// A minimal bundle named `name` in `directory`.
fn bundle_in(directory: &Path, name: &str) -> PathBuf {
    let bundle = directory.join(name);
    fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
    fs::write(bundle.join("Contents/Info.plist"), "<plist/>").unwrap();
    bundle
}

#[tokio::test]
async fn an_install_without_a_task_is_refused() {
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let bundle = bundle_in(directory.path(), "Probe.app");

    let error = install(&client, &bundle).await.unwrap_err();
    assert_eq!((error.code, error.uncertain), (Code::Usage, false));
    assert!(error.error.contains("ATLAS_SESSION"), "{error}");
}

#[test]
fn only_a_real_app_bundle_is_installed() {
    let directory = tempfile::tempdir().unwrap();
    let good = bundle_in(directory.path(), "Probe.app");
    assert_eq!(bundle(&good).unwrap().1, "Probe.app");

    let hidden = bundle_in(directory.path(), ".Probe.app");
    let plain = directory.path().join("Probe");
    fs::DirBuilder::new().mode(0o700).create(&plain).unwrap();
    let empty = directory.path().join("Empty.app");
    fs::create_dir(&empty).unwrap();
    let link = directory.path().join("Link.app");
    std::os::unix::fs::symlink(&good, &link).unwrap();
    for refused in [
        hidden,
        plain,
        empty,
        link,
        directory.path().join("Missing.app"),
    ] {
        let error = bundle(&refused).unwrap_err();
        assert_eq!(error.code, "usage", "{}", refused.display());
    }
}

#[tokio::test]
async fn the_same_app_installed_twice_by_one_task_names_the_earlier_install() {
    let directory = tempfile::tempdir().unwrap();
    let mut client = crate::test_support::client(directory.path());
    let host = HostSession::new(Host::Codex, "twice").unwrap();
    let task = Task::of(host.key(), Some("probe")).unwrap();
    client.host_session = Some(host);
    client.task = Some(task.clone());
    let earlier = Token::new();
    let output = client.output_dir().unwrap().to_owned();
    Claims::in_store(Tasks::at(&output), task)
        .claim(
            &Owned::Install {
                id: earlier.clone(),
                app: "Probe".into(),
            },
            State::Made,
        )
        .unwrap();

    let bundle = bundle_in(directory.path(), "Probe.app");
    let error = install(&client, &bundle).await.unwrap_err();
    assert_eq!(error.code, "input");
    assert_eq!(error.details["installId"], json!(earlier));
}

/// A client of a stand-in helper with a task, both kept in
/// `directory`. The helper is the system's own `nobody`, an account
/// that exists everywhere, so requests can be staged for it.
fn tasked(directory: &Path) -> (Client, Helper, Task) {
    let nobody = nix::unistd::User::from_name("nobody").unwrap().unwrap();
    let (mut client, helper) = Helper::staging(directory, nobody.uid.as_raw());
    let host = HostSession::new(Host::Codex, "installing").unwrap();
    let task = Task::of(host.key(), Some("probe")).unwrap();
    client.host_session = Some(host);
    client.task = Some(task.clone());
    (client, helper, task)
}

/// The helper's answer to `request`: its apps, that it can read the
/// bundle, and `worker` for the environment worker.
fn answer(request: &Value, worker: &Option<Value>) -> Option<Value> {
    if request["op"] == "apps" {
        return Some(json!({"ok": true, "apps": []}));
    }
    if request["argv"][1] == "environment-worker" {
        return worker
            .as_ref()
            .map(|reply| crate::test_support::completed(&reply.to_string()));
    }
    Some(crate::test_support::completed("1\n"))
}

fn claimed(client: &Client, task: &Task) -> Vec<(Owned, State)> {
    Tasks::at(client.output_dir().unwrap())
        .load(task.key())
        .unwrap()
        .claims()
        .collect()
}

fn probe_task(session: &str) -> Task {
    let host = HostSession::new(Host::Codex, session).unwrap();
    Task::of(host.key(), Some("probe")).unwrap()
}

#[test]
fn only_a_complete_read_of_the_current_task_can_rule_out_an_install() {
    let directory = tempfile::tempdir().unwrap();
    let task = probe_task("current");
    let other_task = probe_task("other");
    let tasks = Tasks::at(directory.path());
    let lookup = || install_named(&tasks, &task, "Probe");
    let folder = directory.path().join("tasks");
    let current = folder.join(format!("{}.json", task.key()));
    let other_path = folder.join(format!("{}.json", other_task.key()));
    let owned = Owned::Install {
        id: Token::new(),
        app: "Probe".into(),
    };
    assert_eq!(lookup().unwrap(), None);
    Claims::in_store(Tasks::at(directory.path()), other_task)
        .claim(&owned, State::Made)
        .unwrap();
    assert_eq!(lookup().unwrap(), None);

    let mut record: Value = serde_json::from_slice(&fs::read(&other_path).unwrap()).unwrap();
    fs::write(&other_path, "{broken").unwrap();
    assert_eq!(lookup().unwrap(), None);
    fs::write(&current, "{broken").unwrap();
    assert_eq!(lookup().unwrap_err().code, Code::State);
    record["key"] = json!(task.key());
    fs::write(&current, record.to_string()).unwrap();
    assert_eq!(lookup().unwrap_err().code, Code::State);
    record["session"] = json!(task.session());
    record["owned"][0]["state"] = json!("unknown");
    fs::write(&current, record.to_string()).unwrap();
    assert_eq!(lookup().unwrap_err().code, Code::State);
}

#[test]
fn two_live_installs_with_the_same_label_cannot_select_a_launch_path() {
    let directory = tempfile::tempdir().unwrap();
    let task = probe_task("current");
    let claims = Claims::in_store(Tasks::at(directory.path()), task.clone());
    for label in ["Probe", "probe"] {
        claims
            .claim(
                &Owned::Install {
                    id: Token::new(),
                    app: label.into(),
                },
                State::Made,
            )
            .unwrap();
    }
    let error = install_named(&Tasks::at(directory.path()), &task, "Probe").unwrap_err();
    assert_eq!(error.code, Code::State);
}

#[tokio::test]
async fn an_install_is_selected_by_its_full_name_even_when_the_claim_is_shortened() {
    let directory = tempfile::tempdir().unwrap();
    let (client, helper, task) = tasked(directory.path());
    let app = "Example Project Development Preview Application";
    let label = bounded(app);
    let other = format!("{app} Canary");
    assert_eq!(label, bounded(&other));
    let id = Token::new();
    Claims::in_store(Tasks::at(client.output_dir().unwrap()), task)
        .claim(
            &Owned::Install {
                id: id.clone(),
                app: label,
            },
            State::Made,
        )
        .unwrap();
    let path = format!("/Users/helper/Applications/{app}.app");
    let worker = Some(json!({"ok": true, "installs": [{
        "installId": id, "phase": "installed", "verified": true, "unchanged": true, "executable": "Runner",
        "app": app, "path": path, "present": true, "bundleId":"dev.example.probe", "aliases":["Native Probe"], "root": {"device": 1, "inode": 2}
    }]}));
    helper
        .serve(
            async {
                for name in [
                    app.to_lowercase(),
                    format!("{app}.app"),
                    format!("{app}.APP"),
                    "Native Probe".to_owned(),
                    "DEV.EXAMPLE.PROBE".to_owned(),
                ] {
                    let found = installed_path(&client, &name, Path::new("/Users/helper"))
                        .await
                        .unwrap();
                    assert_eq!(
                        found.as_ref().map(|(launch, _)| launch.path.as_str()),
                        Some(path.as_str())
                    );
                }
                let error = installed_path(&client, &other, Path::new("/Users/helper"))
                    .await
                    .unwrap_err();
                assert_eq!(error.code, Code::Input);
                assert_eq!(error.details["installId"], json!(id));
            },
            |request| answer(request, &worker),
        )
        .await;
}

#[tokio::test]
async fn a_claimed_install_requires_one_matching_verified_record_before_opening() {
    let directory = tempfile::tempdir().unwrap();
    let (client, helper, task) = tasked(directory.path());
    let claims = Claims::in_store(Tasks::at(client.output_dir().unwrap()), task);
    let id = Token::new();
    let owned = Owned::Install {
        id: id.clone(),
        app: "Probe".into(),
    };
    claims.claim(&owned, State::Made).unwrap();

    let row = json!({
        "installId": id, "phase": "installed", "verified": true, "unchanged": true, "executable": "Runner",
        "app": "Probe", "aliases": [], "path": "/Users/helper/Applications/Probe.app",
        "present": true, "root": {"device": 1, "inode": 2}
    });
    let changed = |field: &str, value: Value| {
        let mut altered = row.clone();
        altered[field] = value;
        json!([altered])
    };
    let cases = [
        json!([]),
        json!([row, row]),
        changed("installId", json!(Token::new())),
        changed("phase", json!("holding")),
        changed("verified", json!(false)),
        changed("present", json!(false)),
        changed("unchanged", json!(false)),
        changed("unchanged", Value::Null),
        changed("processes", Value::Null),
        changed("unproven", Value::Null),
        changed("executable", json!("../Runner")),
        changed("path", json!("/Users/other/Applications/Probe.app")),
        changed("path", json!("/Users/helper/Applications/Other.app")),
        changed("path", json!("/Users/helper/held/Probe.app")),
        changed("path", json!("/Users/helper/../Applications/Probe.app")),
        changed("path", json!("Applications/Probe.app")),
    ];
    let worker = Some(json!({"ok": true, "installs": [row]}));
    let absent = helper
        .serve(
            installed_path(&client, "Other", Path::new("/Users/helper")),
            |request| answer(request, &worker),
        )
        .await
        .unwrap();
    assert_eq!(absent, None);
    let mut replies = cases.iter();
    helper
        .serve(
            async {
                for case in &cases {
                    let error = installed_path(&client, "Probe", Path::new("/Users/helper"))
                        .await
                        .unwrap_err();
                    assert_eq!(error.code, Code::Input, "{case}: {error}");
                    assert_eq!(error.details["installId"], json!(id));
                }
            },
            |request| {
                assert_eq!(request["argv"][1], "environment-worker");
                answer(
                    request,
                    &Some(json!({"ok": true, "installs": replies.next().unwrap()})),
                )
            },
        )
        .await;
    assert!(replies.next().is_none());
    let lost = helper
        .serve(
            installed_path(&client, "Probe", Path::new("/Users/helper")),
            |request| answer(request, &None),
        )
        .await;
    assert!(lost.is_err(), "a lost response cannot rule out an install");
    claims.claim(&owned, State::Gone).unwrap();
    assert_eq!(
        installed_path(&client, "Probe", Path::new("/Users/helper"))
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn an_install_that_cannot_be_verified_only_refuses_names_that_may_mean_it() {
    let directory = tempfile::tempdir().unwrap();
    let (client, helper, task) = tasked(directory.path());
    let claims = Claims::in_store(Tasks::at(client.output_dir().unwrap()), task);
    let id = Token::new();
    let owned = Owned::Install {
        id: id.clone(),
        app: "Probe".into(),
    };
    // As the helper answers for an app that updated itself in place, and
    // for one whose install Atlas never saw finish.
    for (state, phase) in [(State::Made, "installed"), (State::Intent, "placing")] {
        claims.claim(&owned, state).unwrap();
        let row = json!({"installId": id, "phase": phase, "verified": true, "app": "Probe",
            "bundleId": "dev.example.probe", "aliases": ["Shown"], "present": true,
            "unchanged": false, "path": "/Users/helper/Applications/Probe.app",
            "processes": [], "unproven": []});
        let worker = Some(json!({"ok": true, "installs": [row]}));
        for (name, refused) in [
            ("Calculator", false),
            ("Probe", true),
            ("probe.app", true),
            ("shown", true),
            ("DEV.example.probe", true),
        ] {
            let found = helper
                .serve(
                    installed_path(&client, name, Path::new("/Users/helper")),
                    |request| answer(request, &worker),
                )
                .await;
            match found {
                Ok(found) => assert!(!refused && found.is_none(), "{phase} {name}"),
                Err(error) => {
                    assert!(refused, "{phase} {name}: {error}");
                    assert_eq!(error.details["installId"], json!(id));
                }
            }
        }
    }
}

#[test]
fn a_second_program_inside_the_install_is_not_another_copy() {
    let launch = Launch {
        path: "/Users/helper/Applications/Probe.app".into(),
        id: Token::new(),
        root: serde_json::from_value(json!({"device": 1, "inode": 2})).unwrap(),
        executable: "/Users/helper/Applications/Probe.app/Contents/MacOS/Probe".into(),
        bundle_id: Some("dev.example.probe".into()),
    };
    let running = |programs: &[&str]| {
        let apps: Vec<Value> = programs
            .iter()
            .enumerate()
            .map(|(n, program)| {
                json!({"pid": n + 1, "name": "Probe", "bundleId": "dev.example.probe",
                    "executable": program})
            })
            .collect();
        let apps = AppList::decode(json!({"ok": true, "apps": apps})).unwrap();
        launch
            .running(&apps)
            .map(|rows| rows.iter().map(|row| row.pid()).collect::<Vec<_>>())
    };
    let main = "/Users/helper/Applications/Probe.app/Contents/MacOS/Probe";
    let second = "/Users/helper/Applications/Probe.app/Contents/MacOS/Window";
    assert_eq!(running(&[main, second]).unwrap(), [1]);
    assert!(running(&[second]).unwrap().is_empty());
    for other in [
        "/Applications/Probe.app/Contents/MacOS/Probe",
        "/Users/helper/Applications/Probe.app.old/Contents/MacOS/Probe",
    ] {
        assert!(running(&[main, other]).is_err(), "{other}");
    }
}

#[tokio::test]
async fn an_install_the_helper_made_is_claimed_made_for_its_task() {
    let directory = tempfile::tempdir().unwrap();
    let (client, helper, task) = tasked(directory.path());
    let bundle = bundle_in(directory.path(), "Probe.app");
    let worker = Some(json!({"ok": true, "installed": true, "app": "Probe"}));

    let reply = helper
        .serve(install(&client, &bundle), |request| {
            answer(request, &worker)
        })
        .await
        .unwrap();
    assert_eq!(reply["installed"], true);
    let claims = claimed(&client, &task);
    assert_eq!(claims.len(), 1);
    assert!(matches!(&claims[0], (Owned::Install { app, .. }, State::Made) if app == "Probe"));
    assert!(client.controller.pending().unwrap().is_empty());
}

#[tokio::test]
async fn a_lost_install_reply_keeps_its_record_for_cleanup() {
    let directory = tempfile::tempdir().unwrap();
    let (client, helper, task) = tasked(directory.path());
    let bundle = bundle_in(directory.path(), "Probe.app");

    let error = helper
        .serve(install(&client, &bundle), |request| answer(request, &None))
        .await
        .unwrap_err();
    assert!(error.uncertain, "{error}");
    let claims = claimed(&client, &task);
    assert!(matches!(&claims[0], (Owned::Install { .. }, State::Intent)));
    assert!(!client.controller.pending().unwrap().is_empty());
}

#[tokio::test]
async fn a_refused_install_leaves_nothing_claimed() {
    let directory = tempfile::tempdir().unwrap();
    let (client, helper, task) = tasked(directory.path());
    let bundle = bundle_in(directory.path(), "Probe.app");
    let refusal = json!({"ok": false, "code": "input",
        "error": "The helper already has Applications/Probe.app."});
    let reply = helper
        .serve(install(&client, &bundle), |request| {
            if request["argv"][1] == "environment-worker" {
                let mut refused = refusal.clone();
                refused["refusal"] = json!(
                    request["argv"][2]
                        .as_str()
                        .and_then(|packet| Path::new(packet).parent()?.file_name()?.to_str())
                        .unwrap_or_default()
                );
                return Some(crate::test_support::exited(
                    environment::WORKER_REFUSED,
                    &refused.to_string(),
                ));
            }
            answer(request, &None)
        })
        .await
        .unwrap();
    assert_eq!(
        (&reply["ok"], &reply["code"]),
        (&json!(false), &json!("input"))
    );
    assert!(reply.get("resumeRequired").is_none(), "{reply}");
    let claims = claimed(&client, &task);
    assert!(matches!(&claims[0], (Owned::Install { .. }, State::Gone)));
}

#[tokio::test]
async fn a_refused_app_list_installs_and_claims_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let (mut client, helper) = Helper::client(directory.path(), UID);
    let host = HostSession::new(Host::Codex, "refused").unwrap();
    let task = Task::of(host.key(), None).unwrap();
    client.host_session = Some(host);
    client.task = Some(task.clone());
    let bundle = bundle_in(directory.path(), "Probe.app");

    let error = helper
        .serve(install(&client, &bundle), |_| {
            Some(json!({"ok": false, "code": "busy", "error": "Busy", "uncertain": false}))
        })
        .await
        .unwrap_err();
    assert_eq!((error.code, error.uncertain), (Code::Busy, false));
    let output = client.output_dir().unwrap();
    assert!(Tasks::at(output).load(task.key()).is_none());
}

#[tokio::test]
async fn a_display_name_shared_with_another_install_cannot_select_either_of_them() {
    let directory = tempfile::tempdir().unwrap();
    let (client, helper, task) = tasked(directory.path());
    let claims = Claims::in_store(Tasks::at(client.output_dir().unwrap()), task);
    let mut rows = Vec::new();
    for app in ["First", "Second"] {
        let id = Token::new();
        claims
            .claim(
                &Owned::Install {
                    id: id.clone(),
                    app: app.into(),
                },
                State::Made,
            )
            .unwrap();
        rows.push(json!({
            "installId": id, "phase":"installed", "verified":true, "unchanged":true,
            "present":true, "executable":"Runner", "app":app, "aliases":["Shown"],
            "path":format!("/Users/helper/Applications/{app}.app"),
            "root":{"device":1,"inode":rows.len()+1}
        }));
    }
    let worker = Some(json!({"ok":true,"installs":rows}));
    let error = helper
        .serve(
            installed_path(&client, "Shown", Path::new("/Users/helper")),
            |request| answer(request, &worker),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::Input);
    assert!(error.error.contains("More than one"));
}
