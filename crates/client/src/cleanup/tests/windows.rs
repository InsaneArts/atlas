//! The windows a browser opened for a task's web pages: closed with the
//! quits, each by its close button, and kept pending whenever it did not
//! close for certain.
use super::*;
use crate::activity_log::{self, Op, Row};

/// When the process that showed the window started.
const START: Start = [123, 456];

/// Window 4821 of Google Chrome, process 812.
fn window() -> Owned {
    Owned::Window {
        app: "Google Chrome".into(),
        pid: 812,
        start: START,
        number: 4821,
    }
}

/// What `task`'s record says of its window.
fn window_state(place: &Place, task: &Task) -> State {
    Tasks::at(&place.output)
        .load(task.key())
        .unwrap()
        .claims()
        .find_map(|(owned, state)| owned.same(&window()).then_some(state))
        .unwrap()
}

fn activity(place: &Place, mut row: Row) {
    row.at = Some(atlas_core::time::timestamp().to_string());
    activity_log::append(&place.output, &row).unwrap();
}

fn opened(place: &Place, task: &Task) {
    activity(
        place,
        Row {
            operation: Some(Op::Run),
            session: Some(task.session().to_string()),
            task: task.name().map(|_| task.key().to_string()),
            verb: Some("open".into()),
            app: Some("Google Chrome".into()),
            ok: Some(true),
            ..Row::default()
        },
    );
    place.claim(task, window());
}

#[tokio::test]
async fn the_person_or_another_task_may_have_used_the_browser_window() {
    let key = session("shared");
    let other = Task::of(&key, Some("other")).unwrap();
    let task = default_task(&key);
    let input = Row {
        operation: Some(Op::Input),
        session: Some(key.to_string()),
        task: Some(other.key().to_string()),
        app: Some("Google Chrome".into()),
        ok: Some(true),
        ..Row::default()
    };
    for row in [
        Row {
            actor: Some("viewer".into()),
            operation: Some(Op::Input),
            ..Row::default()
        },
        Row {
            actor: Some("viewer".into()),
            operation: Some(Op::Run),
            ..Row::default()
        },
        input.clone(),
        Row {
            app: Some("com.google.Chrome".into()),
            ..input.clone()
        },
        Row {
            session: Some(session("different").to_string()),
            task: None,
            ..input.clone()
        },
        Row {
            app: None,
            ..input.clone()
        },
        Row {
            operation: Some(Op::Run),
            verb: Some("open-link".into()),
            app: None,
            ..input
        },
    ] {
        let place = Place::new();
        opened(&place, &task);
        activity(&place, row);
        let fake = Fake::at(&place.root);
        fake.windows.borrow_mut().push((812, 4821));
        let scope = own(&key);
        let preview = preview(&fake, &place.output, &scope, &place.loaded(&scope))
            .await
            .unwrap();
        assert_eq!(preview["steps"][0]["keep"], "shared-window");
        assert_eq!(window_state(&place, &task), State::Made);

        let reply = place.apply(&fake, &scope).await;
        assert_eq!(states(&reply), ["kept"]);
        assert_eq!(reply["steps"][0]["reason"], "shared-window");
        assert_eq!(window_state(&place, &task), State::Kept);
        assert!(!fake.logged().iter().any(|done| done.starts_with("close")));
    }
}

#[tokio::test]
async fn another_tasks_separate_browser_launch_and_read_only_checks_do_not_share_a_window() {
    let place = Place::new();
    let key = session("separate");
    let task = Task::of(&key, Some("a")).unwrap();
    let other = Task::of(&key, Some("b")).unwrap();
    opened(&place, &task);
    let launch = crate::doing::Doing::open(Some("Google Chrome"), &["https://example.org".into()]);
    let mut row = Row {
        operation: Some(Op::Run),
        session: Some(key.to_string()),
        task: Some(other.key().to_string()),
        ok: Some(true),
        ..Row::default()
    };
    launch.fill(&mut row, true, None);
    activity(&place, row.clone());
    place.claim(
        &other,
        Owned::Window {
            app: "Google Chrome".into(),
            pid: 812,
            start: START,
            number: 4822,
        },
    );
    for operation in [Op::Read, Op::Screenshot, Op::Apps] {
        activity(
            &place,
            Row {
                operation: Some(operation),
                verb: None,
                ..row.clone()
            },
        );
    }
    activity(
        &place,
        Row {
            operation: Some(Op::Input),
            verb: Some("click".into()),
            task: Some(task.key().to_string()),
            ..row.clone()
        },
    );
    activity(
        &place,
        Row {
            operation: Some(Op::Input),
            verb: Some("type".into()),
            app: Some("TextEdit".into()),
            ..row
        },
    );
    let fake = Fake::at(&place.root);
    fake.windows.borrow_mut().extend([(812, 4821), (812, 4822)]);
    let scope = Scope {
        task: Some(task.key().clone()),
        ..own(&key)
    };
    let reply = place.apply(&fake, &scope).await;
    assert_eq!(states(&reply), ["done"]);
    assert_eq!(fake.logged(), ["close window 4821"]);
    assert_eq!(*fake.windows.borrow(), [(812, 4822)]);
}

#[tokio::test]
async fn a_retry_checks_current_ownership_and_activity_before_pressing_again() {
    let key = session("retry");
    let task = default_task(&key);
    let other = default_task(&session("other"));
    for change in [
        "gone",
        "other claim",
        "personal input",
        "damaged log",
        "empty log",
    ] {
        let place = Place::new();
        opened(&place, &task);
        let fake = Fake::at(&place.root);
        fake.windows.borrow_mut().push((812, 4821));
        fake.closes
            .borrow_mut()
            .insert(4821, Ok(Closed::NotShown("hidden".into())));
        let first = place.apply(&fake, &own(&key)).await;
        assert_eq!(states(&first), ["failed"]);
        match change {
            "gone" => Claims::in_store(Tasks::at(&place.output), task.clone())
                .settle_all(&[(window(), State::Gone)])
                .unwrap(),
            "other claim" => place.claim(&other, window()),
            "personal input" => activity(
                &place,
                Row {
                    actor: Some("viewer".into()),
                    operation: Some(Op::Input),
                    ..Row::default()
                },
            ),
            "damaged log" => fs::write(place.output.join(activity_log::FILE), b"broken").unwrap(),
            "empty log" => fs::write(place.output.join(activity_log::FILE), b"").unwrap(),
            _ => unreachable!(),
        }
        let second = place.apply(&fake, &own(&key)).await;
        assert_eq!(second["receipt"], first["receipt"]);
        assert_eq!(states(&second), ["kept"], "{change}");
        assert_eq!(fake.logged(), ["close window 4821"], "{change}");
        let state = if change == "gone" {
            State::Gone
        } else {
            State::Kept
        };
        assert_eq!(window_state(&place, &task), state);
        if change == "other claim" {
            assert_eq!(window_state(&place, &other), State::Made);
        }
    }
}

#[test]
fn a_window_closes_with_the_quits_and_nothing_waits_for_it() {
    let plan = Token::new();
    let install = Token::new();
    let work: Vec<plan::Undoable> = [
        Owned::Plan { id: plan.clone() },
        Owned::Install {
            id: install.clone(),
            app: "Probe".into(),
        },
        window(),
    ]
    .into_iter()
    .map(|owned| plan::Undoable { owned, claimed: 1 })
    .collect();

    let mut steps = Vec::new();
    plan::merge(&mut steps, &work);
    let planned: Vec<(&Step, &[u32])> = steps
        .iter()
        .map(|entry| (&entry.step, entry.after.as_slice()))
        .collect();
    assert_eq!(
        planned,
        [
            (
                &Step::Quit {
                    bundles: vec![Bundle::Install(install.clone())]
                },
                &[][..]
            ),
            (
                &Step::CloseWindow {
                    app: "Google Chrome".into(),
                    pid: 812,
                    start: START,
                    window: 4821
                },
                &[][..]
            ),
            (&Step::UndoPlan { plan }, &[1][..]),
            (
                &Step::RemoveInstall {
                    install,
                    app: "Probe".into()
                },
                &[1, 3][..]
            ),
        ]
    );

    plan::merge(&mut steps, &work);
    assert_eq!(steps.len(), 4, "a window is planned once");
}

#[tokio::test]
async fn a_window_a_browser_opened_for_the_task_is_closed_and_settled_gone() {
    let place = Place::new();
    let key = session("window");
    let task = default_task(&key);
    opened(&place, &task);
    let plan = plan_claimed(&place, &task);
    let fake = Fake::at(&place.root);
    fake.windows.borrow_mut().push((812, 4821));

    let reply = place.apply(&fake, &own(&key)).await;

    assert_eq!(kinds(&reply), ["close-window", "undo-plan"]);
    assert_eq!(reply["steps"][0]["app"], "Google Chrome");
    assert_eq!(reply["steps"][0]["window"], 4821);
    assert_eq!(
        fake.logged(),
        ["close window 4821".to_owned(), format!("undo {plan}")]
    );
    assert_eq!(reply["state"], "complete");
    assert_eq!(window_state(&place, &task), State::Gone);
}

#[tokio::test]
async fn a_window_already_closed_is_done_without_pressing_anything() {
    let place = Place::new();
    let key = session("closed");
    let task = default_task(&key);
    opened(&place, &task);
    let fake = Fake::at(&place.root);

    let reply = place.apply(&fake, &own(&key)).await;

    assert_eq!(states(&reply), ["done"]);
    assert_eq!(reply["steps"][0]["alreadyGone"], true);
    assert!(fake.logged().is_empty());
    assert_eq!(window_state(&place, &task), State::Gone);
}

#[tokio::test]
async fn a_window_without_a_close_button_stays_pending_for_the_next_cleanup() {
    let place = Place::new();
    let key = session("no-button");
    let task = default_task(&key);
    opened(&place, &task);
    let fake = Fake::at(&place.root);
    fake.windows.borrow_mut().push((812, 4821));
    fake.closes.borrow_mut().insert(
        4821,
        Err(Error::new(
            Code::Elements,
            "The window shows no close button that Accessibility can press",
        )),
    );

    let first = place.apply(&fake, &own(&key)).await;
    assert_eq!(states(&first), ["failed"]);
    assert_eq!(first["steps"][0]["reason"], "helper");
    assert_eq!(first["steps"][0]["retry"], true);
    assert_eq!(
        first["steps"][0]["error"],
        "The window shows no close button that Accessibility can press"
    );
    assert_eq!(first["uncertain"], false);
    assert_eq!(window_state(&place, &task), State::Made);

    let second = place.apply(&fake, &own(&key)).await;
    assert_eq!(second["receipt"], first["receipt"], "the same receipt");
    assert_eq!(states(&second), ["done"]);
    assert_eq!(window_state(&place, &task), State::Gone);
}

#[tokio::test]
async fn a_window_still_open_after_its_close_button_was_pressed_fails_and_stays_claimed() {
    let place = Place::new();
    let key = session("still-open");
    let task = default_task(&key);
    opened(&place, &task);
    let fake = Fake::at(&place.root);
    fake.windows.borrow_mut().push((812, 4821));
    let said = "Window 4821 of Google Chrome was still open 5 seconds after its close button \
                was pressed; it may be asking something first";
    fake.closes
        .borrow_mut()
        .insert(4821, Ok(Closed::StillOpen(said.into())));

    let reply = place.apply(&fake, &own(&key)).await;

    assert_eq!(states(&reply), ["failed"]);
    assert_eq!(reply["steps"][0]["reason"], "still-open");
    assert_eq!(reply["steps"][0]["retry"], true);
    assert_eq!(reply["steps"][0]["error"], said);
    assert_eq!(reply["state"], "incomplete");
    assert_eq!(window_state(&place, &task), State::Made);
}

#[tokio::test]
async fn a_window_open_but_not_on_screen_fails_and_stays_claimed() {
    let place = Place::new();
    let key = session("not-shown");
    let task = default_task(&key);
    opened(&place, &task);
    let fake = Fake::at(&place.root);
    fake.windows.borrow_mut().push((812, 4821));
    let said = "Window 4821 of Google Chrome is open but not on screen (minimized, hidden or on \
                another Space), so its close button was not pressed";
    fake.closes
        .borrow_mut()
        .insert(4821, Ok(Closed::NotShown(said.into())));

    let reply = place.apply(&fake, &own(&key)).await;

    assert_eq!(states(&reply), ["failed"]);
    assert_eq!(reply["steps"][0]["reason"], "not-shown");
    assert_eq!(reply["steps"][0]["retry"], true);
    assert_eq!(reply["steps"][0]["error"], said);
    assert_eq!(window_state(&place, &task), State::Made);
}

#[tokio::test]
async fn an_uncertain_press_ends_the_run_and_leaves_the_window_claimed() {
    let place = Place::new();
    let key = session("uncertain");
    let task = default_task(&key);
    opened(&place, &task);
    plan_claimed(&place, &task);
    let fake = Fake::at(&place.root);
    fake.windows.borrow_mut().push((812, 4821));
    fake.closes.borrow_mut().insert(
        4821,
        Err(Error::new(
            Code::Uncertain,
            "Input service reported an uncertain outcome",
        )
        .uncertain()),
    );

    let reply = place.apply(&fake, &own(&key)).await;

    assert_eq!(states(&reply), ["uncertain", "pending"]);
    assert_eq!(reply["state"], "uncertain");
    assert_eq!(reply["uncertain"], true);
    assert_eq!(fake.logged(), ["close window 4821"], "nothing after it ran");
    assert_eq!(window_state(&place, &task), State::Made);
}

#[tokio::test]
async fn a_stop_during_a_close_blocks_the_step_and_preserves_its_claim() {
    let place = Place::new();
    let key = session("close-stopped");
    let task = default_task(&key);
    opened(&place, &task);
    let fake = Fake::at(&place.root);
    fake.windows.borrow_mut().push((812, 4821));
    fake.closes.borrow_mut().insert(4821, Err(Error::stopped()));
    let reply = place.apply(&fake, &own(&key)).await;
    assert_eq!(states(&reply), ["blocked"]);
    assert_eq!(reply["steps"][0]["reason"], "stopped");
    assert_eq!(window_state(&place, &task), State::Made);
}

#[tokio::test]
async fn a_window_is_not_closed_while_an_earlier_outcome_is_unknown() {
    let place = Place::new();
    let key = session("unknown");
    let task = default_task(&key);
    opened(&place, &task);
    let fake = Fake::at(&place.root);
    fake.windows.borrow_mut().push((812, 4821));
    fake.unknown.set(true);

    let reply = place.apply(&fake, &own(&key)).await;

    assert_eq!(states(&reply), ["blocked"]);
    assert_eq!(reply["steps"][0]["reason"], "uncertain");
    assert!(fake.logged().is_empty());
    assert_eq!(window_state(&place, &task), State::Made);
}

#[tokio::test]
async fn the_browser_that_opened_a_window_stays_listed_and_is_never_quit() {
    let place = Place::new();
    let key = session("browser");
    let task = default_task(&key);
    place.claim(
        &task,
        Owned::Launch {
            app: "Google Chrome".into(),
        },
    );
    opened(&place, &task);
    let fake = Fake::at(&place.root);
    fake.running(
        812,
        "Google Chrome",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    );
    fake.windows.borrow_mut().push((812, 4821));

    let scope = own(&key);
    let preview = preview(&fake, &place.output, &scope, &place.loaded(&scope))
        .await
        .unwrap();
    assert_eq!(kinds(&preview), ["close-window"]);
    assert_eq!(preview["steps"][0]["present"], true);
    assert_eq!(preview["steps"][0]["shown"], true);
    assert!(
        !fake.logged().iter().any(|done| done.starts_with("close")),
        "a preview presses nothing"
    );

    let reply = place.apply(&fake, &scope).await;
    assert_eq!(kinds(&reply), ["close-window"]);
    assert_eq!(fake.logged().last().unwrap(), "close window 4821");
    assert_eq!(fake.apps().await.unwrap().rows().len(), 1, "nothing quit");
    let left = json!([{"app": "Google Chrome", "why": "opened by name"}]);
    assert_eq!(preview["left"], left);
    assert_eq!(reply["left"], left);
}

#[tokio::test]
async fn a_preview_says_a_window_the_agent_already_closed_is_no_longer_open() {
    let place = Place::new();
    let key = session("preview-closed");
    let task = default_task(&key);
    opened(&place, &task);
    let fake = Fake::at(&place.root);

    let scope = own(&key);
    let preview = preview(&fake, &place.output, &scope, &place.loaded(&scope))
        .await
        .unwrap();

    assert_eq!(kinds(&preview), ["close-window"]);
    assert_eq!(preview["steps"][0]["present"], false);
    assert_eq!(preview["steps"][0]["shown"], false);
    assert!(
        !fake.logged().iter().any(|done| done.starts_with("close")),
        "a preview presses nothing"
    );
}

/// A helper window as its window list gives it: window `number` of Google
/// Chrome's process 812.
fn listed(number: i64) -> Value {
    json!({"number": number, "pid": 812, "owner": "Google Chrome", "title": null,
        "layer": 0, "alpha": 1.0, "bounds": {"x": 0, "y": 0, "width": 100, "height": 100}})
}

/// What the real hands make of the task's window when the helper has the
/// windows numbered `open` open, of process 812 started at `start`, and
/// shows those numbered `shown` on screen; a daemon that cannot list
/// windows off screen is `older`. Only the window lists and browser identity are read.
async fn closing_live(
    older: bool,
    open: &[i64],
    start: impl Into<Option<Start>>,
    shown: &[i64],
) -> Result<Closed> {
    use crate::{cleanup::live::Live, test_support::Helper};
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let helper = if older {
        helper.without_off_screen()
    } else {
        helper
    };
    let (ownership, _) = client.controller.acquire_for_cleanup().unwrap();
    let live = Live::acting(&client, &ownership, false);
    let starts = start
        .into()
        .map_or_else(|| json!({}), |start| json!({"812": start}));
    helper
        .serve(
            live.close_window("Google Chrome", 812, START, 4821),
            |request| {
                if request["op"] == "apps" {
                    return Some(json!({"ok": true, "starts": starts, "apps": [
                        {"pid": 812, "name":"Google Chrome", "bundleId":"com.google.Chrome"}
                    ]}));
                }
                assert_eq!(request["op"], "windows", "nothing is pressed");
                let numbers = if request["offScreen"] == true {
                    open
                } else {
                    shown
                };
                let windows: Vec<Value> = numbers.iter().map(|number| listed(*number)).collect();
                Some(json!({"ok": true, "starts": starts, "windows": windows}))
            },
        )
        .await
}

#[tokio::test]
async fn a_window_is_gone_only_when_its_process_no_longer_has_it_on_screen_or_off() {
    assert_eq!(
        closing_live(false, &[4820], START, &[4820]).await.unwrap(),
        Closed::AlreadyGone
    );
    assert_eq!(
        closing_live(false, &[4821], [999, 1], &[4821])
            .await
            .unwrap(),
        Closed::AlreadyGone,
        "the same process ID started again is another process"
    );
    let Closed::NotShown(said) = closing_live(false, &[4820, 4821], START, &[4820])
        .await
        .unwrap()
    else {
        panic!("a minimized window is open, not gone");
    };
    assert!(said.contains("not on screen"), "{said}");
}

#[tokio::test]
async fn a_window_without_a_process_start_is_neither_closed_nor_settled() {
    let error = closing_live(false, &[4821], None, &[4821])
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::Windows);
    assert!(!error.uncertain);
}

#[tokio::test]
async fn stopping_during_a_window_check_prevents_the_close_button_look_and_press() {
    use crate::{cleanup::live::Live, test_support::Helper};
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let (ownership, _) = client.controller.acquire_for_cleanup().unwrap();
    let live = Live::acting(&client, &ownership, false);
    let error = helper
        .serve(
            live.close_window("Google Chrome", 812, START, 4821),
            |request| {
                assert_eq!(request["op"], "windows");
                client.controller.note_stop(true).unwrap();
                Some(json!({"ok": true, "starts": {"812": START}, "windows": [listed(4821)]}))
            },
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::Stopped);
    assert!(client.controller.pending().unwrap().is_empty());
}

#[tokio::test]
async fn a_window_is_never_settled_by_a_helper_that_cannot_list_windows_off_screen() {
    let error = closing_live(true, &[], START, &[]).await.unwrap_err();
    assert_eq!(error.code, Code::Daemon);
    assert!(!error.uncertain);
}

#[tokio::test]
async fn missing_older_activity_does_not_protect_a_later_window_with_complete_history() {
    let place = Place::new();
    let key = session("rotation");
    let task = default_task(&key);
    place.claim(&task, window());
    tokio::time::sleep(std::time::Duration::from_millis(12)).await;
    activity(
        &place,
        Row {
            operation: Some(Op::Run),
            verb: Some("open".into()),
            ..Row::default()
        },
    );
    place.claim(
        &task,
        Owned::Window {
            app: "Google Chrome".into(),
            pid: 812,
            start: START,
            number: 4822,
        },
    );
    let fake = Fake::at(&place.root);
    fake.windows.borrow_mut().extend([(812, 4821), (812, 4822)]);
    let result = place.apply(&fake, &own(&key)).await;
    assert_eq!(fake.logged(), ["close window 4822"]);
    assert_eq!(window_state(&place, &task), State::Kept);
    assert_eq!(result["ok"], true);
}

#[tokio::test]
async fn a_window_claim_with_a_mismatched_task_name_never_authorizes_a_close() {
    let place = Place::new();
    let key = session("corrupt-name");
    let task = default_task(&key);
    opened(&place, &task);
    let tasks = Tasks::at(&place.output);
    tasks
        .update(&task, 1, |record| {
            record.name = Task::of(&key, Some("different"))?.name().cloned();
            Ok(())
        })
        .unwrap();
    let fake = Fake::at(&place.root);
    fake.windows.borrow_mut().push((812, 4821));
    let scope = own(&key);
    let result = preview(&fake, &place.output, &scope, &place.loaded(&scope)).await;
    assert!(result.is_err());
    assert!(
        apply(
            &fake,
            &place.output,
            &scope,
            &place.loaded(&scope),
            Actor::Agent,
            None
        )
        .await
        .is_err()
    );
    assert!(fake.logged().is_empty());
    assert_eq!(window_state(&place, &task), State::Made);
}

#[tokio::test]
async fn viewer_and_adopter_cleanup_require_agent_permission_without_collecting_pictures() {
    use crate::{cleanup::live::Live, sign_ins::Listed, test_support::Helper};
    use atlas_core::{
        screen::{elements::Element, windows::Bounds},
        session::{ASKS, ELEMENT_ACTIONS, FOCUS_APP, FOCUS_DOCK, FOCUS_WINDOW, LOOKS},
        test_support::UID,
    };
    for actor in [Actor::Agent, Actor::Viewer] {
        let directory = tempfile::tempdir().unwrap();
        let (mut client, helper) = Helper::client(directory.path(), UID);
        client.actor = actor;
        if actor == Actor::Agent {
            client.host_session = Some(HostSession::new(Host::Named, "adopter").unwrap());
        }
        client.config.activity.pictures_before_actions = true;
        client.listed = Some(Listed::Unknown);
        let helper = helper.serving_input(
            &client,
            &[
                LOOKS,
                ELEMENT_ACTIONS,
                FOCUS_APP,
                FOCUS_DOCK,
                FOCUS_WINDOW,
                ASKS,
            ],
        );
        let (ownership, _) = client.controller.acquire_for_cleanup().unwrap();
        let live = Live::acting(&client, &ownership, false);
        let frame = Bounds {
            x: 0.,
            y: 0.,
            width: 100.,
            height: 100.,
        };
        let elements = [
            Element {
                role: Some("AXWindow".into()),
                window: Some(frame.clone()),
                ..Element::default()
            },
            Element {
                index: 1,
                depth: 1,
                role: Some("AXButton".into()),
                subrole: Some("AXCloseButton".into()),
                window: Some(frame),
                ..Element::default()
            },
        ];
        let mut ops = Vec::new();
        let error = helper.serve(live.close_window("Google Chrome",812,START,4821), |request| {
            match request["op"].as_str() {
                Some("apps") => Some(json!({"ok":true,"apps":[{"pid":812,"name":"Google Chrome","bundleId":"com.google.Chrome"}], "starts":{"812":START}})),
                Some("windows") => Some(json!({"ok":true, "windows":[listed(4821)],"starts":{"812":START}})),
                Some("elements") => Some(json!({"ok":true,"elements":elements,"look":"8123abc","truncated":false})),
                Some("acquire") => {
                    assert_eq!(request["person"],false);
                    ops.push("acquire");
                    Some(json!({"ok":true}))
                }
                Some("input") => {
                    assert_eq!(request["asking"]["unknown"],true);
                    assert_eq!(request["actions"],json!([{"type":"press","ref":"8123abc.1"}]));
                    assert_eq!(request["expect"]["window"],4821);
                    ops.push("input");
                    Some(json!({"ok":false,"code":"waiting-for-person","error":"Atlas asked the person", "performed":0, "partial":false,"uncertain":false,"ask":{"account":"example.org"}}))
                }
                Some("release") => {ops.push("release"); Some(json!({"ok":true}))}
                _ => panic!("unexpected request {request}"),
            }
        }).await.unwrap_err();
        assert_eq!(error.code, Code::Denied, "{error}");
        assert!(!error.error.contains("asked"));
        assert!(!error.uncertain);
        assert_eq!(ops, ["acquire", "input", "release"]);
        assert!(!helper.log().iter().any(|op| op.contains("frame")));
        assert!(client.controller.pending().unwrap().is_empty());
    }
}

#[tokio::test]
async fn damaged_permissions_are_revoked_before_unrelated_input_and_never_allow_a_close() {
    for contents in [b"broken".to_vec(), vec![b' '; 256 * 1024 + 1]] {
        let place = Place::new();
        let key = session("damaged");
        let task = default_task(&key);
        opened(&place, &task);
        let path = place.output.join("window-claims-v1.json");
        fs::write(&path, contents).unwrap();
        let mut client = crate::test_support::client(&place.root);
        client.config.output_dir = place.output.clone();
        crate::task::WindowUse::Input(Some(atlas_core::actions::Expect::new(921).unwrap()))
            .protect(&client)
            .await
            .unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"[]");
        let fake = Fake::at(&place.root);
        fake.windows.borrow_mut().push((812, 4821));
        let reply = place.apply(&fake, &own(&key)).await;
        assert_eq!(states(&reply), ["kept"]);
        assert!(fake.logged().is_empty());
    }
}

#[tokio::test]
async fn a_shared_window_already_closed_is_gone_without_pressing_anything() {
    let place = Place::new();
    let key = session("shared-closed");
    let task = default_task(&key);
    opened(&place, &task);
    activity(
        &place,
        Row {
            actor: Some("viewer".into()),
            operation: Some(Op::Input),
            ..Row::default()
        },
    );
    let fake = Fake::at(&place.root);
    let scope = own(&key);
    let before = preview(&fake, &place.output, &scope, &place.loaded(&scope))
        .await
        .unwrap();
    assert_eq!(before["steps"][0]["present"], false);
    let reply = place.apply(&fake, &scope).await;
    assert_eq!(states(&reply), ["done"]);
    assert_eq!(reply["steps"][0]["alreadyGone"], true);
    assert_eq!(window_state(&place, &task), State::Gone);
    assert!(!fake.logged().iter().any(|line| line.starts_with("close")));
}

#[tokio::test]
async fn a_browser_install_is_not_quit_from_under_another_tasks_window() {
    let key = session("browser-install");
    let owner = default_task(&key);
    let peer = Task::of(&key, Some("peer")).unwrap();
    let scope = Scope {
        task: Some(owner.key().clone()),
        ..own(&key)
    };
    let place = Place::new();
    opened(&place, &peer);
    let install = Token::new();
    place.claim(
        &owner,
        Owned::Install {
            id: install.clone(),
            app: "Probe".into(),
        },
    );
    let plan = plan_claimed(&place, &owner);
    let fake = Fake::at(&place.root);
    let executable = "/Users/helper/Applications/Probe.app/Contents/MacOS/Runner";
    let helper = "/Users/helper/Applications/Probe.app/Contents/Helpers/Child";
    let mut current = installed(&install, &[(812, executable), (813, helper)]);
    current["bundleId"] = json!("com.google.Chrome");
    fake.installed.borrow_mut().insert(install.clone(), current);
    fake.running(812, "Probe", executable);
    fake.windows.borrow_mut().push((812, 4821));
    let seen = preview(&fake, &place.output, &scope, &place.loaded(&scope))
        .await
        .unwrap();
    assert_eq!(kinds(&seen), ["quit", "undo-plan", "remove-install"]);
    assert_eq!(seen["steps"][0]["apps"], json!([]));
    assert_eq!(seen["steps"][0]["keep"], "browser-in-use");
    for step in [1, 2] {
        assert_eq!(seen["steps"][step]["keep"], "needs-step");
    }
    let first = place.apply(&fake, &scope).await;
    assert_eq!(states(&first), ["failed", "failed", "failed"]);
    assert_eq!(first["steps"][0]["reason"], "browser-in-use");
    assert_eq!(first["steps"][0]["retry"], true);
    for step in [1, 2] {
        assert_eq!(first["steps"][step]["reason"], "needs-step");
    }
    assert_eq!(fake.logged(), ["plan-states"]);
    assert_eq!(window_state(&place, &peer), State::Made);
    fake.apps.borrow_mut().clear();
    fake.windows.borrow_mut().clear();
    fake.installed
        .borrow_mut()
        .insert(install.clone(), installed(&install, &[]));
    let next = place.apply(&fake, &scope).await;
    assert_eq!(next["receipt"], first["receipt"]);
    assert_eq!(next["state"], "complete");
    assert_eq!(
        fake.logged(),
        [
            "plan-states".to_owned(),
            format!("undo {plan}"),
            format!("remove {install}")
        ]
    );
}

#[tokio::test]
async fn a_copied_browser_can_have_restored_windows_without_any_claim() {
    let key = session("restored");
    let scope = own(&key);
    let place = Place::new();
    let copy = place.copy(Some(&key));
    place.claim(&default_task(&key), Owned::Copy { id: copy.clone() });
    let fake = Fake::at(&place.root);
    let path = place.folder(&copy).join("App.app/Contents/MacOS/Runner");
    fake.running(512, "Google Chrome", &path.to_string_lossy());
    let first = place.apply(&fake, &scope).await;
    assert_eq!(first["steps"][0]["reason"], "browser-in-use");
    assert_eq!(first["steps"][1]["reason"], "needs-step");
    assert!(place.folder(&copy).exists());
    assert!(fake.logged().is_empty());
    fake.apps.borrow_mut().clear();
    let next = place.apply(&fake, &scope).await;
    assert_eq!(next["state"], "complete");
    assert!(!place.folder(&copy).exists());
}

#[tokio::test]
async fn an_interrupted_cleanup_checks_again_for_a_browser_after_the_quit_finished() {
    let key = session("browser-reopened");
    let task = default_task(&key);
    let scope = own(&key);
    let place = Place::new();
    let install = Token::new();
    place.claim(
        &task,
        Owned::Install {
            id: install.clone(),
            app: "Probe".into(),
        },
    );
    let plan = plan_claimed(&place, &task);
    let mut receipt = Receipt::new(key.clone(), None, Actor::Agent);
    plan::merge(&mut receipt.steps, &place.loaded(&scope).undoable());
    assert!(matches!(receipt.steps[0].step, Step::Quit { .. }));
    receipt.steps[0].set(StepState::Done, None);
    Receipts::at(&place.output).save(&mut receipt).unwrap();

    let fake = Fake::at(&place.root);
    // Only the helper's install inventory sees this process.
    let mut active = installed(
        &install,
        &[(
            813,
            "/Users/helper/Applications/Probe.app/Contents/Helpers/Runner",
        )],
    );
    active["bundleId"] = json!("com.google.Chrome");
    fake.installed.borrow_mut().insert(install.clone(), active);
    let seen = preview(&fake, &place.output, &scope, &place.loaded(&scope))
        .await
        .unwrap();
    assert_eq!(seen["steps"][0]["state"], "done");
    assert_eq!(seen["steps"][1]["keep"], "browser-in-use");
    assert_eq!(seen["steps"][2]["keep"], "needs-step");
    let blocked = place.apply(&fake, &scope).await;
    assert_eq!(states(&blocked), ["done", "failed", "failed"]);
    assert_eq!(blocked["steps"][1]["reason"], "browser-in-use");
    assert_eq!(blocked["steps"][2]["reason"], "needs-step");
    assert_eq!(fake.logged(), ["plan-states"]);
    fake.installed
        .borrow_mut()
        .insert(install.clone(), installed(&install, &[]));
    let next = place.apply(&fake, &scope).await;
    assert_eq!(next["receipt"], json!(receipt.id));
    assert_eq!(next["state"], "complete");
    assert_eq!(
        fake.logged(),
        [
            "plan-states".to_owned(),
            format!("undo {plan}"),
            format!("remove {install}")
        ]
    );
}

#[tokio::test]
async fn a_window_claim_protects_a_running_copy_even_if_its_browser_identity_is_now_missing() {
    let key = session("ambiguous-browser");
    let place = Place::new();
    let copy = place.copy(Some(&key));
    place.claim(&default_task(&key), Owned::Copy { id: copy.clone() });
    opened(&place, &default_task(&session("peer")));
    let fake = Fake::at(&place.root);
    let path = place.folder(&copy).join("App.app/Contents/MacOS/Runner");
    fake.running(812, "Runner", &path.to_string_lossy());
    let result = place.apply(&fake, &own(&key)).await;
    assert_eq!(result["steps"][0]["reason"], "browser-in-use");
    assert!(fake.logged().is_empty());
    assert!(place.folder(&copy).exists());
}

#[tokio::test]
async fn a_recycled_pid_does_not_protect_an_unrelated_app_but_a_new_browser_is_still_protected() {
    let key = session("browser-reuse");
    let place = Place::new();
    let scope = own(&key);
    let copy = place.copy(Some(&key));
    place.claim(&default_task(&key), Owned::Copy { id: copy.clone() });
    opened(&place, &default_task(&session("peer")));
    let fake = Fake::at(&place.root);
    let path = place
        .folder(&copy)
        .join("Google Chrome.app/Contents/MacOS/Runner");
    let mut steps = Vec::new();
    plan::merge(&mut steps, &place.loaded(&scope).undoable());
    let protection = crate::cleanup::windows::protected(&place.output, &scope, &steps)
        .await
        .unwrap();
    let browsers = |bundle: &str, start: Start| {
        let apps = AppList::decode(json!({
            "ok":true, "apps":[{"pid":812, "executable":path,
                "name":"Google Chrome", "bundleId":bundle}], "starts":{"812":start}
        }))
        .unwrap();
        targets(
            &fake,
            &key,
            &[Bundle::Copy(copy.clone())],
            &[],
            &apps,
            &protection,
        )
        .browser
    };
    assert!(browsers("dev.example.NonBrowser", START));
    assert!(browsers("dev.example.NonBrowser", [0, 0]));
    assert!(!browsers("dev.example.NonBrowser", [124, 100]));
    assert!(browsers("com.google.Chrome", [124, 100]));
}
