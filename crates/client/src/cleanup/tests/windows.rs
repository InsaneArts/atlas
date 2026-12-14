//! The windows a browser opened for a task's web pages: closed with the
//! quits, each by its close button, and kept pending whenever it did not
//! close for certain.
use super::*;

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
    place.claim(&task, window());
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
    place.claim(&task, window());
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
    place.claim(&task, window());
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
    place.claim(&task, window());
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
    place.claim(&task, window());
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
    place.claim(&task, window());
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
async fn a_window_is_not_closed_while_an_earlier_outcome_is_unknown() {
    let place = Place::new();
    let key = session("unknown");
    let task = default_task(&key);
    place.claim(&task, window());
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
    place.claim(&task, window());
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
    place.claim(&task, window());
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
/// windows off screen is `older`. Nothing but the window lists is asked.
async fn closing_live(older: bool, open: &[i64], start: Start, shown: &[i64]) -> Result<Closed> {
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
    helper
        .serve(
            live.close_window("Google Chrome", 812, START, 4821),
            |request| {
                assert_eq!(request["op"], "windows", "nothing is pressed");
                let numbers = if request["offScreen"] == true {
                    open
                } else {
                    shown
                };
                let windows: Vec<Value> = numbers.iter().map(|number| listed(*number)).collect();
                Some(json!({"ok": true, "starts": {"812": start}, "windows": windows}))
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
async fn a_window_is_never_settled_by_a_helper_that_cannot_list_windows_off_screen() {
    let error = closing_live(true, &[], START, &[]).await.unwrap_err();
    assert_eq!(error.code, Code::Daemon);
    assert!(!error.uncertain);
}
