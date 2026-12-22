use super::*;
use std::fs;

fn temporary_client(config: Config) -> Result<Client> {
    let controller = atlas_control::Controller::at(
        config.helper_uid,
        &config.output_dir.parent().unwrap().join("state"),
    );
    let mut client = Client::new(config)?;
    client.controller = controller;
    Ok(client)
}

#[tokio::test]
async fn a_waiter_arriving_during_download_refuses_the_swap_under_ownership() {
    use atlas_core::host::Host;

    let directory = tempfile::tempdir().unwrap();
    let request = directory.path().join("onboarding.json");
    let paths = SetupPaths {
        home: directory.path(),
        request: Some(&request),
    };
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
        paths,
        Some((&client, &directory.path().join("new-atlas"))),
    )
    .await
    .unwrap();

    let worker = HostSession::new(Host::Named, "worker").unwrap();
    atlas_client::test_support::waiting_note(&directory.path().join("state"), Some(&worker));

    let error = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        preflight(
            &settings,
            paths,
            Some((&client, &directory.path().join("new-atlas"))),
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
            run(
                &settings,
                crate::cli::Update {
                    allow_unnotarized: false,
                    force,
                    version: None,
                    check: false,
                },
                &|| temporary_client(Config::load(&settings)?),
                false,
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

#[tokio::test]
async fn only_a_missing_installed_configuration_allows_an_update_before_first_setup() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let request = home.join("onboarding.json");
    let paths = SetupPaths {
        home,
        request: Some(&request),
    };
    let settings = home.join(atlas_core::config::SETTINGS);
    let load = |path: &Path| Config::load(path).and_then(temporary_client);
    assert!(
        admit(&settings, paths, load(&settings))
            .await
            .unwrap()
            .is_none()
    );
    preflight(&settings, paths, None).await.unwrap();
    let other = home.join("missing.toml");
    assert!(admit(&other, paths, load(&other)).await.is_err());

    let folder = settings.parent().unwrap();
    symlink(home.join("absent"), folder).unwrap();
    assert!(admit(&settings, paths, load(&settings)).await.is_err());
    fs::remove_file(folder).unwrap();
    fs::create_dir(folder).unwrap();
    symlink(home.join("absent"), &settings).unwrap();
    assert!(admit(&settings, paths, load(&settings)).await.is_err());
    fs::remove_file(&settings).unwrap();
    fs::write(&settings, "helper_uid = [").unwrap();
    assert!(admit(&settings, paths, load(&settings)).await.is_err());
    fs::write(
        &settings,
        include_str!("../../../../../examples/config.toml"),
    )
    .unwrap();
    assert_eq!(
        preflight(&settings, paths, None).await.unwrap_err().code,
        Code::Update
    );
    assert!(admit(&other, paths, load(&other)).await.is_err());
}

#[tokio::test]
async fn an_update_before_setup_refuses_live_records_ownership_and_pending_changes() {
    use atlas_control::Controller;
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let request = home.join("onboarding.json");
    let paths = SetupPaths {
        home,
        request: Some(&request),
    };
    let settings = home.join(atlas_core::config::SETTINGS);
    let data = home.join("Library/Application Support/Atlas");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("setup-503.123.uninstalled.json"), "archive").unwrap();
    let check = async || preflight(&settings, paths, None).await;
    check().await.unwrap();
    fs::write(data.join("setup-503.json"), "unreadable").unwrap();
    assert!(check().await.is_err());
    fs::rename(
        data.join("setup-503.json"),
        data.join("setup-503.124.uninstalled.json"),
    )
    .unwrap();
    let control = Controller::at(60001, &home.join("Library/Caches/Atlas"));
    let held = control.acquire(false).unwrap();
    assert!(check().await.is_err());
    drop(held);
    let guard = check().await.unwrap();
    assert_eq!(control.acquire(false).unwrap_err().code, Code::Busy);
    drop(guard);
    drop(control.acquire(false).unwrap());
    control.note_stop(true).unwrap();
    assert!(check().await.is_err());
    control.note_stop(false).unwrap();
    let claim = control.quarantine().unwrap();
    let generation = claim.generation().to_owned();
    drop(claim);
    assert!(check().await.is_err());
    assert_eq!(control.pending().unwrap(), [generation]);
}

#[tokio::test]
async fn stopped_or_reconfigured_helpers_refuse_even_a_forced_update() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let request = home.join("onboarding.json");
    let paths = SetupPaths {
        home,
        request: Some(&request),
    };
    let settings = home.join("settings.toml");
    let stage = home.join("new-atlas");
    let write = |uid| {
        let fixture = format!(
            "helper_uid = {uid}\nsocket_path = \"helper/missing.sock\"\n\
            identity_probe = \"atlas\"\ninput_socket = \"input.sock\"\noutput_dir = \"runs\"\n",
        );
        fs::write(&settings, fixture).unwrap()
    };
    write(60001);
    let client = temporary_client(Config::load(&settings).unwrap()).unwrap();
    client.controller.note_stop(true).unwrap();
    let args = crate::cli::Update {
        allow_unnotarized: false,
        force: true,
        version: None,
        check: false,
    };
    let error = run(&settings, args, &|| Ok(client.clone()), true)
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::Stopped);
    assert_eq!(
        preflight(&settings, paths, Some((&client, &stage)))
            .await
            .unwrap_err()
            .code,
        Code::Stopped
    );
    client.controller.note_stop(false).unwrap();
    write(60002);
    assert_eq!(
        preflight(&settings, paths, Some((&client, &stage)))
            .await
            .unwrap_err()
            .code,
        Code::Update
    );
    fs::remove_file(&settings).unwrap();
    assert_eq!(
        preflight(&settings, paths, Some((&client, &stage)))
            .await
            .unwrap_err()
            .code,
        Code::Update
    );
}

#[tokio::test]
async fn settings_changed_while_checking_stop_refuse_the_swap() {
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::UnixListener,
    };

    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let request = home.join("onboarding.json");
    let paths = SetupPaths {
        home,
        request: Some(&request),
    };
    let settings = home.join("settings.toml");
    let stage = home.join("new-atlas");
    fs::write(
        &settings,
        "helper_uid = 60001\nsocket_path = \"helper/missing.sock\"\n\
         identity_probe = \"atlas\"\ninput_socket = \"input.sock\"\noutput_dir = \"runs\"\n",
    )
    .unwrap();
    let mut client = temporary_client(Config::load(&settings).unwrap()).unwrap();
    client.input_peer_uid = Some(nix::unistd::getuid().as_raw());
    let input = UnixListener::bind(&client.config.input_socket).unwrap();
    let answer = async {
        let (peer, _) = input.accept().await.unwrap();
        let mut peer = BufReader::new(peer);
        let mut line = String::new();
        peer.read_line(&mut line).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["op"], "hello");
        let mut changed = client.config.clone();
        changed.output_dir = home.join("other-runs");
        fs::write(&settings, changed.to_toml().unwrap()).unwrap();
        peer.get_mut()
            .write_all(b"{\"ok\":true,\"held\":false}\n")
            .await
            .unwrap();
    };
    let check = preflight(&settings, paths, Some((&client, &stage)));
    let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        tokio::join!(check, answer)
    })
    .await
    .unwrap();
    assert_eq!(result.unwrap_err().code, Code::Update);
}

/// Only missing settings mean "not set up"; a broken file is an error.
#[tokio::test]
async fn finishing_an_update_needs_settings_that_load() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("config.toml");
    let finish = async |settings| update_finish_using(settings, None, false, Client::new).await;
    let finished = finish(&missing).await.unwrap();
    assert_eq!(finished, json!({"ok": true, "next": "atlas init"}));

    let broken = dir.path().join("broken.toml");
    std::fs::write(&broken, "helper_uid = [").unwrap();
    let error = finish(&broken).await.unwrap_err();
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
    let root = tempfile::tempdir().unwrap();
    let settings = root.path().join("missing.toml");
    let mut report = json!({"ok": true});
    let error = retire_previous(
        &settings,
        None,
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
        let port = retire_previous(
            &settings,
            None,
            &mut report,
            || Ok(running),
            || Ok(json!({"removed": true})),
        )
        .unwrap();
        assert_eq!(port, running, "restarted only where it ran");
        assert_eq!(report["previous"], json!({"removed": true}));
    }
}

#[test]
fn changed_settings_keep_the_previous_app_and_handover_record() {
    let root = tempfile::tempdir().unwrap();
    let settings = root.path().join("settings.toml");
    let mut report = json!({"ok":true});
    let result = retire_previous(
        &settings,
        None,
        &mut report,
        || {
            fs::write(
                &settings,
                include_str!("../../../../../examples/config.toml"),
            )
            .unwrap();
            Ok(None)
        },
        || panic!("the previous app and handover record were removed"),
    );
    assert_eq!(result.unwrap_err().code, Code::Update);
    assert!(report.get("previous").is_none());
    let result = retire_previous(
        &settings,
        None,
        &mut report,
        || panic!("the new configuration's menu bar was stopped"),
        || panic!("the previous app and handover record were removed"),
    );
    assert_eq!(result.unwrap_err().code, Code::Update);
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
fn only_a_window_left_open_before_setup_must_be_opened_again() {
    let fresh = json!({"helper": {"next": "atlas init"}});
    assert!(left_open(&fresh, || true));
    assert!(!left_open(&fresh, || false));
    let restarted = json!({"helper": {"next": "atlas init"}, "menubarRestarted": true});
    assert!(!left_open(&restarted, || true));
    assert!(!left_open(&json!({"helper": {"ok": true}}), || true));
}

#[test]
fn what_the_activity_keeps_may_change_during_an_update_but_not_the_helper() {
    let root = tempfile::tempdir().unwrap();
    let settings = root.path().join("settings.toml");
    let example = include_str!("../../../../../examples/config.toml");
    fs::write(&settings, example).unwrap();
    let mut expected = Config::load(&settings).unwrap();
    require_settings(&settings, Some(&expected)).unwrap();

    expected.activity.keep_days += 1;
    require_settings(&settings, Some(&expected)).unwrap();
    assert!(require_settings(&settings, None).is_err());

    let mut moved = expected.clone();
    moved.output_dir = root.path().join("elsewhere");
    assert!(require_settings(&settings, Some(&moved)).is_err());
    expected.helper_uid += 1;
    assert!(require_settings(&settings, Some(&expected)).is_err());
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
    // Before setup it is another command, such as the setup window's.
    let fresh = stop_menubar(&dir.path().join("missing.toml"));
    other.permit("done");
    assert_eq!(fresh.unwrap(), None);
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
