use super::*;
use crate::agent::tests::refused;
use crate::{handoff::Copies, test_support::completed};
use std::path::Path;

#[test]
fn quit_output_names_each_signalled_app_once() {
    assert_eq!(signalled(b"12\n 34 \nnot a pid\n"), [12, 34]);

    let process = |pid, name: &str| Process {
        pid,
        executable: format!("/{pid}"),
        name: name.to_owned(),
        protected: false,
        within: None,
    };

    let processes = [
        process(1, "Notes"),
        process(2, "Notes"),
        process(3, "Safari"),
    ];
    assert_eq!(names_by_quit(&processes, &[1, 2], true), ["Notes"]);
    assert_eq!(names_by_quit(&processes, &[1, 2], false), ["Safari"]);
}

/// TextEdit (812) as the helper lists it.
fn textedit_running() -> Value {
    json!({"ok": true, "apps": [{"pid": 812, "name": "TextEdit", "policy": "regular",
        "executable": "/System/Applications/TextEdit.app/Contents/MacOS/TextEdit"}]})
}

/// A copy root under `directory` holding two unlabelled copies opened
/// with TextEdit, which nothing else uses.
fn two_copies(directory: &Path) -> (std::path::PathBuf, [std::path::PathBuf; 2]) {
    use std::os::unix::fs::DirBuilderExt;

    let root = directory.join("copies");
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&root)
        .unwrap();
    let copies = ["a", "b"].map(|name| {
        let folder = root.join(name);
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&folder)
            .unwrap();
        std::fs::write(folder.join("notes.rtf"), "hello").unwrap();
        std::fs::write(folder.join(".opened-with"), "TextEdit").unwrap();
        folder
    });
    (root, copies)
}

/// Whether `request` is the script that quits apps.
fn quitting(request: &Value) -> bool {
    request["op"] == "run" && request["argv"][2] == QUIT
}

#[tokio::test]
async fn a_close_whose_first_list_is_refused_quits_nothing_and_keeps_every_copy() {
    use crate::test_support::Helper;
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let (root, copies) = two_copies(directory.path());
    let mut signalled = false;

    let error = helper
        .serve(
            close_in(&client, Closing::App("TextEdit"), &Copies::in_folder(&root)),
            |request| {
                signalled |= quitting(request);
                Some(refused("busy"))
            },
        )
        .await
        .unwrap_err();

    assert_eq!((error.code, error.uncertain), (Code::Busy, false));
    assert!(!signalled, "nothing is quit without a list");
    assert!(copies.iter().all(|copy| copy.exists()));
}

#[tokio::test]
async fn a_close_whose_list_fails_after_the_signal_keeps_the_copies_and_says_what_was_signalled() {
    use crate::test_support::{Helper, completed};
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let (root, copies) = two_copies(directory.path());
    let mut lists = 0;

    let error = helper
        .serve(
            close_in(&client, Closing::App("TextEdit"), &Copies::in_folder(&root)),
            |request| {
                if quitting(request) {
                    return Some(completed("812\n"));
                }
                lists += 1;
                Some(if lists == 1 {
                    textedit_running()
                } else {
                    refused("apps")
                })
            },
        )
        .await
        .unwrap_err();

    assert_eq!((error.code, error.uncertain), (Code::Apps, false));
    assert_eq!(error.details["signalled"], json!(["TextEdit"]));
    assert!(
        error.error.contains("Their copies were kept"),
        "{}",
        error.error
    );
    assert!(copies.iter().all(|copy| copy.exists()));
}

#[tokio::test]
async fn a_malformed_list_never_reads_as_not_running() {
    use crate::test_support::Helper;
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let (root, copies) = two_copies(directory.path());

    let error = helper
        .serve(
            close_in(&client, Closing::App("TextEdit"), &Copies::in_folder(&root)),
            |_| Some(json!({"ok": true, "apps": null})),
        )
        .await
        .unwrap_err();

    assert_eq!((error.code, error.uncertain), (Code::Protocol, false));
    assert!(copies.iter().all(|copy| copy.exists()));
}

#[tokio::test]
async fn an_empty_list_still_means_not_running() {
    use crate::test_support::Helper;
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let (root, copies) = two_copies(directory.path());

    let reply = helper
        .serve(
            close_in(&client, Closing::App("TextEdit"), &Copies::in_folder(&root)),
            |_| Some(json!({"ok": true, "apps": []})),
        )
        .await
        .unwrap();

    assert_eq!(reply["reason"], "TextEdit is not running");
    assert_eq!(reply["closed"], false);
    assert_eq!(reply["removed"].as_array().map(Vec::len), Some(2));
    assert!(copies.iter().all(|copy| !copy.exists()));
}

#[tokio::test]
async fn closing_an_app_that_is_not_running_and_has_no_copies_is_refused() {
    use crate::test_support::Helper;
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let mut signalled = false;

    let error = helper
        .serve(
            close_in(
                &client,
                Closing::App("TextEditt"),
                &Copies::in_folder(&directory.path().join("copies")),
            ),
            |request| {
                signalled |= quitting(request);
                Some(textedit_running())
            },
        )
        .await
        .unwrap_err();

    assert_eq!(error.code, Code::Input);
    assert_eq!(error.error, "TextEditt is not running in the helper");
    assert_eq!(error.details["closed"], false);
    assert!(!signalled, "nothing of another name is quit");
}

#[tokio::test]
async fn another_sessions_copies_do_not_turn_a_missing_app_into_a_successful_close() {
    use crate::{
        host_session::{Host, HostSession},
        test_support::Helper,
    };
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (mut client, helper) = Helper::client(directory.path(), UID);
    client.host_session = Some(HostSession::new(Host::Codex, "closing").unwrap());
    let other = HostSession::new(Host::Codex, "other").unwrap();
    let (root, copies) = two_copies(directory.path());
    for copy in &copies {
        std::fs::write(copy.join(".session"), format!("{}\n", other.key())).unwrap();
    }

    let error = helper
        .serve(
            close_in(&client, Closing::App("TextEdit"), &Copies::in_folder(&root)),
            |_| Some(json!({"ok": true, "apps": []})),
        )
        .await
        .unwrap_err();

    assert_eq!(error.code, Code::Input);
    assert_eq!(error.details["keptOthers"], 2);
    assert_eq!(error.details["closed"], false);
    assert!(copies.iter().all(|copy| copy.exists()));
}

#[test]
fn a_missing_app_with_failed_copy_removal_still_reports_which_copy_stayed() {
    let removed = handoff::Removed {
        failed: vec![handoff::Failed {
            path: "/copies/left".into(),
            error: "Could not remove this copy".into(),
        }],
        ..Default::default()
    };
    let error = not_running("TextEdit", &removed);
    assert_eq!(error.code, Code::Input);
    assert_eq!(error.details["failed"][0]["path"], "/copies/left");
    assert_eq!(error.details["closed"], false);
}

#[tokio::test]
async fn an_app_showing_a_localized_name_is_closed_by_its_file_name_and_its_copies_removed() {
    use crate::test_support::Helper;
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let (root, copies) = two_copies(directory.path());
    let mut quit = Vec::new();

    let reply = helper
        .serve(
            close_in(&client, Closing::App("TextEdit"), &Copies::in_folder(&root)),
            |request| {
                Some(if quitting(request) {
                    quit.push(request["argv"][4].clone());
                    completed("812\n")
                } else if !quit.is_empty() {
                    json!({"ok": true, "apps": []})
                } else {
                    let mut apps = textedit_running();
                    apps["apps"][0]["name"] = json!("Éditeur de texte");
                    apps
                })
            },
        )
        .await
        .unwrap();

    assert_eq!(quit, [json!("812")]);
    assert_eq!(reply["closed"], true);
    assert_eq!(reply["removed"].as_array().map(Vec::len), Some(2));
    assert!(copies.iter().all(|copy| !copy.exists()));
}

/// Close `name` with WinDock (812, shown as WinDock, from WinDockShots.app)
/// running beside `others`: the pids signalled and the reply or refusal.
async fn close_windock(name: &str, others: Vec<Value>) -> (Vec<Value>, Result<Value>) {
    use crate::test_support::Helper;
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let mut apps = vec![json!({"pid": 812, "name": "WinDock", "policy": "regular",
        "bundleId": "dev.example.windock",
        "executable": "/Users/atlas/Applications/WinDockShots.app/Contents/MacOS/WinDock"})];
    apps.extend(others);
    let mut quit = Vec::new();

    let closed = helper
        .serve(
            close_in(
                &client,
                Closing::App(name),
                &Copies::in_folder(&directory.path().join("copies")),
            ),
            |request| {
                Some(if quitting(request) {
                    let pids = request["argv"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .skip(4)
                        .step_by(4);
                    quit.extend(pids.cloned());
                    completed(
                        &quit
                            .iter()
                            .map(|pid| pid.as_str().unwrap())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    )
                } else if !quit.is_empty() {
                    json!({"ok": true, "apps": []})
                } else {
                    json!({"ok": true, "apps": apps})
                })
            },
        )
        .await;
    (quit, closed)
}

#[tokio::test]
async fn an_app_is_closed_by_the_bundle_file_name_it_was_opened_by_or_its_bundle_id() {
    for name in [
        "WinDockShots",
        "WinDockShots.app",
        "WinDock",
        "dev.example.windock",
    ] {
        let (quit, closed) = close_windock(name, Vec::new()).await;

        assert_eq!(quit, [json!("812")], "{name}");
        assert_eq!(closed.unwrap()["closed"], true, "{name}");
    }
}

#[tokio::test]
async fn a_name_two_running_apps_answer_to_closes_neither() {
    let other = json!({"pid": 900, "name": "WinDockShots", "policy": "regular",
        "bundleId": "dev.example.other",
        "executable": "/Applications/Other.app/Contents/MacOS/Other"});

    let (quit, closed) = close_windock("WinDockShots", vec![other]).await;

    let error = closed.unwrap_err();
    assert_eq!(error.code, Code::Input);
    assert!(quit.is_empty(), "nothing was signalled");
}

#[tokio::test]
async fn the_same_bundle_id_at_another_path_or_an_unknown_path_never_quits_both_builds() {
    for executable in [Some("/Applications/Other.app/Contents/MacOS/WinDock"), None] {
        let other = json!({"pid": 900, "name": "WinDock", "bundleId": "dev.example.windock",
            "executable": executable});
        for name in ["WinDock", "dev.example.windock"] {
            let (quit, closed) = close_windock(name, vec![other.clone()]).await;
            assert_eq!(closed.unwrap_err().code, Code::Input);
            assert!(quit.is_empty());
        }
    }
}

#[tokio::test]
async fn multiple_instances_of_one_known_executable_can_quit_together() {
    let other = json!({"pid": 900, "name": "WinDock", "bundleId": "dev.example.windock",
        "executable": "/Users/atlas/Applications/WinDockShots.app/Contents/MacOS/WinDock"});
    let (quit, closed) = close_windock("WinDock", vec![other]).await;
    assert_eq!(quit, [json!("812"), json!("900")]);
    assert_eq!(closed.unwrap()["closed"], true);
}

#[tokio::test]
async fn two_apps_with_no_bundle_ids_and_distinct_paths_are_never_quit_together() {
    use crate::test_support::Helper;
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let (root, copies) = two_copies(directory.path());
    let mut apps = textedit_running();
    apps["apps"].as_array_mut().unwrap().push(json!({
        "pid": 813, "name": "Alternate Editor",
        "executable": "/Applications/TextEdit.app/Contents/MacOS/Other"
    }));
    let error = helper
        .serve(
            close_in(&client, Closing::App("TextEdit"), &Copies::in_folder(&root)),
            |request| {
                assert!(!quitting(request));
                Some(apps.clone())
            },
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::Input);
    assert_eq!(error.details["bundleIds"], json!([]));
    assert!(copies.iter().all(|copy| copy.exists()));
}

#[tokio::test]
async fn closing_by_the_shown_name_removes_the_copies_opened_by_the_file_name() {
    use crate::test_support::Helper;
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let (root, copies) = two_copies(directory.path());
    let mut signalled = false;

    let reply = helper
        .serve(
            close_in(
                &client,
                Closing::App("Éditeur de texte"),
                &Copies::in_folder(&root),
            ),
            |request| {
                Some(if quitting(request) {
                    signalled = true;
                    completed("812\n")
                } else if signalled {
                    json!({"ok": true, "apps": []})
                } else {
                    let mut apps = textedit_running();
                    apps["apps"][0]["name"] = json!("Éditeur de texte");
                    apps
                })
            },
        )
        .await
        .unwrap();

    assert_eq!(reply["closed"], true);
    assert_eq!(reply["app"], "Éditeur de texte");
    assert!(copies.iter().all(|copy| !copy.exists()));
}

#[tokio::test]
async fn removed_copies_are_settled_in_the_task_that_claimed_them() {
    use crate::{
        host_session::{Host, HostSession},
        task::{Claims, Owned, State, Task, store::Store},
        test_support::Helper,
    };
    use atlas_core::{files::Token, test_support::UID};
    use std::os::unix::fs::DirBuilderExt;

    let directory = tempfile::tempdir().unwrap();
    let (mut client, helper) = Helper::client(directory.path(), UID);
    let session = HostSession::new(Host::Codex, "closing").unwrap();
    let task = Task::of(session.key(), Some("probe")).unwrap();
    client.host_session = Some(session.clone());
    client.task = Some(task.clone());
    let output = client.output_dir().unwrap().to_owned();
    let (root, _) = two_copies(directory.path());
    let token = Token::new();
    let folder = root.join(token.as_str());
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&folder)
        .unwrap();
    std::fs::write(folder.join("notes.rtf"), "hello").unwrap();
    std::fs::write(folder.join(".opened-with"), "TextEdit").unwrap();
    std::fs::write(folder.join(".session"), format!("{}\n", session.key())).unwrap();
    let copy = Owned::Copy { id: token };
    Claims::in_store(Store::at(&output), task.clone())
        .claim(&copy, State::Made)
        .unwrap();

    let reply = helper
        .serve(
            close_in(&client, Closing::App("TextEdit"), &Copies::in_folder(&root)),
            |_| Some(json!({"ok": true, "apps": []})),
        )
        .await
        .unwrap();

    assert_eq!(reply["removed"].as_array().map(Vec::len), Some(3));
    let record = Store::at(&output).load(task.key()).unwrap();
    assert_eq!(record.claims().collect::<Vec<_>>(), [(copy, State::Gone)]);
}

#[tokio::test]
async fn a_close_keeps_the_apps_identity_after_it_has_quit() {
    use crate::{activity_log, doing::Doing, test_support::Helper};
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let client = client.doing(Doing::new("close").app(Some("TextEdit")));
    let mut signalled = false;
    let reply = helper
        .serve(
            close_in(
                &client,
                Closing::App("TextEdit"),
                &Copies::in_folder(&directory.path().join("copies")),
            ),
            |request| {
                Some(if quitting(request) {
                    signalled = true;
                    completed("812\n")
                } else if signalled {
                    json!({"ok": true, "apps": []})
                } else {
                    let mut apps = textedit_running();
                    apps["apps"][0]["bundleId"] = json!("com.apple.TextEdit");
                    apps["apps"][0]["title"] = json!("PRIVATE DOCUMENT TITLE");
                    apps
                })
            },
        )
        .await
        .unwrap();
    assert_eq!(reply["closed"], true);
    let rows = activity_log::recent(client.output_dir().unwrap(), 10);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].bundle_id.as_deref(), Some("com.apple.TextEdit"));
    assert_eq!(rows[0].app.as_deref(), Some("TextEdit"));
    assert_eq!(rows[0].label, None);
    let log =
        std::fs::read_to_string(client.output_dir().unwrap().join(activity_log::FILE)).unwrap();
    assert!(!log.contains("PRIVATE DOCUMENT TITLE"));
}

#[tokio::test]
async fn closing_all_removes_documents_by_alias_only_for_the_signalled_processes() {
    use crate::test_support::Helper;
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let (root, [editor, skipped]) = two_copies(directory.path());
    std::fs::write(skipped.join(".opened-with"), "Other.app").unwrap();
    let mut signalled = false;
    let reply = helper.serve(close_in(&client, Closing::All, &Copies::in_folder(&root)), |request| {
        Some(if quitting(request) {
            signalled = true;
            completed("812\n")
        } else if signalled {
            json!({"ok":true, "apps":[]})
        } else {
            json!({"ok":true, "apps":[
                {"pid":812, "name":"Éditeur", "policy":"regular", "executable":"/Applications/TextEdit.app/Contents/MacOS/TextEdit"},
                {"pid":813, "name":"Skipped", "policy":"regular", "executable":"/Applications/Other.app/Contents/MacOS/Binary"}
            ]})
        })
    }).await.unwrap();
    assert_eq!(reply["apps"], json!(["Éditeur"]));
    assert_eq!(reply["skipped"], json!(["Skipped"]));
    assert!(!editor.exists());
    assert!(skipped.exists());
}
