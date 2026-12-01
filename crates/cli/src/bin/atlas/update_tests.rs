use super::*;

fn temporary_client(config: Config) -> Result<Client> {
    let controller = atlas_control::Controller::at(
        config.helper_uid,
        &config.output_dir.parent().unwrap().join("state"),
    );
    let mut client = helper_client(config)?;
    client.controller = controller;
    Ok(client)
}

#[tokio::test]
async fn a_waiter_arriving_during_download_refuses_the_swap_under_ownership() {
    use atlas_core::host::Host;

    let directory = tempfile::tempdir().unwrap();
    let settings = directory.path().join("config.toml");
    std::fs::write(
        &settings,
        "helper_uid = 60001\nsocket_path = \"helper/missing.sock\"\n\
             identity_probe = \"atlas\"\ninput_socket = \"input.sock\"\noutput_dir = \"runs\"\n",
    )
    .unwrap();
    let mut client = temporary_client(Config::load(&settings).unwrap()).unwrap();
    client.host_session = Some(HostSession::new(Host::Named, "updater").unwrap());
    client.controller = client.controller.labelled(client.host_session.as_ref());
    let ownership = client.service_change(false).await.unwrap();
    preflight(
        &settings,
        &directory.path().join("new-atlas"),
        Some(&client),
    )
    .await
    .unwrap();

    let worker = HostSession::new(Host::Named, "worker").unwrap();
    atlas_client::test_support::waiting_note(&directory.path().join("state"), Some(&worker));

    let error = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        preflight(
            &settings,
            &directory.path().join("new-atlas"),
            Some(&client),
        ),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!(error.code, Code::Busy);
    assert_eq!(error.error, "worker is active in the helper.");
    assert_eq!(
        client.controller.acquire(false).unwrap_err().code,
        Code::Busy
    );
    assert!(
        client
            .controller
            .holder_note()
            .unwrap()
            .process
            .is_this_one()
    );
    drop(ownership);
}

#[tokio::test]
async fn updates_and_handover_refuse_active_work_before_replacing_anything() {
    use atlas_core::host::Host;
    use std::{fs, os::unix::fs::PermissionsExt, time::Duration};

    let directory = tempfile::tempdir().unwrap();
    let settings = directory.path().join("config.toml");
    fs::write(
        &settings,
        "helper_uid = 60001\nsocket_path = \"missing.sock\"\n\
            identity_probe = \"atlas\"\ninput_socket = \"input.sock\"\noutput_dir = \"runs\"\n",
    )
    .unwrap();
    let output = directory.path().join("runs");
    fs::create_dir(&output).unwrap();
    fs::set_permissions(&output, fs::Permissions::from_mode(0o700)).unwrap();
    let sessions = output.join("sessions");
    fs::create_dir(&sessions).unwrap();
    let host = HostSession::new(Host::Named, "worker").unwrap();
    let now = atlas_core::time::timestamp() / 1_000_000;
    let record = sessions.join(format!("{}.json", host.key()));
    let bytes = serde_json::to_vec(&json!({"version": 1, "key": host.key(),
        "host": "named", "hostSession": "worker", "started": now, "lastSeen": now}))
    .unwrap();
    fs::write(&record, &bytes).unwrap();

    for force in [false, true] {
        let error = tokio::time::timeout(
            Duration::from_secs(1),
            update_using(
                &settings,
                super::super::cli::Update {
                    allow_unnotarized: false,
                    force,
                    version: None,
                    check: false,
                    retry_vms: false,
                    vms: false,
                },
                None,
                false,
                temporary_client,
            ),
        )
        .await
        .unwrap()
        .unwrap_err();
        assert_eq!(error.code, Code::Busy);
        assert_eq!(error.error, "worker is active in the helper.");
    }
    let error = tokio::time::timeout(
        Duration::from_secs(1),
        update_finish_using(&settings, None, false, temporary_client),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!(error.code, Code::Busy);
    assert_eq!(error.error, "worker is active in the helper.");
    assert_eq!(fs::read(&record).unwrap(), bytes);
}

#[test]
fn setup_detection_propagates_broken_configuration_paths() {
    use std::{fs, os::unix::fs::symlink};

    let dir = tempfile::tempdir().unwrap();
    for missing in ["missing.toml", "missing/settings.toml"] {
        assert!(set_up(&dir.path().join(missing)).unwrap().is_none());
    }
    let valid = dir.path().join("valid.toml");
    fs::write(&valid, include_str!("../../../../../examples/config.toml")).unwrap();
    assert_eq!(
        set_up(&valid).unwrap().unwrap(),
        Config::load(&valid).unwrap()
    );

    let malformed = dir.path().join("malformed.toml");
    fs::write(&malformed, "helper_uid = [").unwrap();
    let dangling = dir.path().join("dangling.toml");
    symlink(dir.path().join("missing.toml"), &dangling).unwrap();
    let looping = dir.path().join("loop");
    symlink(&looping, &looping).unwrap();
    assert_eq!(fs::read_link(&looping).unwrap(), looping);
    for broken in [malformed, dangling, looping.join("settings.toml")] {
        assert_eq!(set_up(&broken).unwrap_err().code, "config-invalid");
    }
}

/// Only missing settings mean "not set up"; a broken file is an error.
#[tokio::test]
async fn finishing_an_update_needs_settings_that_load() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("config.toml");
    let finished = update_finish(&missing, None, false).await.unwrap();
    assert_eq!(finished, json!({"ok": true, "next": "atlas init"}));

    let broken = dir.path().join("broken.toml");
    std::fs::write(&broken, "helper_uid = [").unwrap();
    let error = update_finish(&broken, None, false).await.unwrap_err();
    assert_eq!(error.code, "config-invalid", "{}", error.error);
}

/// Settings written before setup installed the helper's job leave no
/// daemon to move: the update finishes, and atlas init does the rest.
#[tokio::test]
async fn finishing_an_update_skips_a_helper_with_no_job() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("config.toml");
    std::fs::write(
        &settings,
        "helper_uid = 60001\nsocket_path = \"helper/missing.sock\"\n\
             identity_probe = \"atlas\"\ninput_socket = \"input.sock\"\n\
             output_dir = \"runs\"\n",
    )
    .unwrap();
    // With its records folder found, the menu bar is looked for there, not
    // among this account's processes, where other tests run copies of this one.
    let output = dir.path().join("runs");
    std::fs::create_dir(&output).unwrap();
    std::fs::set_permissions(&output, std::fs::Permissions::from_mode(0o700)).unwrap();

    let finished = update_finish_using(&settings, None, false, temporary_client)
        .await
        .unwrap();
    assert_eq!(
        finished,
        json!({"ok": true, "completedSteps": [], "next": "atlas init", "menubarRestarted": null}),
        "no menu bar ran to move"
    );
}

/// Settings that list only VMs finish an update too: each VM's keeper is
/// handed over (none runs for this one) and the menu bar moved, with no
/// Second Login to move.
#[tokio::test]
async fn finishing_an_update_works_with_settings_that_list_only_vms() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("config.toml");
    // A VM no keeper serves.
    let token = atlas_core::files::Token::new();
    let id = &token.as_str()[..24];
    std::fs::write(
        &settings,
        format!(
            "output_dir = \"runs\"\ndefault = \"work\"\n\n[[desktops]]\nkind = \"vm\"\n\
             name = \"work\"\nid = \"{id}\"\n"
        ),
    )
    .unwrap();
    let output = dir.path().join("runs");
    std::fs::create_dir(&output).unwrap();
    std::fs::set_permissions(&output, std::fs::Permissions::from_mode(0o700)).unwrap();

    let finished = update_finish_using(&settings, None, false, temporary_client)
        .await
        .unwrap();

    assert_eq!(
        finished,
        json!({"ok": true, "completedSteps": [], "menubarRestarted": null})
    );
}

/// What a child that exited with `code` wrote.
fn exited(code: i32, stdout: &str, stderr: &str) -> std::process::Output {
    use std::os::unix::process::ExitStatusExt;
    std::process::Output {
        status: std::process::ExitStatus::from_raw(code << 8),
        stdout: stdout.into(),
        stderr: stderr.into(),
    }
}

#[test]
fn an_update_stops_when_a_child_does_not_acknowledge_success() {
    const OK: &str = r#"{"ok":true}"#;
    let unacknowledged = || {
        [
            exited(0, "not json", ""),
            exited(0, "", ""),
            exited(0, "null", ""),
            exited(0, "true", ""),
            exited(0, "[true]", ""),
            exited(0, "{}", ""),
            exited(0, r#"{"ok":"true"}"#, ""),
            exited(0, r#"{"ok":1}"#, ""),
            exited(0, r#"{"ok":false,"error":"refused"}"#, ""),
            exited(1, OK, ""),
            exited(1, "", OK),
        ]
    };
    let steps: [&[&str]; 3] = [&["install"], &["restart"], &["start-input"]];
    for second in unacknowledged() {
        let shown = format!("{second:?}");
        let mut ran = Vec::new();
        let mut replies = [exited(0, OK, ""), second].into_iter();
        let failed = run_steps(&steps, |step| {
            ran.push(step.join(" "));
            Ok(replies.next().unwrap_or_else(|| exited(0, OK, "")))
        })
        .unwrap()
        .expect_err(&shown);
        assert_eq!(ran, ["install", "restart"], "no next step: {shown}");
        assert_eq!(failed["ok"], false, "{shown}");
        assert_eq!(failed["failedStep"], "restart", "{shown}");
        assert_eq!(failed["completedSteps"], json!(["install"]), "{shown}");
        assert_eq!(failed["failure"]["ok"], false, "{shown}");
        assert!(failed["failure"]["error"].is_string(), "{shown}");
    }
    let refused = run_steps(&steps, |_| {
        Ok(exited(3, r#"{"ok":false,"error":"refused"}"#, ""))
    })
    .unwrap()
    .unwrap_err();
    assert_eq!(
        refused["failure"],
        json!({"ok": false, "error": "refused"}),
        "a child's own failure is kept"
    );
    let done = run_steps(&steps, |_| Ok(exited(0, OK, ""))).unwrap();
    assert_eq!(done.unwrap(), ["install", "restart", "start-input"]);

    for output in unacknowledged() {
        let (moved, report) = helper_moved(&output);
        assert!(!moved, "{output:?}");
        assert_eq!(report["ok"], false, "{output:?}");
    }
    assert!(helper_moved(&exited(0, OK, "")).0);

    // Replies go to stdout, and errors to stderr when stdout says nothing.
    let both = exited(0, OK, r#"{"ok":false}"#);
    assert_eq!(child_reply(&both).unwrap(), json!({"ok": true}));
    let stderr = exited(1, "", r#"{"ok":false,"error":"refused"}"#);
    assert_eq!(child_reply(&stderr).unwrap()["error"], "refused");
}

#[test]
fn an_update_that_cant_stop_the_menu_bar_says_so_and_keeps_the_previous_app() {
    let mut report = json!({"ok": true});
    let error = retire_previous(
        &mut report,
        || {
            Err(Error::new(
                Code::Menubar,
                "The menu bar did not stop within a minute",
            ))
        },
        || panic!("the previous app was removed"),
    )
    .unwrap_err();
    assert_eq!(error.code, Code::Menubar);
    assert_eq!(
        error.error,
        "The menu bar did not stop within a minute, so the previous Atlas.app was kept. Quit the \
         menu bar, then run atlas update again."
    );
    assert_eq!(
        serde_json::to_value(&error).unwrap()["next"],
        "Quit the menu bar, then run atlas update again"
    );
    assert!(report.get("previous").is_none(), "{report}");

    for running in [Some(8123), None] {
        let mut report = json!({"ok": true});
        let port =
            retire_previous(&mut report, || Ok(running), || Ok(json!({"removed": true}))).unwrap();
        assert_eq!(port, running, "restarted only where it ran");
        assert_eq!(report["previous"], json!({"removed": true}));
    }
}

#[test]
fn finishing_an_update_moves_the_menu_bar_onto_the_new_version_or_keeps_the_previous_app() {
    let finished = || json!({"ok": true, "completedSteps": ["install"]});

    let mut restarted_on = None;
    let moved = move_menubar(
        finished(),
        || Ok(Some(8123)),
        |port| {
            restarted_on = Some(port);
            true
        },
    );
    assert_eq!(restarted_on, Some(8123), "restarted on its port");
    assert_eq!(moved["menubarRestarted"], true);
    assert_eq!(moved["ok"], true);

    let none = move_menubar(finished(), || Ok(None), |_| panic!("none ran"));
    assert!(none["menubarRestarted"].is_null(), "{none}");
    assert_eq!(
        move_menubar(finished(), || Ok(Some(8123)), |_| false)["menubarRestarted"],
        false
    );

    let failed = move_menubar(
        finished(),
        || {
            Err(Error::new(
                Code::Menubar,
                "The menu bar did not stop within a minute",
            ))
        },
        |_| panic!("one still running was started again"),
    );
    assert_eq!(failed["ok"], false);
    assert_eq!(failed["failedStep"], "menubar");
    assert_eq!(failed["completedSteps"], json!(["install"]));
    assert_eq!(failed["failure"]["next"], QUIT_MENU_BAR);
    assert!(
        failed["failure"]["error"].as_str().unwrap().ends_with(
            "so the previous Atlas.app was kept. Quit the menu bar, then run atlas update again."
        ),
        "{failed}"
    );
}

#[test]
fn an_update_does_not_take_unloadable_settings_for_no_menu_bar() {
    use atlas_core::test_support::{TestChild, message, permitted};
    if std::env::var_os("ATLAS_ANOTHER_ATLAS").is_some() {
        message("running");
        permitted("done");
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let broken = dir.path().join("broken.toml");
    std::fs::write(&broken, "helper_uid = [").unwrap();

    // Another process of this executable may be the menu bar.
    let mut other = TestChild::spawn(
        std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "update::tests::an_update_does_not_take_unloadable_settings_for_no_menu_bar",
                "--nocapture",
            ])
            .env("ATLAS_ANOTHER_ATLAS", "1"),
    );
    other.expect("running");
    let running = stop_menubar(&broken);
    other.permit("done");
    assert!(other.wait().success());
    let error = running.expect_err("where the menu bar keeps its records is unknown");
    assert_eq!(error.code, Code::Menubar);
    assert_eq!(
        error.error,
        format!(
            "Atlas can't find the menu bar's record while Atlas runs as process {}",
            other.process.id()
        )
    );

    assert_eq!(
        stop_menubar(&broken).unwrap(),
        None,
        "no other Atlas process runs"
    );
}

/// A finish run by hand, with a token that is not the update's, hands no
/// keeper over: it never looks for one.
#[tokio::test]
async fn a_finish_run_by_hand_hands_no_vms_keeper_over() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("config.toml");
    let token = atlas_core::files::Token::new();
    std::fs::write(
        &settings,
        format!(
            "output_dir = \"runs\"\ndefault = \"work\"\n\n[[desktops]]\nkind = \"vm\"\n\
             name = \"work\"\nid = \"{}\"\n",
            &token.as_str()[..24]
        ),
    )
    .unwrap();
    let output = dir.path().join("runs");
    std::fs::create_dir(&output).unwrap();
    std::fs::set_permissions(&output, std::fs::Permissions::from_mode(0o700)).unwrap();

    let finished = update_finish_with(
        &settings,
        None,
        true,
        temporary_client,
        Some(token.as_str()),
    )
    .await
    .unwrap();

    assert_eq!(
        finished,
        json!({"ok": true, "completedSteps": [], "menubarRestarted": null})
    );
}

/// Each keeper an update handed over is asked, a step each by its key and
/// the settings its agent pins, to bring its VM's Atlas to its own build:
/// every answer is kept in order, and one that fails stops none of the rest.
#[test]
fn update_finish_asks_each_handed_over_keeper_to_update_its_guest() {
    let keepers = [
        (
            "vm-0123456789abcdef01234567".to_owned(),
            "/Users/me/.config/atlas.toml".to_owned(),
        ),
        (
            "vm-89abcdef0123456701234567".to_owned(),
            "/Users/me/.config/atlas.toml".to_owned(),
        ),
        (
            "vm-fedcba987654321001234567".to_owned(),
            "/Users/me/.config/atlas.toml".to_owned(),
        ),
    ];
    let mut replies = [
        exited(
            0,
            r#"{"ok":true,"op":"update-guest","state":"updating","desktop":"work"}"#,
            "",
        ),
        exited(
            1,
            r#"{"ok":false,"code":"busy","error":"play is under maintenance, so its Atlas is not updated.","desktop":"play"}"#,
            "",
        ),
        exited(0, "not json", ""),
    ]
    .into_iter();
    let mut ran = Vec::new();

    let vms = guest_updates(&keepers, |step| {
        ran.push(step.join(" "));
        Ok(replies.next().unwrap())
    });

    assert_eq!(
        ran,
        keepers
            .iter()
            .map(|(key, settings)| format!(
                "station update-guest --key {key} --settings {settings}"
            ))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        vms,
        vec![
            json!({"ok": true, "op": "update-guest", "state": "updating", "desktop": "work"}),
            json!({"ok": false, "code": "busy", "desktop": "play",
                "error": "play is under maintenance, so its Atlas is not updated."}),
            json!({"ok": false, "error": "The VM's update step did not report",
                "key": "vm-fedcba987654321001234567"}),
        ]
    );
}

/// A handover that fails stops the handovers after it, but every keeper
/// handed over before it is still asked to update its guest, and the
/// reply keeps both.
#[test]
fn a_failed_handover_still_has_each_keeper_handed_over_before_it_update_its_guest() {
    let keepers = [
        (
            "vm-0123456789abcdef01234567".to_owned(),
            "/Users/me/.config/atlas.toml".to_owned(),
        ),
        (
            "vm-89abcdef0123456701234567".to_owned(),
            "/Users/me/.config/atlas.toml".to_owned(),
        ),
        (
            "vm-fedcba987654321001234567".to_owned(),
            "/Users/me/.config/atlas.toml".to_owned(),
        ),
    ];
    let mut ran = Vec::new();

    let (handed, vms) = keepers_moved(&keepers, |step| {
        ran.push(step.join(" "));
        Ok(match (step[1], step[3]) {
            ("handover", "vm-89abcdef0123456701234567") => exited(
                1,
                r#"{"ok":false,"code":"update","error":"play's new session keeper did not start in time."}"#,
                "",
            ),
            ("handover", _) => exited(0, r#"{"ok":true,"handed":true}"#, ""),
            _ => exited(
                0,
                r#"{"ok":true,"op":"update-guest","state":"updating","desktop":"work"}"#,
                "",
            ),
        })
    })
    .unwrap();

    let first = &keepers[0];
    let second = &keepers[1];
    assert_eq!(
        ran,
        vec![
            format!("station handover --key {} --settings {}", first.0, first.1),
            format!(
                "station handover --key {} --settings {}",
                second.0, second.1
            ),
            format!(
                "station update-guest --key {} --settings {}",
                first.0, first.1
            ),
        ]
    );
    let failed = handed.unwrap_err();
    assert_eq!(
        failed["failedStep"],
        format!(
            "station handover --key {} --settings {}",
            second.0, second.1
        )
    );
    assert_eq!(failed["completedSteps"].as_array().unwrap().len(), 1);
    assert_eq!(
        vms,
        vec![json!({"ok": true, "op": "update-guest", "state": "updating", "desktop": "work"})]
    );
}

#[test]
fn an_update_of_vms_alone_fails_naming_each_vm_left_as_it_was_in_plain_words() {
    let brought = vms_brought(vec![
        json!({"ok": true, "desktop": "work", "state": "updating"}),
        json!({"ok": true, "desktop": "home", "state": "owed", "why": "home is not running."}),
    ]);
    let left = vms_brought(vec![
        json!({"ok": true, "desktop": "work", "state": "updated"}),
        json!({"ok": true, "desktop": "test", "state": "refused", "why": "The copy failed.",
            "next": "Run atlas update --retry-vms to try again."}),
        json!({"ok": false, "desktop": "lab", "code": "busy",
            "error": "lab is under maintenance, so its Atlas is not updated."}),
    ]);

    assert_eq!(brought["ok"], true, "{brought}");
    assert!(brought.get("error").is_none());
    assert_eq!(left["ok"], false, "{left}");
    assert_eq!(
        left["error"],
        "Atlas in test was not updated: The copy failed. Atlas in lab was not updated: lab is \
         under maintenance, so its Atlas is not updated."
    );
    assert!(!left["error"].as_str().unwrap().contains("atlas update"));
}
