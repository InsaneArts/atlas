use super::*;
use crate::agent::tests::refused;
use crate::handoff::{Copied, Copies};
use atlas_core::files::Token;
use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf, time::Duration};

#[test]
fn a_failed_launch_keeps_copied_paths_or_explicit_null_for_non_unicode_paths() {
    let finished = Finished::decode(&json!({"timedOut": true}), OUTPUT);
    for invalid in [None, Some("from"), Some("to")] {
        let mut copied = vec![Copied {
            from: PathBuf::from("/original/note.txt"),
            to: PathBuf::from("/copies/note.txt"),
            token: Token::new(),
        }];
        let expected = match invalid {
            None => json!([{"from": "/original/note.txt", "to": "/copies/note.txt"}]),
            Some(field) => {
                let path = PathBuf::from(OsString::from_vec(b"/note-\xff.txt".to_vec()));
                if field == "from" {
                    copied[0].from = path;
                } else {
                    copied[0].to = path;
                }
                Value::Null
            }
        };
        let postcheck = with_copies(Error::new(Code::Input, "Install changed"), &copied);
        assert_eq!(postcheck.details["copied"], expected);
        assert!(postcheck.details.get("opened").is_none());
        let error = not_opened(&finished, &copied);
        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({"ok": false, "code": "wait-failed", "uncertain": false,
                "error": "macOS did not finish opening that in time; it may still be launching: \
                              run atlas wait --app NAME, or look with atlas apps",
                "timedOut": true, "opened": false, "copied": expected})
        );
    }
    assert!(
        serde_json::to_value(not_opened(&finished, &[]))
            .unwrap()
            .get("copied")
            .is_none()
    );
}

#[test]
fn an_app_open_in_another_account_says_so_and_not_that_it_may_be_missing() {
    let said = "_LSOpenURLsWithCompletionHandler() failed for the application \
                /Applications/Tailscale.app with error -10829.\n";
    let finished = Finished::decode(&crate::test_support::exited(1, said), OUTPUT);
    assert_eq!(
        serde_json::to_value(not_opened(&finished, &[])).unwrap(),
        json!({"ok": false, "code": "spawn-failed", "uncertain": false,
            "error": "That app runs in one account at a time, and it is already open in another \
                      account on this Mac.",
            "next": atlas_core::error::advice::OPEN_IN_ANOTHER_ACCOUNT, "opened": false})
    );

    let missing = "Unable to find application named 'with error -10829.'";
    let finished = Finished::decode(&crate::test_support::exited(1, missing), OUTPUT);
    let error = serde_json::to_value(not_opened(&finished, &[])).unwrap();
    assert_eq!(
        error["error"], missing,
        "a name is never taken for the error"
    );
    assert!(error.get("next").is_none());
}

/// Web pages for a Chromium browser, running or not, open in a window of
/// their own, so they never land as a tab in another agent's window or in
/// one the browser restores; anything else opens as it always did.
#[tokio::test]
async fn web_pages_for_a_chromium_browser_open_in_a_window_of_their_own() {
    use crate::test_support::{Helper, completed};
    use atlas_core::test_support::UID;

    let chrome = json!([{"pid": 7, "name": "Google Chrome", "bundleId": "com.google.Chrome"}]);
    let safari = json!([{"pid": 8, "name": "Safari", "bundleId": "com.apple.Safari"}]);
    let url = "https://example.com/".to_owned();
    let own_window = |app: &str| {
        json!([
            "/usr/bin/open",
            "-n",
            "-a",
            app,
            "--args",
            "--new-window",
            url
        ])
    };
    let cases = [
        (
            "Google Chrome",
            chrome.clone(),
            vec![url.clone()],
            own_window("Google Chrome"),
        ),
        (
            "Google Chrome",
            json!([]),
            vec![url.clone()],
            own_window("Google Chrome"),
        ),
        (
            "Google Chrome",
            chrome,
            vec!["notes.txt".to_owned()],
            json!(["/usr/bin/open", "-a", "Google Chrome", "--", "notes.txt"]),
        ),
        (
            "Safari",
            safari,
            vec![url.clone()],
            json!(["/usr/bin/open", "-a", "Safari", "--", url]),
        ),
        (
            "Safari",
            json!([]),
            vec![url.clone()],
            json!(["/usr/bin/open", "-a", "Safari", "--", url]),
        ),
    ];
    for (app, apps, targets, expected) in cases {
        let directory = tempfile::tempdir().unwrap();
        let (client, helper) = Helper::client(directory.path(), UID);
        let copies = directory.path().join("copies");
        std::fs::create_dir(&copies).unwrap();
        let mut launched: Vec<Value> = Vec::new();

        helper
            .serve(
                open_in(
                    &client,
                    Some(app),
                    &targets,
                    &[],
                    &Copies::in_folder(&copies),
                ),
                |request| {
                    if request["op"] == "apps" {
                        return Some(json!({"ok": true, "apps": apps}));
                    }
                    if request["argv"][0] == "/usr/bin/open" {
                        assert!(request["session"].is_object());
                        launched.push(request["argv"].clone());
                    }
                    Some(completed(""))
                },
            )
            .await
            .unwrap();

        assert_eq!(launched, [expected], "{app} {apps} {targets:?}");
    }
}

#[test]
fn a_running_app_is_found_by_its_name_or_by_its_bundles_path() {
    let listed = AppList::decode(json!({"ok": true, "apps": [
        {"pid": 7, "name": "Google Chrome", "bundleId": "com.google.Chrome",
         "executable": "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"},
        {"pid": 8, "name": "Google Chrome Helper", "bundleId": "com.google.Chrome.helper",
         "executable": "/Applications/Google Chrome.app/Contents/Frameworks/Helper.app/Contents/MacOS/Helper"},
    ]}))
    .unwrap();
    let bundle = |app: &str| running_app(&listed, app).and_then(AppRow::bundle_id);

    assert_eq!(browser_id("Google Chrome.APP"), Some("com.google.Chrome"));
    assert_eq!(bundle("google chrome"), Some("com.google.Chrome"));
    assert_eq!(
        bundle("/Applications/Google Chrome.app"),
        Some("com.google.Chrome")
    );
    assert_eq!(bundle("/Applications/Google Chrome Canary.app"), None);
    assert_eq!(
        bundle("/Applications/Google"),
        None,
        "a path it only begins with"
    );
}

#[test]
fn a_launch_refused_for_a_finished_job_names_its_app() {
    let said = "The application /System/Applications/Calculator.app cannot be opened for an \
                unexpected reason, error=Error Domain=RBSRequestErrorDomain Code=5 \"Launch \
                failed.\" UserInfo={NSUnderlyingError=0x7482c10990 {Error \
                Domain=OSLaunchdErrorDomain Code=37 \"Operation already in progress\"}}";
    assert_eq!(
        stale_launch(said),
        Some("/System/Applications/Calculator.app")
    );

    let other = said.replace("Code=37", "Code=3");
    assert_eq!(stale_launch(&other), None, "only error 37");
    assert_eq!(
        stale_launch("Unable to find application named 'Nope'"),
        None
    );
}

#[tokio::test]
async fn an_app_opened_by_name_is_listed_for_the_task_and_nothing_else_is() {
    use crate::{
        host_session::{Host, Key},
        task::{Owned, State, Task, store::Store},
        test_support::{Helper, completed},
    };
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (mut client, helper) = Helper::client(directory.path(), UID);
    let task = Task::of(&Key::of(Host::Codex, "opening"), Some("probe")).unwrap();
    client.task = Some(task.clone());
    let copies = directory.path().join("copies");
    std::fs::create_dir(&copies).unwrap();
    let answer = |request: &Value| {
        Some(if request["op"] == "apps" {
            json!({"ok": true, "apps": []})
        } else {
            completed("")
        })
    };

    let output = client.output_dir().unwrap().to_owned();
    let other = Task::of(task.session(), Some("another")).unwrap();
    let prior = task::Claims::in_store(Store::at(&output), other);
    for (app, targets) in [
        (None, vec!["https://example.com".to_owned()]),
        (Some("TextEdit"), Vec::new()),
    ] {
        if app.is_some() {
            prior.claim(&chrome_window(4821), State::Made).unwrap();
        }
        let opened = helper
            .serve(
                open_in(&client, app, &targets, &[], &Copies::in_folder(&copies)),
                answer,
            )
            .await
            .unwrap();
        assert_eq!(opened["opened"], true);
    }

    assert!(!Store::at(&output).window_claims().unwrap()[0].shared);
    let claims: Vec<_> = Store::at(&output)
        .load(task.key())
        .unwrap()
        .claims()
        .collect();
    assert_eq!(
        claims,
        [(
            Owned::Launch {
                app: "TextEdit".to_owned()
            },
            State::Made
        )]
    );
}

#[tokio::test]
async fn a_plain_url_launch_with_a_conflicting_browser_bundle_protects_the_existing_window() {
    use crate::{
        host_session::{Host, Key},
        task::{State, Task, store::Store},
        test_support::{Helper, completed},
    };
    use atlas_core::test_support::UID;
    for bundle in [
        "com.google.Chrome.framework.AlertNotificationService",
        "com.google.chrome",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (mut client, helper) = Helper::client(dir.path(), UID);
        let session = Key::of(Host::Codex, "opening");
        client.task = Some(Task::of(&session, Some("second")).unwrap());
        let store = Store::at(client.output_dir().unwrap());
        task::Claims::in_store(store, Task::of(&session, Some("first")).unwrap())
            .claim(&chrome_window(4821), State::Made)
            .unwrap();
        let copies = dir.path().join("copies");
        std::fs::create_dir(&copies).unwrap();
        let mut launched = false;
        let result=helper.serve(open_in(&client,Some("Google Chrome"),&["https://example.com".to_owned()],&[],&Copies::in_folder(&copies)),|request| {
            if request["op"]=="apps" {return Some(json!({"ok":true,"apps":[{"pid":812,"name":"Google Chrome","bundleId":bundle}]}));}
            if request["argv"][0]=="/usr/bin/open" {
                assert_eq!(request["argv"],json!(["/usr/bin/open","-a","Google Chrome","--","https://example.com"]));
                launched=true;
            }
            Some(completed(""))
        }).await.unwrap();
        assert!(launched && result["opened"] == true);
        assert!(
            Store::at(client.output_dir().unwrap())
                .window_claims()
                .unwrap()[0]
                .shared
        );
    }
}

/// A window of `pid` numbered `number` at `layer`, owned by `owner`.
fn shown_window(owner: &str, pid: i64, number: i64, layer: i64) -> Value {
    json!({"number": number, "pid": pid, "owner": owner, "title": null, "layer": layer,
        "alpha": 1.0, "bounds": {"x": 0, "y": 0, "width": 800, "height": 600}})
}

/// A web page opened in an app by name, and the helper it is opened in.
#[derive(Clone)]
struct Page {
    app: &'static str,
    bundle: &'static str,
    /// Whether the app runs before the open.
    running: bool,
    /// The windows open before the launch, on screen or not; none when
    /// their list is refused.
    open: Option<Vec<Value>>,
    /// The windows on screen once the app launched.
    shown: Vec<Value>,
    hidden: Vec<Value>,
    settled_hidden: Vec<Value>,
    first_ordinary: Option<Vec<Value>>,
    forwarders: Vec<(Value, Option<Start>)>,
    peer_delay: usize,
    before_start: Option<Start>,
    /// A change between first sight and settling.
    settled: Option<Vec<Value>>,
    /// The process start reported by the application list.
    start: Start,
    /// How many reads after launch precede the app appearing.
    lag: usize,
    /// Whether the helper lists windows off screen too.
    off_screen: bool,
    supervised_jobs: bool,
    stop_on_confirmation: bool,
    /// Whether the open is a task's, whose claims are written.
    task: bool,
    /// What the task claimed before the open.
    claimed: Vec<task::Owned>,
    jobs: Value,
}

impl Page {
    /// A page for `app`, running as `bundle`, that had the windows `open`
    /// open and shows `shown` once launched, for a task.
    fn new(app: &'static str, bundle: &'static str, open: Vec<Value>, shown: Vec<Value>) -> Self {
        Self {
            app,
            bundle,
            running: true,
            open: Some(open),
            shown,
            hidden: Vec::new(),
            settled_hidden: Vec::new(),
            first_ordinary: None,
            forwarders: Vec::new(),
            peer_delay: 0,
            before_start: None,
            settled: None,
            start: [123, 456],
            lag: 0,
            off_screen: true,
            supervised_jobs: true,
            stop_on_confirmation: false,
            task: true,
            claimed: Vec::new(),
            jobs: json!([]),
        }
    }
}

/// What opening a [`Page`] came to.
struct Opened {
    reply: Value,
    /// The task's claims afterwards.
    claims: Vec<(task::Owned, task::State)>,
    /// How many window lists were read.
    reads: usize,
    /// What `open` was given.
    argv: Vec<String>,
}

/// Open `page`.
async fn open_page(page: Page) -> Opened {
    use crate::{
        host_session::{Host, Key},
        task::{Task, store::Store},
        test_support::{Helper, completed},
    };
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (mut client, helper) = Helper::client(directory.path(), UID);
    let helper = if page.off_screen {
        helper
    } else {
        helper.without_off_screen()
    };
    let task = Task::of(&Key::of(Host::Codex, "browsing"), Some("probe")).unwrap();
    client.task = page.task.then(|| task.clone());
    task::Claims::of(&client)
        .claim_all(&page.claimed, task::State::Made)
        .unwrap();
    let copies = directory.path().join("copies");
    std::fs::create_dir(&copies).unwrap();
    let (mut argv, mut reads, mut lag) = (Vec::new(), 0_usize, page.lag);

    let reply = helper
        .serve(
            open_in(
                &client,
                Some(page.app),
                &["https://example.com/".to_owned()],
                &[],
                &Copies::in_folder(&copies),
            ),
            |request| {
                if request["op"] == "job" {
                    assert_eq!(request["action"], "show");
                    return Some(json!({"ok":true, "op":"job", "action":"show", "checkedSupervision":page.supervised_jobs, "jobs":page.jobs}));
                }
                if request["op"] == "apps" {
                    let mut apps = if !argv.is_empty() && lag > 0 {
                        lag -= 1;
                        json!([])
                    } else if page.running || !argv.is_empty() {
                        json!([{"pid": 812, "name": page.app, "bundleId": page.bundle}])
                    } else {
                        json!([])
                    };
                    let mut starts = json!({});
                    if !argv.is_empty()
                        && let Some(i) = (reads / 2).checked_sub(page.peer_delay)
                        && let Some((peer, peer_start)) = page.forwarders.get(i)
                    {
                        apps[0]["executable"] =
                            json!("/Applications/Chrome.app/Contents/MacOS/Chrome");
                        apps.as_array_mut().unwrap().push(peer.clone());
                        if let Some(value) = peer_start {
                            starts[peer["pid"].to_string()] = json!(value);
                        }
                    }
                    let start = if argv.is_empty() {
                        page.before_start.unwrap_or(page.start)
                    } else {
                        page.start
                    };
                    starts["812"] = json!(start);
                    return Some(json!({"ok": true, "apps": apps, "starts": starts}));
                }
                if request["op"] == "windows" {
                    reads += 1;
                    if page.stop_on_confirmation && reads == 5 {
                        assert_ne!(request["offScreen"], true);
                        client.controller.note_stop(true).unwrap();
                    }
                    let mut windows = if argv.is_empty() {
                        assert_eq!(request["offScreen"], true);
                        let Some(open) = &page.open else {
                            return Some(json!({"ok":false, "error":"no"}));
                        };
                        open.clone()
                    } else if reads > 3 {
                        page.settled.as_ref().unwrap_or(&page.shown).clone()
                    } else {
                        page.shown.clone()
                    };
                    if request["offScreen"] == true {
                        // The off-screen operation lists only ordinary windows.
                        windows.retain(|window| window["layer"] == 0);
                        if !argv.is_empty() {
                            if reads == 2
                                && let Some(first) = &page.first_ordinary
                            {
                                windows.clone_from(first);
                            }
                            windows.extend(page.hidden.clone());
                            if reads > 3 {
                                windows.extend(page.settled_hidden.clone());
                            }
                        }
                    }
                    return Some(
                        json!({"ok": true, "starts": {"812": [123, 456], "999": [12, 3]},
                        "windows": windows}),
                    );
                }
                if request["argv"][0] == "/usr/bin/open" {
                    argv = serde_json::from_value(request["argv"].clone()).unwrap();
                }
                Some(completed(""))
            },
        )
        .await
        .unwrap();

    let output = client.output_dir().unwrap().to_owned();
    let claims = Store::at(&output)
        .load(task.key())
        .map(|record| record.claims().collect())
        .unwrap_or_default();
    Opened {
        reply,
        claims,
        reads,
        argv,
    }
}

/// The window claim of Google Chrome's process 812 for window `number`.
fn chrome_window(number: i64) -> task::Owned {
    task::Owned::Window {
        app: "google chrome".to_owned(),
        pid: 812,
        start: [123, 456],
        number,
    }
}

/// Whether `claims` hold no window.
fn no_window(claims: &[(task::Owned, task::State)]) -> bool {
    claims
        .iter()
        .all(|(owned, _)| !matches!(owned, task::Owned::Window { .. }))
}

#[tokio::test]
async fn stopping_during_the_last_window_read_preserves_the_launch_without_a_window_claim() {
    let mut page = Page::new(
        "google chrome",
        "com.google.Chrome",
        vec![],
        vec![shown_window("Google Chrome", 812, 4821, 0)],
    );
    page.stop_on_confirmation = true;
    let opened = open_page(page).await;
    assert_eq!(opened.reads, 5);
    assert_eq!(opened.reply["opened"], true);
    assert!(opened.reply.get("window").is_none());
    assert!(matches!(
        &opened.claims[..],
        [(task::Owned::Launch { .. }, task::State::Made)]
    ));
}

/// The one new window a Chromium browser opened for a task's page is said
/// and claimed for it, with its process's start, beside the browser it
/// opened by name. Running or not, the browser is given the page after
/// `--new-window`, so a window it restores as it starts never takes it.
#[tokio::test]
async fn a_chromium_browsers_one_new_window_is_claimed_for_the_task_and_said() {
    let chrome = |number| shown_window("Google Chrome", 812, number, 0);
    let opened = open_page(Page::new(
        "google chrome",
        "com.google.Chrome",
        vec![chrome(4819), chrome(4820)],
        vec![
            chrome(4820),
            shown_window("Google Chrome", 812, 4822, 3),
            chrome(4821),
        ],
    ))
    .await;

    assert_eq!(opened.reply["opened"], true);
    assert_eq!(opened.reply["window"], 4821);
    assert_eq!(
        opened.claims,
        [
            (
                task::Owned::Launch {
                    app: "google chrome".to_owned()
                },
                task::State::Made
            ),
            (chrome_window(4821), task::State::Made),
        ]
    );
    let own_window = [
        "/usr/bin/open",
        "-n",
        "-a",
        "google chrome",
        "--args",
        "--new-window",
        "https://example.com/",
    ];
    assert_eq!(opened.argv, own_window);

    let opened = open_page(Page {
        running: false,
        lag: 1,
        ..Page::new(
            "google chrome",
            "com.google.Chrome",
            vec![shown_window("Finder", 9, 30, 0)],
            vec![chrome(31)],
        )
    })
    .await;
    assert_eq!(opened.reply["window"], 31);
    assert!(
        opened
            .claims
            .contains(&(chrome_window(31), task::State::Made))
    );
    assert_eq!(opened.argv, own_window, "a browser not yet running");
}

/// Several new windows, as a starting browser restores beside the page's,
/// a window the browser had hidden and shows again, or windows that can't
/// be read claim no window, and the open still succeeds.
#[tokio::test]
async fn an_open_claims_no_window_unless_exactly_one_new_one_shows() {
    let chrome = |number| shown_window("Google Chrome", 812, number, 0);
    let cases = [
        Page::new(
            "Google Chrome",
            "com.google.Chrome",
            vec![chrome(1)],
            vec![chrome(1), chrome(2), chrome(3)],
        ),
        Page {
            running: false,
            ..Page::new(
                "Google Chrome",
                "com.google.Chrome",
                vec![shown_window("Finder", 9, 1, 0)],
                vec![chrome(2), chrome(3)],
            )
        },
        Page::new(
            "Google Chrome",
            "com.google.Chrome",
            vec![chrome(1), chrome(4)],
            vec![chrome(1), chrome(4)],
        ),
        Page {
            open: None,
            ..Page::new(
                "Google Chrome",
                "com.google.Chrome",
                vec![],
                vec![chrome(2)],
            )
        },
    ];
    for page in cases {
        let opened = open_page(page.clone()).await;

        let case = format!("running {} {:?}", page.running, page.open);
        assert_eq!(opened.reply["opened"], true, "{case}");
        assert!(opened.reply.get("window").is_none(), "{case}");
        assert!(no_window(&opened.claims), "{case}");
    }
}

#[tokio::test]
async fn only_hidden_untitled_backing_surfaces_can_accompany_a_new_browser_window() {
    let chrome = |number| shown_window("Google Chrome", 812, number, 0);
    let mut bar = shown_window("Window Server", 999, 40, 24);
    bar["bounds"] = json!({"x":0,"y":0,"width":1512,"height":30});
    let mut strip = chrome(45);
    strip["bounds"] = bar["bounds"].clone();
    strip["title"] = json!("");
    let mut point = chrome(46);
    point["bounds"] = json!({"x":0,"y":0,"width":1,"height":1});
    point["title"] = json!("");
    let mut page = Page::new(
        "Google Chrome",
        "com.google.Chrome",
        vec![],
        vec![bar, chrome(44)],
    );
    page.running = false;
    page.hidden = vec![strip, point];
    assert_eq!(open_page(page.clone()).await.reply["window"], 44);
    for surface in &page.hidden {
        let mut alone = page.clone();
        alone.shown[1] = surface.clone();
        alone.hidden.clear();
        assert!(no_window(&open_page(alone).await.claims));
    }
    for case in [
        "no bar",
        "visible",
        "titled",
        "unknown",
        "other size",
        "offset",
    ] {
        let mut changed = page.clone();
        match case {
            "no bar" => {
                changed.shown.remove(0);
            }
            "visible" => changed.shown.push(changed.hidden.remove(1)),
            "titled" => changed.hidden[0]["title"] = json!("Browser"),
            "unknown" => changed.hidden[1]["title"] = Value::Null,
            "other size" => changed.hidden[0]["bounds"]["height"] = json!(31),
            _ => changed.hidden[1]["bounds"]["x"] = json!(2),
        }
        assert!(no_window(&open_page(changed).await.claims), "{case}");
    }
}

#[tokio::test]
async fn a_cold_page_waits_for_its_unidentified_surface_to_prove_it_is_backing() {
    let chrome = |number| shown_window("Google Chrome", 812, number, 0);
    let mut bar = shown_window("Window Server", 999, 1, 24);
    bar["bounds"] = json!({"x":0,"y":0,"width":1512,"height":30});
    let mut strip = chrome(3);
    strip["bounds"] = bar["bounds"].clone();
    strip["title"] = json!("");
    let mut pending = chrome(3);
    pending["bounds"] = json!({"x":0,"y":0,"width":0,"height":0});
    let mut tab = chrome(2);
    tab["bounds"] = pending["bounds"].clone();
    tab["title"] = json!("New Tab");
    let mut page = Page::new(
        "Google Chrome",
        "com.google.Chrome",
        vec![],
        vec![bar.clone()],
    );
    page.running = false;
    page.first_ordinary = Some(vec![pending.clone(), tab.clone()]);
    page.settled = Some(vec![bar, chrome(2)]);
    page.settled_hidden.push(strip.clone());
    assert_eq!(open_page(page.clone()).await.reply["window"], 2);
    page.first_ordinary = Some(vec![tab, pending]);
    assert_eq!(open_page(page.clone()).await.reply["window"], 2);

    for case in [
        "gone",
        "different id",
        "unknown",
        "unsized",
        "visible",
        "real window",
        "same id twice",
        "wrong owner",
        "wrong process",
        "new page",
        "warm",
        "two unknown",
        "two titled",
        "old id",
        "already visible",
        "third window",
    ] {
        let mut changed = page.clone();
        let first = changed.first_ordinary.as_mut().unwrap();
        let later = changed.settled_hidden.first_mut().unwrap();
        match case {
            "gone" => changed.settled_hidden.clear(),
            "different id" => later["number"] = json!(4),
            "unknown" => later["title"] = Value::Null,
            "unsized" => later["bounds"] = first[1]["bounds"].clone(),
            "visible" => changed.settled.as_mut().unwrap().push(strip.clone()),
            "real window" => later["bounds"] = chrome(3)["bounds"].clone(),
            "same id twice" => changed.settled_hidden.push(strip.clone()),
            "wrong owner" => later["owner"] = json!("Safari"),
            "wrong process" => later["pid"] = json!(999),
            "new page" => changed.settled.as_mut().unwrap()[1] = chrome(4),
            "warm" => changed.running = true,
            "two unknown" => first[0]["title"] = Value::Null,
            "two titled" => first[1]["title"] = json!("Second"),
            "old id" => changed.open = Some(vec![shown_window("Editor", 999, 3, 0)]),
            "already visible" => changed.shown.push(first[1].clone()),
            _ => first.push(chrome(4)),
        }
        assert!(no_window(&open_page(changed).await.claims), "{case}");
    }
}

#[tokio::test]
async fn startup_waits_for_nonzero_frames_and_the_argument_forwarder_to_leave() {
    let chrome = |number| shown_window("Google Chrome", 812, number, 0);
    let mut page = Page::new("Google Chrome", "com.google.Chrome", vec![], vec![]);
    page.running = false;
    let mut backing = chrome(3);
    backing["title"] = json!("");
    backing["bounds"] = json!({"x":0,"y":0,"width":0,"height":0});
    let mut browser = chrome(2);
    browser["bounds"] = backing["bounds"].clone();
    browser["title"] = json!("New Tab");
    page.first_ordinary = Some(vec![backing, browser]);
    page.settled = Some(vec![chrome(2)]);
    assert_eq!(open_page(page).await.reply["window"], 2);

    let mut page = Page::new(
        "Google Chrome",
        "com.google.Chrome",
        vec![],
        vec![chrome(2)],
    );
    page.forwarders.push((
        json!({"name":"Google Chrome","bundleId":"com.google.Chrome","pid":999,"executable":"/Applications/Chrome.app/Contents/MacOS/Chrome"}),None
    ));
    assert_eq!(open_page(page.clone()).await.reply["window"], 2);
    let mut rival = page.clone();
    rival.forwarders[0].0["executable"] = json!("/Other/Chrome");
    assert!(no_window(&open_page(rival).await.claims));
    let mut second = page.clone();
    second.forwarders.push(second.forwarders[0].clone());
    second.forwarders[1].0["pid"] = json!(998);
    assert!(no_window(&open_page(second).await.claims));
    let mut reused = page.clone();
    reused.forwarders.push(reused.forwarders[0].clone());
    reused.forwarders[0].1 = Some([321, 11]);
    reused.forwarders[1].1 = Some([321, 12]);
    assert!(no_window(&open_page(reused).await.claims));
    let mut late = page.clone();
    late.settled = Some(vec![chrome(2), shown_window("", 999, 3, 0)]);
    assert!(no_window(&open_page(late).await.claims));
    let mut unknown = page.clone();
    unknown.forwarders.clear();
    unknown
        .hidden
        .push(shown_window("Google Chrome", 999, 3, 0));
    assert!(no_window(&open_page(unknown).await.claims));
    page.hidden.push(shown_window("Google Chrome", 999, 3, 0));
    assert!(no_window(&open_page(page).await.claims));
}

#[tokio::test]
async fn a_cold_browser_can_finish_starting_its_embedded_notification_service() {
    let mut page = Page::new(
        "Google Chrome",
        "com.google.Chrome",
        vec![],
        vec![shown_window("Google Chrome", 812, 2, 0)],
    );
    page.running = false;
    page.forwarders.push((json!({"pid":999,"name":"Google Chrome","bundleId":"com.google.Chrome.framework.AlertNotificationService","executable":"/Applications/Chrome.app/Contents/Frameworks/Chrome/Helpers/Alerts.app/Contents/MacOS/Alerts"}),Some([123,999])));
    assert_eq!(open_page(page.clone()).await.reply["window"], 2);
    let mut delayed = page.clone();
    delayed.peer_delay = 1;
    let opened = open_page(delayed).await;
    assert_eq!(opened.reply["window"], 2);
    assert!(
        opened.reads >= 9,
        "two clean inventory pairs must follow the peer"
    );
    for (key, value) in [
        ("bundleId", "other.framework.AlertNotificationService"),
        (
            "executable",
            "/Applications/Other.app/Contents/Frameworks/Alerts",
        ),
        (
            "executable",
            "/Applications/Chrome.app/Contents/Frameworks/../../../Alerts",
        ),
    ] {
        let mut other = page.clone();
        other.forwarders[0].0[key] = json!(value);
        assert!(no_window(&open_page(other).await.claims));
    }
    page.hidden.push(shown_window("Google Chrome", 999, 3, 0));
    assert!(no_window(&open_page(page).await.claims));
}

#[tokio::test]
async fn both_window_lists_must_settle_on_the_first_candidate_seen_in_either() {
    let chrome = |number| shown_window("Google Chrome", 812, number, 0);
    for (full, visible, accepted) in [
        (vec![chrome(2)], vec![], true),
        (vec![], vec![chrome(2)], true),
        (vec![chrome(3)], vec![], false),
        (vec![], vec![chrome(3)], false),
        (vec![], vec![chrome(2), chrome(3)], false),
        (vec![chrome(2)], vec![chrome(3)], false),
    ] {
        let mut page = Page::new("Google Chrome", "com.google.Chrome", vec![], visible);
        page.first_ordinary = Some(full);
        page.settled = Some(vec![chrome(2)]);
        let opened = open_page(page).await;
        assert_eq!(opened.reply["window"] == 2, accepted);
        assert_eq!(no_window(&opened.claims), !accepted);
    }
}

#[tokio::test]
async fn a_browser_opens_but_is_only_claimed_after_the_verified_helpers_jobs_are_accounted_for() {
    let mut ended = json!({
        "id": "7c2e91a04b3f", "name": "web", "uid": atlas_core::test_support::UID,
        "boot":"6A1E0000-0000-0000-0000-000000000000", "pid":4312, "start":[1761650000,123456], "pgid":4312,
        "state":"ended", "startedAt":10, "endsAt":20, "endedAt":15,
        "how":"exited", "logResets":0, "left":[]
    });
    let page = Page::new(
        "Google Chrome",
        "com.google.Chrome",
        vec![],
        vec![shown_window("Google Chrome", 812, 2, 0)],
    );
    let launch = async |row: Value| {
        let opened = open_page(Page {
            jobs: json!([row]),
            ..page.clone()
        })
        .await;
        assert_eq!(opened.reply["opened"], true);
        assert_eq!(
            opened.reply.get("window").is_none(),
            no_window(&opened.claims)
        );
        opened.reply["window"].as_i64()
    };
    assert_eq!(launch(ended.clone()).await, Some(2));
    let mut truncated = ended.clone();
    truncated["boot"] = json!("B");
    assert_eq!(launch(truncated).await, None);
    ended.as_object_mut().unwrap().remove("left");
    assert_eq!(launch(ended.clone()).await, None);
    ended["how"] = json!("leader-gone");
    ended["left"] = json!([{"pid":4313,"name":"worker"}]);
    assert_eq!(launch(ended).await, None);
}

#[tokio::test]
async fn a_changed_or_unverified_browser_window_is_never_claimed() {
    let chrome = |pid, number| shown_window("Google Chrome", pid, number, 0);
    let page = Page::new(
        "Google Chrome",
        "com.google.Chrome",
        vec![],
        vec![chrome(812, 2)],
    );
    for case in [
        Page {
            jobs: json!([{"id":"7c2e91a04b3f", "name":"web", "task":null, "session":null, "uid":60001, "boot":"B", "pid":4312, "start":[1761650000, 123456], "pgid":4312,"state":"running","startedAt":10, "endsAt":20, "logResets":0}]),
            ..page.clone()
        },
        Page {
            supervised_jobs: false,
            ..page.clone()
        },
        Page {
            jobs: Value::Null,
            ..page.clone()
        },
        Page {
            open: Some(vec![shown_window("Finder", 9, 50, 0), chrome(812, 10)]),
            shown: vec![chrome(812, 10), chrome(812, 51)],
            hidden: vec![chrome(812, 20)],
            ..page.clone()
        },
        Page {
            before_start: Some([110, 100]),
            ..page.clone()
        },
        Page {
            hidden: vec![chrome(812, 9)],
            ..page.clone()
        },
        Page {
            bundle: "com.brave.Browser",
            ..page.clone()
        },
        Page {
            settled: Some(vec![chrome(812, 3)]),
            ..page.clone()
        },
        Page {
            settled: Some(vec![]),
            ..page.clone()
        },
        Page {
            shown: vec![chrome(812, 2), chrome(812, 3)],
            settled: Some(vec![chrome(812, 2)]),
            ..page.clone()
        },
        Page {
            start: [321, 654],
            ..page.clone()
        },
        Page {
            shown: vec![chrome(999, 2)],
            ..page
        },
    ] {
        let opened = open_page(case).await;
        assert_eq!(opened.reply["opened"], true);
        assert!(opened.reply.get("window").is_none());
        assert!(no_window(&opened.claims));
    }
}

#[tokio::test]
async fn a_page_from_the_tasks_own_running_server_is_claimed_but_not_beside_another_tasks_job() {
    use crate::{
        host_session::{Host, Key},
        task::Task,
    };
    let session = Key::of(Host::Codex, "browsing");
    let own = Task::of(&session, Some("probe")).unwrap();
    let other = Task::of(&session, Some("other")).unwrap();
    for (task, claimed) in [(own, true), (other, false)] {
        let opened = open_page(Page {
            jobs: json!([{"id":"7c2e91a04b3f", "name":"web", "task":task.key(), "session":session, "uid":60001, "boot":"B", "pid":4312, "start":[1761650000, 123456], "pgid":4312,"state":"running","startedAt":10, "endsAt":20, "logResets":0}]),
            ..Page::new(
                "Google Chrome",
                "com.google.Chrome",
                vec![],
                vec![shown_window("Google Chrome", 812, 2, 0)],
            )
        })
        .await;
        assert_eq!(opened.reply["opened"], true);
        assert_eq!(opened.reply["window"] == 2, claimed);
        assert_eq!(no_window(&opened.claims), !claimed);
    }
}

/// Safari and Firefox put later pages into a window already open, as tabs,
/// so their windows are never claimed; nor are any for apps that are not
/// browsers, helpers that cannot list windows off screen, or opens with no
/// task. None of them waits for a window or reads one.
#[tokio::test]
async fn an_open_that_cannot_claim_a_window_waits_for_none() {
    let shown = |owner| vec![shown_window(owner, 812, 2, 0)];
    let cases = [
        Page::new("Safari", "com.apple.Safari", vec![], shown("Safari")),
        Page {
            running: false,
            ..Page::new("Firefox", "org.mozilla.firefox", vec![], shown("Firefox"))
        },
        Page::new("Preview", "com.apple.Preview", vec![], shown("Preview")),
        Page {
            running: false,
            ..Page::new("Preview", "com.apple.Preview", vec![], shown("Preview"))
        },
        Page {
            off_screen: false,
            ..Page::new(
                "Google Chrome",
                "com.google.Chrome",
                vec![],
                shown("Google Chrome"),
            )
        },
        Page {
            task: false,
            ..Page::new(
                "Google Chrome",
                "com.google.Chrome",
                vec![],
                shown("Google Chrome"),
            )
        },
    ];
    for page in cases {
        let started = Instant::now();
        let opened = open_page(page.clone()).await;

        let case = format!("{} running {} task {}", page.app, page.running, page.task);
        assert_eq!(opened.reply["opened"], true, "{case}");
        assert!(opened.reply.get("window").is_none(), "{case}");
        assert!(no_window(&opened.claims), "{case}");
        assert_eq!(opened.reads, 0, "{case}");
        assert!(started.elapsed() < NEW_WINDOW_SETTLE * 3, "{case}");
        let chromium = page.bundle == "com.google.Chrome";
        assert_eq!(opened.argv.contains(&"-n".to_owned()), chromium, "{case}");
    }
}

/// A window the task claimed that is no longer open, as one the agent
/// closed itself, is settled gone by the task's next page; one still open,
/// on screen or not, stays claimed.
#[tokio::test]
async fn an_open_settles_the_windows_its_task_claimed_that_are_closed() {
    let chrome = |number| shown_window("Google Chrome", 812, number, 0);
    let restarted = task::Owned::Window {
        app: "google chrome".to_owned(),
        pid: 812,
        start: [999, 0],
        number: 4819,
    };
    let opened = open_page(Page {
        claimed: vec![chrome_window(4818), chrome_window(4819), restarted.clone()],
        ..Page::new(
            "google chrome",
            "com.google.Chrome",
            vec![chrome(4819)],
            vec![chrome(4820)],
        )
    })
    .await;

    let state = |owned: &task::Owned| {
        opened
            .claims
            .iter()
            .find_map(|(claimed, state)| claimed.same(owned).then_some(*state))
    };
    assert_eq!(state(&chrome_window(4818)), Some(task::State::Gone));
    assert_eq!(state(&chrome_window(4819)), Some(task::State::Made));
    assert_eq!(state(&restarted), Some(task::State::Gone));
    assert_eq!(state(&chrome_window(4820)), Some(task::State::Made));
}

#[tokio::test]
async fn an_open_whose_list_is_refused_copies_prunes_and_launches_nothing() {
    use crate::test_support::Helper;
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let unreadable = directory.path().join("notes.rtf");
    std::fs::write(&unreadable, "hello").unwrap();
    let targets = [unreadable.to_string_lossy().into_owned()];
    let mut ran = Vec::new();

    let error = helper
        .serve(
            open_in(
                &client,
                Some("TextEdit"),
                &targets,
                &[],
                &Copies::in_folder(directory.path()),
            ),
            |request| {
                if request["op"] == "run" {
                    ran.push(request.clone());
                }
                Some(refused("busy"))
            },
        )
        .await
        .unwrap_err();

    assert_eq!((error.code, error.uncertain), (Code::Busy, false));
    assert!(
        ran.is_empty(),
        "nothing was checked, copied or launched: {ran:?}"
    );
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Probe {
    Normal,
    NoBundleId,
    Chromium,
    Browser(BrowserCase),
    Namesake,
    Changed,
    ConflictBefore,
    ConflictAfter,
    Forwarding,
    DifferentPid,
    Exited,
    SessionLost,
    Malformed,
    Retry,
    OtherJob,
    NoJob,
    LostReply,
    ReplacedBeforeRetry,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum BrowserCase {
    Cold,
    DelayedCold,
    DelayedWarm,
    MissingSelectionInventory,
    MissingDispatchInventory,
    MissingUnprovenInventory,
    MissingConfirmationInventory,
    ChangedNameBeforeDispatch,
    RunningAtSelection,
    RunningBeforeDispatch,
    AppearedBeforeDispatch,
    MissingBeforeDispatch,
    ChangedStartBeforeDispatch,
    Retried,
    Running,
    ForwarderFirst,
    ForwarderLast,
    ForwarderOnlyInWorker,
    ColdWithForwarder,
    Restored,
    Restarted,
    ChangedPath,
    ConflictingAlias,
    ConflictingProcess,
    NoStart,
}

/// The task's install, the open requests and activity observed around it.
async fn open_installed_probe(case: Probe) -> (Vec<Value>, Result<Value>, Vec<crate::task::Owned>) {
    use crate::{
        host_session::{Host, HostSession},
        task::{Claims, Owned, State, Task, store::Store},
        test_support::{Helper, completed},
    };
    use atlas_core::files::Token;

    let directory = tempfile::tempdir().unwrap();
    let nobody = nix::unistd::User::from_name("nobody").unwrap().unwrap();
    let (mut client, helper) = Helper::staging(directory.path(), nobody.uid.as_raw());
    let session = HostSession::new(Host::Codex, "installed").unwrap();
    let task = Task::of(session.key(), Some("probe")).unwrap();
    client.host_session = Some(session);
    client.task = Some(task.clone());
    let name = match case {
        Probe::Browser(BrowserCase::ConflictingAlias) => "Brave Browser",
        Probe::Browser(_) | Probe::Namesake => "Google Chrome",
        _ => "Probe",
    };
    let shown = if matches!(case, Probe::Browser(_)) {
        "Google Chrome"
    } else {
        "Shown"
    };
    let bundle = if matches!(case, Probe::Chromium | Probe::Browser(_)) {
        Some("com.google.Chrome")
    } else {
        (case != Probe::NoBundleId).then_some("dev.probe")
    };
    let targets = if matches!(case, Probe::Chromium | Probe::Browser(_) | Probe::Namesake) {
        vec!["https://example.org/".to_owned()]
    } else {
        Vec::new()
    };
    let client = client.doing(crate::doing::Doing::open(Some(name), &targets));
    let output = client.output_dir().unwrap().to_owned();
    let install = Token::new();
    Claims::in_store(Store::at(&output), task.clone())
        .claim(
            &Owned::Install {
                id: install.clone(),
                app: "Probe".into(),
            },
            State::Made,
        )
        .unwrap();
    let peer = Task::of(client.host_session.as_ref().unwrap().key(), Some("peer")).unwrap();
    Claims::in_store(Store::at(&output), peer)
        .claim(
            &Owned::Window {
                app: "Google Chrome".into(),
                pid: 771,
                start: [101, 32],
                number: 1,
            },
            State::Made,
        )
        .unwrap();
    let copies = directory.path().join("copies");
    std::fs::create_dir(&copies).unwrap();
    let mut launched: Vec<Value> = Vec::new();

    let mut repaired = false;
    let mut pin = Value::Null;
    let mut confirming = false;
    let mut confirmed_reads = 0;
    let retry = matches!(
        case,
        Probe::Retry
            | Probe::NoJob
            | Probe::OtherJob
            | Probe::ReplacedBeforeRetry
            | Probe::Browser(BrowserCase::Retried)
    );
    let forwarder = matches!(
        case,
        Probe::Browser(
            BrowserCase::ForwarderFirst
                | BrowserCase::ForwarderLast
                | BrowserCase::ForwarderOnlyInWorker
                | BrowserCase::ColdWithForwarder
        )
    );
    let mut worker_reads = 0;
    let mut first_window_poll = None;
    let warm = matches!(
        case,
        Probe::Browser(
            BrowserCase::Running
                | BrowserCase::DelayedWarm
                | BrowserCase::MissingBeforeDispatch
                | BrowserCase::ChangedNameBeforeDispatch
                | BrowserCase::ChangedStartBeforeDispatch
        )
    ) || (forwarder && case != Probe::Browser(BrowserCase::ColdWithForwarder));
    let opened = helper
        .serve(
            open_in(
                &client,
                Some(name),
                &targets,
                &[],
                &Copies::in_folder(&copies),
            ),
            |request| {
                let executable = format!("{PROBE_INSTALL}/Contents/MacOS/Runner");
                let opened = launched.len() > usize::from(retry);
                if request["op"] == "job" {
                    assert_eq!(request["action"], "show");
                    return Some(json!({"ok":true,"op":"job","action":"show","checkedSupervision":true,"jobs":[]}));
                }
                if request["op"] == "windows" {
                    let mut windows = Vec::new();
                    if warm || (opened && case == Probe::Browser(BrowserCase::Restored)) {
                        windows.push(shown_window("Google Chrome", 812, 4819, 0));
                    }
                    let delayed = matches!(case, Probe::Browser(BrowserCase::DelayedCold | BrowserCase::DelayedWarm));
                    if opened && (!delayed || first_window_poll.get_or_insert_with(tokio::time::Instant::now).elapsed() >= Duration::from_secs(7)) {
                        windows.push(shown_window("Google Chrome", 812, 4821, 0));
                    }
                    let start = if case == Probe::Browser(BrowserCase::Restarted) { [124, 20] } else { [123, 456] };
                    return Some(json!({"ok":true,"windows":windows,"starts":{"812":start}}));
                }
                if request["op"] == "apps" {
                    if confirming {
                        confirmed_reads += 1;
                    }
                    // The first app list after the worker recheck confirms
                    // the install. Later samples are for the window claim.
                    let observed = confirmed_reads > 1;
                    let process_name = if (!confirming && case == Probe::Browser(BrowserCase::ConflictingProcess))
                        || (worker_reads == 2 && !opened && case == Probe::Browser(BrowserCase::ChangedNameBeforeDispatch)) {
                        "Brave Browser"
                    } else {
                        shown
                    };
                    let start = match case {
                        Probe::Browser(BrowserCase::ChangedStartBeforeDispatch) if worker_reads == 2 && !opened => [121,11],
                        Probe::Browser(BrowserCase::Restarted) if observed => [124,20],
                        Probe::Browser(BrowserCase::NoStart) if !observed => [0,0],
                        _ => [123,456],
                    };
                    let path = if observed && case == Probe::Browser(BrowserCase::ChangedPath) {
                        "/Applications/Other.app/Contents/MacOS/Runner"
                    } else { &executable };
                    if pin.is_null() {
                        pin = request["session"].clone();
                        assert!(pin.is_object());
                    }
                    assert_eq!(request["session"], pin);
                    if confirming && case == Probe::SessionLost {
                        return Some(refused("apps"));
                    }
                    let mut apps = Vec::new();
                    if case == Probe::ConflictBefore || (case == Probe::ConflictAfter && opened) {
                        apps.push(json!({"pid": 900, "name":"Probe", "bundleId":bundle,
                            "executable":"/Users/helper/held/Probe.app/Contents/MacOS/Runner"}));
                    } else if (opened || warm || (worker_reads == 2 && case == Probe::Browser(BrowserCase::AppearedBeforeDispatch))) && !(case == Probe::Exited && confirming) {
                        apps.push(json!({"pid": 812, "name": process_name, "bundleId":bundle,
                            "executable": path}));
                        // The forwarder survives both install samples but
                        // exits before window attribution begins.
                        if (case == Probe::Forwarding && !confirming) || (forwarder && opened && !observed) {
                            apps.push(json!({"pid": 813, "name": shown, "bundleId":bundle,
                                "executable": executable}));
                            if case == Probe::Browser(BrowserCase::ForwarderFirst) {
                                apps.reverse();
                            }
                        }
                    }
                    return Some(json!({"ok": true, "apps": apps, "starts":{"812":start,"813":[124,12]}}));
                }
                if request["argv"][1] == "environment-worker" {
                    worker_reads += 1;
                    confirming = opened;
                    let pid = if case == Probe::DifferentPid { 900 } else { 812 };
                    let inode = if repaired && case == Probe::ReplacedBeforeRetry { 3 } else { 2 };
                    let mut rows = vec![json!({"installId": install,
                        "phase": "installed", "verified": case != Probe::Changed, "aliases": [name],
                        "processes": [{"pid":pid,"executable":executable}], "app": "Probe",
                        "unchanged": true, "executable": "Runner", "bundleId": bundle,
                        "present": true, "path": PROBE_INSTALL, "root": {"device": 1, "inode": inode}})];
                    if !opened && matches!(case, Probe::Browser(_)) {
                        let running = match case {
                            Probe::Browser(BrowserCase::RunningAtSelection) => worker_reads == 1,
                            Probe::Browser(BrowserCase::RunningBeforeDispatch) => worker_reads == 2,
                            Probe::Browser(BrowserCase::MissingBeforeDispatch) => worker_reads == 1,
                            Probe::Browser(BrowserCase::Retried) => worker_reads == 3,
                            _ => warm,
                        };
                        if !running {
                            rows[0]["processes"] = json!([]);
                        }
                    }
                    rows[0]["unproven"] = json!([]);
                    match (case,worker_reads) {
                        (Probe::Browser(BrowserCase::MissingSelectionInventory),1)
                        | (Probe::Browser(BrowserCase::MissingDispatchInventory),2) => {
                            rows[0].as_object_mut().unwrap().remove("processes");
                        }
                        (Probe::Browser(BrowserCase::MissingUnprovenInventory),2)
                        | (Probe::Browser(BrowserCase::MissingConfirmationInventory),3) => {
                            rows[0].as_object_mut().unwrap().remove("unproven");
                        }
                        _ => {}
                    }
                    if confirming && forwarder {
                        let processes = rows[0]["processes"].as_array_mut().unwrap();
                        if case == Probe::Browser(BrowserCase::ForwarderOnlyInWorker) {
                            processes.clear();
                        }
                        processes.push(json!({"pid":813, "executable":executable}));
                    }
                    if confirming && case == Probe::Malformed {
                        rows.push(Value::Null);
                    }
                    return Some(completed(&json!({"ok":true,"installs":rows}).to_string()));
                }
                if request["argv"][0] == "/usr/bin/open" {
                    assert_eq!(request["session"], pin);
                    launched.push(request["argv"].clone());
                    if case == Probe::LostReply { return None; }
                    if retry && !repaired {
                        let path = if case == Probe::OtherJob { "/Other.app" } else { PROBE_INSTALL };
                        return Some(crate::test_support::exited(1, &format!("The application {path} cannot open: OSLaunchdErrorDomain Code=37")));
                    }
                } else if request["argv"][2] == CLEAR_STALE_JOB {
                    assert_eq!(request["session"], pin);
                    assert_eq!(request["argv"][4], PROBE_INSTALL);
                    assert!(!repaired);
                    repaired = true;
                    return Some(completed(if case == Probe::NoJob { "" } else { "removed" }));
                }
                Some(completed(""))
            },
        )
        .await;
    assert_eq!(
        repaired,
        matches!(
            case,
            Probe::Retry
                | Probe::NoJob
                | Probe::ReplacedBeforeRetry
                | Probe::Browser(BrowserCase::Retried)
        )
    );
    if !launched.is_empty() {
        let rows = crate::activity_log::recent(&output, 10);
        assert_eq!(rows.len(), 1, "{case:?}");
        let success = opened.as_ref().is_ok_and(|reply| reply["ok"] == true);
        assert_eq!(rows[0].ok, Some(success), "{case:?}");
        if case == Probe::LostReply {
            assert!(rows[0].coded(Code::Uncertain));
            assert!(!client.controller.pending().unwrap().is_empty());
        }
        if success {
            assert_eq!(rows[0].app.as_deref(), Some(shown));
            assert_eq!(rows[0].bundle_id.as_deref(), bundle);
        }
    }

    assert!(
        Store::at(&output)
            .window_claims()
            .unwrap()
            .iter()
            .any(
                |claim| matches!(claim.work.owned, Owned::Window { pid: 771, .. }) && !claim.shared
            ),
        "a separate window or an unrelated installation must preserve peer claims: {case:?}"
    );
    let claims = Store::at(&output)
        .load(task.key())
        .unwrap()
        .claims()
        .map(|(owned, _)| owned)
        .collect();
    (launched, opened, claims)
}

#[tokio::test]
async fn an_installed_browser_opens_a_separate_window_by_bundle_id_even_on_a_cold_start() {
    for (case, expected) in [
        (
            Probe::Chromium,
            json!([
                "/usr/bin/open",
                "-n",
                "-a",
                PROBE_INSTALL,
                "--args",
                "--new-window",
                "https://example.org/"
            ]),
        ),
        (
            Probe::Namesake,
            json!([
                "/usr/bin/open",
                "-a",
                PROBE_INSTALL,
                "--",
                "https://example.org/"
            ]),
        ),
    ] {
        let (launched, opened, claims) = open_installed_probe(case).await;
        assert_eq!(opened.unwrap()["path"], PROBE_INSTALL);
        assert_eq!(launched, [expected]);
        assert!(
            claims
                .iter()
                .all(|owned| matches!(owned, crate::task::Owned::Install { .. }))
        );
    }
}

#[tokio::test]
async fn a_verified_installed_browser_claims_only_its_new_window_and_never_a_named_launch() {
    for case in [
        BrowserCase::Cold,
        BrowserCase::Running,
        BrowserCase::ForwarderFirst,
        BrowserCase::ForwarderLast,
    ] {
        let (launched, opened, claims) = open_installed_probe(Probe::Browser(case)).await;
        let opened = opened.unwrap();
        assert_eq!(opened["path"], PROBE_INSTALL);
        assert_eq!(
            launched,
            [json!([
                "/usr/bin/open",
                "-n",
                "-a",
                PROBE_INSTALL,
                "--args",
                "--new-window",
                "https://example.org/"
            ])]
        );
        assert_eq!(opened["window"], 4821, "{case:?}");
        assert_eq!(claims.len(), 2);
        assert!(
            claims
                .iter()
                .any(|owned| matches!(owned, task::Owned::Install { .. }))
        );
        assert!(claims.contains(&task::Owned::Window {
            app: "Google Chrome".into(),
            pid: 812,
            start: [123, 456],
            number: 4821
        }));
    }
}

#[tokio::test]
async fn only_a_cold_install_can_claim_a_page_that_first_appears_after_seven_seconds() {
    for case in [BrowserCase::DelayedCold, BrowserCase::DelayedWarm] {
        let (_, opened, claims) = open_installed_probe(Probe::Browser(case)).await;
        let opened = opened.unwrap();
        assert_eq!(opened["path"], PROBE_INSTALL);
        if case == BrowserCase::DelayedCold {
            assert_eq!(opened["window"], 4821);
            assert!(claims.iter().any(|claim| matches!(
                claim,
                task::Owned::Window {
                    pid: 812,
                    start: [123, 456],
                    number: 4821,
                    ..
                }
            )));
        } else {
            assert!(opened.get("window").is_none());
            assert!(matches!(&claims[..], [task::Owned::Install { .. }]));
        }
    }
}

#[tokio::test]
async fn a_changed_browser_before_dispatch_keeps_the_install_but_grants_no_window() {
    for case in [
        BrowserCase::MissingSelectionInventory,
        BrowserCase::MissingDispatchInventory,
        BrowserCase::MissingUnprovenInventory,
        BrowserCase::MissingConfirmationInventory,
        BrowserCase::ChangedNameBeforeDispatch,
        BrowserCase::RunningAtSelection,
        BrowserCase::RunningBeforeDispatch,
        BrowserCase::AppearedBeforeDispatch,
        BrowserCase::MissingBeforeDispatch,
        BrowserCase::ChangedStartBeforeDispatch,
        BrowserCase::Retried,
    ] {
        let (launched, opened, claims) = open_installed_probe(Probe::Browser(case)).await;
        assert_eq!(
            launched.len(),
            if case == BrowserCase::Retried { 2 } else { 1 }
        );
        let opened = opened.unwrap();
        assert_eq!(opened["opened"], true, "{case:?}");
        assert_eq!(opened["path"], PROBE_INSTALL, "{case:?}");
        assert!(opened.get("window").is_none(), "{case:?}");
        assert!(
            matches!(&claims[..], [task::Owned::Install { .. }]),
            "{case:?}"
        );
    }
}

#[tokio::test]
async fn a_verified_launch_cannot_claim_an_ambiguous_or_different_browsers_window() {
    for case in [
        BrowserCase::ForwarderOnlyInWorker,
        BrowserCase::ColdWithForwarder,
        BrowserCase::Restored,
        BrowserCase::Restarted,
        BrowserCase::ChangedPath,
        BrowserCase::ConflictingAlias,
        BrowserCase::ConflictingProcess,
        BrowserCase::NoStart,
    ] {
        let (_, opened, claims) = open_installed_probe(Probe::Browser(case)).await;
        let opened = opened.unwrap();
        assert_eq!(opened["opened"], true);
        assert_eq!(opened["path"], PROBE_INSTALL);
        assert!(opened.get("window").is_none(), "{case:?}");
        assert!(
            matches!(&claims[..], [task::Owned::Install { .. }]),
            "{case:?}"
        );
    }
}

/// Where Probe's install is in the helper.
const PROBE_INSTALL: &str = "/Users/helper/Applications/Probe.app";

#[tokio::test]
async fn an_app_the_task_installed_opens_from_its_install_never_another_copy_of_its_name() {
    let (launched, opened, claims) = open_installed_probe(Probe::Normal).await;
    let opened = opened.unwrap();

    assert_eq!(opened["opened"], true, "{opened}");
    assert_eq!(opened["path"], PROBE_INSTALL);
    assert_eq!(
        launched,
        [json!(["/usr/bin/open", "-a", PROBE_INSTALL])],
        "by its path alone, though LaunchServices knows the name"
    );
    assert!(
        !claims
            .iter()
            .any(|owned| matches!(owned, crate::task::Owned::Launch { .. })),
        "the install's own cleanup quits it: {claims:?}"
    );
}

/// Opening it shares no browser window another task claimed.
#[tokio::test]
async fn an_install_with_no_bundle_id_opens_from_its_install() {
    let (launched, opened, _) = open_installed_probe(Probe::NoBundleId).await;
    assert_eq!(opened.unwrap()["path"], PROBE_INSTALL);
    assert_eq!(launched, [json!(["/usr/bin/open", "-a", PROBE_INSTALL])]);
}

#[tokio::test]
async fn an_unverified_install_never_falls_back_to_another_copy_by_name() {
    let (launched, opened, _) = open_installed_probe(Probe::Changed).await;
    assert_eq!(opened.unwrap_err().code, Code::Input);
    assert!(launched.is_empty());
}

#[tokio::test]
async fn a_running_older_copy_blocks_the_launch_and_cannot_confirm_it_if_it_appears_late() {
    for after_launch in [false, true] {
        let (launched, result, _) = open_installed_probe(if after_launch {
            Probe::ConflictAfter
        } else {
            Probe::ConflictBefore
        })
        .await;
        assert_eq!(launched.len(), usize::from(after_launch));
        assert_eq!(result.unwrap_err().code, Code::Input);
    }
}

#[tokio::test]
async fn an_app_no_task_installed_is_not_found_by_name_and_nothing_else_is_tried() {
    use crate::test_support::{Helper, completed, exited};
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let copies = directory.path().join("copies");
    std::fs::create_dir(&copies).unwrap();
    let mut launched = 0;

    let opened = helper
        .serve(
            open_in(
                &client,
                Some("Probe"),
                &[],
                &[],
                &Copies::in_folder(&copies),
            ),
            |request| {
                if request["op"] == "apps" {
                    return Some(json!({"ok": true, "apps": []}));
                }
                if request["argv"][0] == "/usr/bin/open" {
                    launched += 1;
                    return Some(exited(1, "Unable to find application named 'Probe'\n"));
                }
                Some(completed(""))
            },
        )
        .await
        .unwrap();

    assert_eq!(
        (&opened["opened"], &opened["code"]),
        (&json!(false), &json!("spawn-failed"))
    );
    assert_eq!(launched, 1);
}

#[tokio::test]
async fn an_open_records_the_launched_apps_identity_without_keeping_its_window_title() {
    use crate::{
        activity_log,
        doing::Doing,
        test_support::{Helper, completed},
    };
    use atlas_core::test_support::UID;

    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let client = client.doing(Doing::open(Some("TextEdit"), &[]));
    let mut launched = false;
    let reply = helper
        .serve(
            open_in(
                &client,
                Some("TextEdit"),
                &[],
                &[],
                &Copies::in_folder(&directory.path().join("copies")),
            ),
            |request| {
                Some(if request["op"] == "apps" {
                    if launched {
                        json!({"ok": true, "apps": [{"pid": 812, "name": "TextEdit",
                    "bundleId": "com.apple.TextEdit", "title": "PRIVATE DOCUMENT TITLE"}]})
                    } else {
                        json!({"ok": true, "apps": []})
                    }
                } else {
                    launched = true;
                    completed("")
                })
            },
        )
        .await
        .unwrap();
    assert_eq!(reply["opened"], true);
    let rows = activity_log::recent(client.output_dir().unwrap(), 10);
    assert_eq!(
        rows.len(),
        1,
        "the completion replaces the lower-level run steps"
    );
    assert_eq!(rows[0].app.as_deref(), Some("TextEdit"));
    assert_eq!(rows[0].bundle_id.as_deref(), Some("com.apple.TextEdit"));
    assert_eq!(rows[0].label, None);
    let log =
        std::fs::read_to_string(client.output_dir().unwrap().join(activity_log::FILE)).unwrap();
    assert!(!log.contains("PRIVATE DOCUMENT TITLE"));
}

#[tokio::test]
async fn an_open_stays_successful_when_its_identity_read_fails_or_the_session_changes() {
    use crate::{
        activity_log,
        doing::Doing,
        test_support::{Helper, completed},
    };
    use atlas_core::test_support::UID;

    for changed in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let (client, helper) = Helper::client(directory.path(), UID);
        let helper = if changed {
            helper.moving_after(2)
        } else {
            helper
        };
        let client = client.doing(Doing::open(Some("TextEdit"), &[]));
        let mut lists = 0;
        let reply = helper
            .serve(
                open_in(
                    &client,
                    Some("TextEdit"),
                    &[],
                    &[],
                    &Copies::in_folder(&directory.path().join("copies")),
                ),
                |request| {
                    Some(if request["op"] == "apps" {
                        lists += 1;
                        if lists == 1 {
                            json!({"ok": true, "apps": []})
                        } else {
                            refused("apps")
                        }
                    } else {
                        completed("")
                    })
                },
            )
            .await
            .unwrap();
        assert_eq!(reply["opened"], true);
        let rows = activity_log::recent(client.output_dir().unwrap(), 10);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].bundle_id, None);
        assert!(rows[0].worked());
        assert_eq!(lists, if changed { 1 } else { 2 });
    }
}

#[tokio::test]
async fn opening_a_store_or_a_file_url_to_one_is_refused_before_control_is_taken_or_the_helper_asked()
 {
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let copies = directory.path().join("copies");
    let store = directory.path().join("logins.json");
    std::fs::write(&store, b"{}").unwrap();
    let url = format!("file://{}", directory.path().join(".npm%72c").display());
    let escaped_host = format!(
        "file://%6cocalhost{}",
        directory.path().join(".env").display()
    );
    let numeric_host = format!(
        "file://127.0.0.1{}",
        directory.path().join(".npmrc").display()
    );
    let lone_percent = format!("file://{}", directory.path().join("100%/.env").display());
    for target in [
        store.display().to_string(),
        url,
        escaped_host,
        numeric_host,
        lone_percent,
    ] {
        let error = open_in(
            &client,
            None,
            std::slice::from_ref(&target),
            &[],
            &Copies::in_folder(&copies),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, Code::Credentials, "{target}: {error}");
    }
    assert!(!copies.exists(), "old copies were pruned");
    assert!(
        !directory.path().join("state").exists(),
        "control was taken"
    );
}

#[tokio::test]
async fn opening_a_link_named_like_a_store_is_refused_though_it_leads_elsewhere() {
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let settings = directory.path().join("settings");
    std::fs::write(&settings, b"").unwrap();
    let link = directory.path().join("cookies.sqlite");
    std::os::unix::fs::symlink(&settings, &link).unwrap();
    let error = open_in(
        &client,
        None,
        &[link.display().to_string()],
        &[],
        &Copies::in_folder(&directory.path().join("copies")),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, Code::Credentials, "{error}");
}

#[tokio::test]
async fn opening_a_file_reference_url_is_refused_before_the_helper_is_asked() {
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    let reference = "file:///.file/id=6571367.1234".to_owned();
    let error = open_in(
        &client,
        None,
        std::slice::from_ref(&reference),
        &[],
        &Copies::in_folder(&directory.path().join("copies")),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, Code::Usage, "{error}");
    assert!(
        !directory.path().join("state").exists(),
        "control was taken"
    );
}

#[tokio::test]
async fn opening_a_path_named_like_a_store_that_does_not_exist_is_refused_before_control_is_taken()
{
    let directory = tempfile::tempdir().unwrap();
    let client = crate::test_support::client(directory.path());
    for missing in [
        directory.path().join("missing/.env"),
        directory.path().join("odd://missing/.env"),
        PathBuf::from(".env-missing-here/.npmrc"),
        PathBuf::from(".npmrc"),
    ] {
        let missing = missing.display().to_string();
        let error = open_in(
            &client,
            None,
            std::slice::from_ref(&missing),
            &[],
            &Copies::in_folder(&directory.path().join("copies")),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, Code::Credentials, "{missing}: {error}");
    }
    assert!(
        !directory.path().join("state").exists(),
        "control was taken"
    );
}

#[test]
fn every_file_named_and_every_path_that_exists_is_checked_as_given() {
    let targets = ["odd:/.env", "https://example.com", ".npmrc"].map(str::to_owned);
    let wanted = [
        handoff::Target::Path(PathBuf::from("/real/settings")),
        handoff::Target::Name("https://example.com".into()),
        handoff::Target::Name(".npmrc".into()),
    ];
    let given = given_paths(None, &targets, &wanted);
    assert_eq!(
        given,
        [Path::new("odd:/.env"), Path::new(".npmrc")],
        "a URL is no file"
    );
    let app = [handoff::Target::Name("Safari".into())];
    assert!(
        given_paths(Some("Safari"), &[], &app).is_empty(),
        "an app's name is the helper's"
    );
}

#[tokio::test]
async fn a_persons_launch_is_never_sent_when_their_lease_runs_out_while_the_helper_is_verified() {
    use crate::test_support::{Helper, completed};
    use atlas_control::{Lease, SharedLease};
    use atlas_core::test_support::UID;
    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let lease: SharedLease =
        std::sync::Arc::new(tokio::sync::Mutex::new(Lease::new(Duration::from_secs(10))));
    let token = lease.lock().await.acquire(&client.controller).unwrap();
    let ownership = lease.lock().await.ownership(&token).unwrap();

    // The lease is held still until the helper has been verified for the
    // launch, and runs out then: before the launch is sent.
    let verified = helper.proofs();
    let mut held = lease.clone().lock_owned().await;
    let expiring = async {
        while helper.proofs() == verified {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        held.expire_for_test();
        drop(held);
    };
    let mut sent = Vec::new();
    let launching = helper.serve(
        async {
            let (refused, ()) = tokio::join!(
                open_for_person(
                    &client,
                    &ownership,
                    (&lease, &token),
                    "Google Chrome",
                    "https://github.com",
                    true,
                ),
                expiring,
            );
            refused
        },
        |request| {
            sent.push(request.clone());
            Some(completed(""))
        },
    );
    let refused = launching.await.unwrap_err();

    assert_eq!(refused.code, Code::LeaseLost);
    assert!(helper.proofs() > verified, "the helper was verified first");
    assert!(sent.is_empty(), "nothing was sent: {sent:?}");
    assert!(client.controller.pending().unwrap().is_empty());
    drop(ownership);
    lease.lock().await.release();
}

#[tokio::test]
async fn a_browsers_own_page_opens_for_the_person_once_its_new_window_shows() {
    use crate::test_support::{Helper, completed};
    use atlas_control::{Lease, SharedLease};
    use atlas_core::test_support::UID;
    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let lease: SharedLease =
        std::sync::Arc::new(tokio::sync::Mutex::new(Lease::new(Duration::from_secs(10))));
    let token = lease.lock().await.acquire(&client.controller).unwrap();
    let ownership = lease.lock().await.ownership(&token).unwrap();
    let page = "chrome://settings/clearBrowserData";

    // Chrome ignores its own pages as an argument: an empty window opens
    // first, then the page goes to it as a URL once the window shows.
    let mut sent = Vec::new();
    let mut opened = 0;
    let mut reads_after = 0;
    let launched = helper
        .serve(
            open_for_person(
                &client,
                &ownership,
                (&lease, &token),
                "Google Chrome",
                page,
                true,
            ),
            |request| {
                if request["op"] == "windows" {
                    if opened > 0 {
                        reads_after += 1;
                    }
                    let shown = usize::from(opened > 0 && reads_after > 1);
                    let windows: Vec<Value> = (0..1 + shown)
                        .map(|number| {
                            json!({"number": number, "pid": 812, "owner": "Google Chrome",
                            "title": null, "layer": 0, "alpha": 1.0,
                            "bounds": {"x": 0, "y": 0, "width": 100, "height": 100}})
                        })
                        .collect();
                    return Some(json!({"ok": true, "starts": {}, "windows": windows}));
                }
                if request["argv"][0] == "/usr/bin/open" {
                    sent.push((request["argv"].clone(), reads_after));
                    opened += 1;
                }
                Some(completed(""))
            },
        )
        .await
        .unwrap();

    assert_eq!(launched["opened"], true);
    assert_eq!(
        sent,
        [
            (
                json!([
                    "/usr/bin/open",
                    "-n",
                    "-a",
                    "Google Chrome",
                    "--args",
                    "--new-window"
                ]),
                0
            ),
            (
                json!(["/usr/bin/open", "-a", "Google Chrome", "--", page]),
                2
            ),
        ],
        "the page went once the second read showed the new window"
    );
    drop(ownership);
    lease.lock().await.release();
}

#[tokio::test]
async fn a_web_page_opens_for_the_person_in_a_new_window_at_once() {
    use crate::test_support::{Helper, completed};
    use atlas_control::{Lease, SharedLease};
    use atlas_core::test_support::UID;
    let directory = tempfile::tempdir().unwrap();
    let (client, helper) = Helper::client(directory.path(), UID);
    let lease: SharedLease =
        std::sync::Arc::new(tokio::sync::Mutex::new(Lease::new(Duration::from_secs(10))));
    let token = lease.lock().await.acquire(&client.controller).unwrap();
    let ownership = lease.lock().await.ownership(&token).unwrap();

    let mut sent = Vec::new();
    helper
        .serve(
            open_for_person(
                &client,
                &ownership,
                (&lease, &token),
                "Google Chrome",
                "https://example.com",
                true,
            ),
            |request| {
                assert_ne!(request["op"], "windows", "no window is waited for");
                if request["argv"][0] == "/usr/bin/open" {
                    sent.push(request["argv"].clone());
                }
                Some(completed(""))
            },
        )
        .await
        .unwrap();

    assert_eq!(
        sent,
        [json!([
            "/usr/bin/open",
            "-n",
            "-a",
            "Google Chrome",
            "--args",
            "--new-window",
            "https://example.com"
        ])]
    );
    drop(ownership);
    lease.lock().await.release();
}

#[tokio::test]
async fn process_confirmation_requires_one_surviving_pid_and_a_complete_pinned_inventory() {
    for case in [
        Probe::Exited,
        Probe::DifferentPid,
        Probe::SessionLost,
        Probe::Malformed,
    ] {
        let (launched, result, _) = open_installed_probe(case).await;
        assert_eq!(launched.len(), 1);
        let error = result.unwrap_err();
        assert!(error.details.get("opened").is_none());
    }
    let (_, result, _) = open_installed_probe(Probe::Forwarding).await;
    assert_eq!(result.unwrap()["opened"], true);
}

#[tokio::test]
async fn only_the_same_install_in_the_same_session_can_have_its_stale_job_cleared_and_retried() {
    let (launched, result, _) = open_installed_probe(Probe::Retry).await;
    assert_eq!(launched.len(), 2);
    assert_eq!(result.unwrap()["opened"], true);
    let (launched, result, _) = open_installed_probe(Probe::OtherJob).await;
    assert_eq!(launched.len(), 1);
    assert_eq!(result.unwrap()["opened"], false);
    let (launched, result, _) = open_installed_probe(Probe::ReplacedBeforeRetry).await;
    assert_eq!(launched.len(), 1);
    assert_eq!(result.unwrap_err().code, Code::Input);
}

#[tokio::test]
async fn a_lost_open_reply_stays_uncertain_and_a_repair_that_found_nothing_keeps_the_failure() {
    let (launched, lost, _) = open_installed_probe(Probe::LostReply).await;
    assert_eq!(launched.len(), 1);
    assert!(lost.unwrap_err().uncertain);
    let (launched, failed, _) = open_installed_probe(Probe::NoJob).await;
    assert_eq!(launched.len(), 1);
    assert_eq!(failed.unwrap()["opened"], false);
}
