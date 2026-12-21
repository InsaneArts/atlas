//! Opening apps, files and URLs in the helper: what this side holds is
//! handed over, `open` launches it, and a launch is tried again when
//! launchd still holds a finished job for the app or the app is known only
//! by the task's own install.
use crate::{
    client::{AppList, AppRow, Client, Finished, Run, Verified, WINDOW_LOOKUP},
    handoff, task,
};
use atlas_control::{Ownership, SharedLease};
use atlas_core::{
    error::{Code, Error, Result},
    name::same_text,
    process::Start,
    screen::windows::{Shown, Window},
};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

/// Chromium browsers, by bundle ID and the name they are opened by, that
/// open the URLs given after `--new-window` in a window of their own,
/// whether they start anew or already run: two agents' pages then never
/// share a window, and no window a starting browser restores takes them.
/// Other browsers put later pages into a window already open, as tabs, so
/// none of their windows is ever a task's own.
const OWN_WINDOW_BROWSERS: [(&str, &str); 5] = [
    ("com.google.Chrome", "Google Chrome"),
    ("com.google.Chrome.canary", "Google Chrome Canary"),
    ("org.chromium.Chromium", "Chromium"),
    ("com.brave.Browser", "Brave Browser"),
    ("com.microsoft.edgemac", "Microsoft Edge"),
];

/// Whether `bundle` is the bundle ID of one of [`OWN_WINDOW_BROWSERS`].
fn own_window_bundle(bundle: &str) -> bool {
    OWN_WINDOW_BROWSERS.iter().any(|(id, _)| *id == bundle)
}

/// Whether `app` is the name of one of [`OWN_WINDOW_BROWSERS`].
pub(crate) fn browser_id(app: &str) -> Option<&'static str> {
    let app = match app.rsplit_once('.') {
        Some((name, extension)) if extension.eq_ignore_ascii_case("app") => name,
        _ => app,
    };
    OWN_WINDOW_BROWSERS.iter().find_map(|(id, name)| {
        (same_text(name, app) || id.eq_ignore_ascii_case(app)).then_some(*id)
    })
}

/// A browser may appear by name on a window and by bundle ID in activity.
pub(crate) fn same_browser(first: &str, second: &str) -> bool {
    same_text(first, second) || browser_id(first).is_some_and(|id| Some(id) == browser_id(second))
}

/// How much of what `open` and its cleanup print is read.
const OUTPUT: usize = 4096;

/// `open` inside the helper session: an app by name, files or URLs, or both.
/// The one new window a Chromium browser opened by name shows for web pages
/// is said and claimed for the task, so its cleanup closes it.
///
/// # Errors
///
/// Returns argument, ownership, identity, launch or recording failures. A lost
/// acknowledgement may follow a successful launch; an uncertain result must not be
/// replayed.
pub async fn open(
    client: &Client,
    app: Option<&str>,
    targets: &[String],
    environment: &[String],
) -> Result<Value> {
    open_in(
        client,
        app,
        targets,
        environment,
        &handoff::Copies::of(&client.desktop()),
    )
    .await
}

/// Open `url` in the browser `app` (by its name) for the person, under the
/// control their lease holds (`ownership`): nothing is handed over and no
/// task claims it. With `new_window`, the page gets a window of its own: a
/// web page is the argument of the browser started anew, as Chromium
/// browsers pass it to the copy already running; one of the browser's own
/// pages, which Chromium ignores as an argument, opens as a URL once the
/// new window shows, filling its empty tab.
/// Each launch, a retry included, is sent only while the person's `lease`
/// still holds its token, checked once connected and held until it is
/// sent; success is said only while it still holds.
///
/// # Errors
///
/// Returns `lease-lost` once the lease ran out or was released, identity,
/// launch and recording failures, and `spawn-failed` when macOS could not
/// open it. A lost acknowledgement may follow a launch that went ahead; its
/// outcome stays pending as any run's.
pub async fn open_for_person(
    client: &Client,
    ownership: &Ownership,
    lease: (&SharedLease, &str),
    app: &str,
    url: &str,
    new_window: bool,
) -> Result<Value> {
    task::WindowUse::Open(Some(app.to_owned()))
        .protect(client)
        .await?;
    let open_url = [
        "-a".to_owned(),
        app.to_owned(),
        "--".to_owned(),
        url.to_owned(),
    ];
    if !new_window {
        return launch_for_person(client, ownership, lease, &open_url).await;
    }
    let mut new = vec!["-n".to_owned(), "-a".to_owned(), app.to_owned()];
    new.extend(["--args".to_owned(), "--new-window".to_owned()]);
    if web_page(url) {
        new.push(url.to_owned());
        return launch_for_person(client, ownership, lease, &new).await;
    }
    let verified = client.verify().await?;
    let before = windows_of(client, &verified, app).await;
    launch_for_person(client, ownership, lease, &new).await?;
    let waited = Instant::now();
    while windows_of(client, &verified, app).await <= before && waited.elapsed() < NEW_WINDOW_WAIT {
        tokio::time::sleep(NEW_WINDOW_POLL).await;
    }
    launch_for_person(client, ownership, lease, &open_url).await
}

/// How long a browser's own page waits for the window opened for it, before
/// it opens wherever the browser puts it.
const NEW_WINDOW_WAIT: Duration = Duration::from_secs(5);

/// How often the helper's windows are read while it waits.
const NEW_WINDOW_POLL: Duration = Duration::from_millis(100);

/// How long a window opened for web pages is given to settle before the
/// helper's windows are read again, so a second window shows too.
const NEW_WINDOW_SETTLE: Duration = Duration::from_millis(300);

/// How many windows `app`, by its name, shows in the helper `verified`;
/// none when they can't be read.
async fn windows_of(client: &Client, verified: &Verified, app: &str) -> usize {
    client
        .windows_in(Some(verified), false, WINDOW_LOOKUP)
        .await
        .map_or(0, |shown| {
            shown
                .windows
                .iter()
                .filter(|window| window.owner.as_deref() == Some(app))
                .count()
        })
}

/// One `open` with `arguments` for the person, under their lease.
async fn launch_for_person(
    client: &Client,
    ownership: &Ownership,
    lease: (&SharedLease, &str),
    arguments: &[String],
) -> Result<Value> {
    let mut argv = vec!["/usr/bin/open".to_owned()];
    argv.extend_from_slice(arguments);
    let run = Run::owned(ownership).leased(Some(lease));
    let mut finished = client.run_finished_under(run, argv.clone(), OUTPUT).await?;
    if !finished.succeeded && cleared_stale_launch(client, run, &finished).await? {
        finished = client.run_finished_under(run, argv, OUTPUT).await?;
    }
    // A lease that ran out meanwhile ends the person's flow, opened or not.
    lease.0.lock().await.require(lease.1)?;
    if !finished.succeeded {
        return Err(not_opened(&finished, &[]));
    }
    Ok(json!({"ok": true, "opened": true}))
}

/// [`open`], pruning `open`'s old `copies`.
pub(super) async fn open_in(
    client: &Client,
    app: Option<&str>,
    targets: &[String],
    environment: &[String],
    copies: &handoff::Copies,
) -> Result<Value> {
    if app.is_none() && targets.is_empty() {
        return Err(Error::new(
            Code::Usage,
            "Name an app with --app, a file or URL, or both",
        ));
    }

    let mut argv = open_argv(environment)?;
    let wanted = wanted(app, targets);
    // Before the helper is asked anything: the person's sign-ins and secrets never reach it, by the path given (a link
    // named like a store) or the one it leads to.
    crate::credential_files::refuse(given_paths(app, targets, &wanted))?;
    handoff::refuse_targets(&wanted, copies)?;
    let started = Instant::now();

    // Copying, launching and pruning happen under one ownership, so no other
    // open, close or controller interleaves; only commands agents started
    // with `run` go on beside it.
    let ownership = Arc::new(client.controller.acquire_beside_commands()?);
    let verified = client.verify().await?;
    let listed = client.apps_in(&verified).await?;
    let running = listed.rows();
    task::settle_copies_gone(client, copies.prune(running));

    let web = !targets.is_empty() && targets.iter().all(|target| web_page(target));
    // Protect a possible tab reuse before copying anything. An unknown
    // handler or a path can refer to any browser, including via a symlink.
    let named = app.filter(|app| !app.contains('/'));
    let bundle = named
        .and_then(|name| running_app(&listed, name))
        .and_then(AppRow::bundle_id);
    let new_window = |name: &str, id: Option<&str>| {
        web && id.map_or_else(|| browser_id(name).is_some(), own_window_bundle)
    };
    if !named.is_some_and(|name| new_window(name, bundle)) {
        let handler = match (named.and_then(browser_id), bundle) {
            // A name and a conflicting bundle cannot identify the handler.
            (Some(browser), Some(id)) if !browser.eq_ignore_ascii_case(id) => None,
            (Some(browser), _) => Some(browser),
            _ => bundle.or(named.filter(|_| targets.is_empty())),
        };
        task::WindowUse::Open(handler.map(str::to_owned))
            .protect(client)
            .await?;
    }

    let handed = handoff::hand_over(client, &ownership, wanted, running).await?;
    // Decide how to launch from the path the helper will actually receive.
    let own_window = app.is_some()
        && handed.paths.first().is_some_and(|given| {
            new_window(
                given,
                running_app(&listed, given).and_then(AppRow::bundle_id),
            )
        });
    let copied = handed.copied;
    let mut given = handed.paths.into_iter();

    // Where the app's name or path is in `argv`, for a launch tried again
    // from the task's own install.
    let mut named_at = None;
    if own_window {
        argv.push("-n".to_owned());
    }
    if app.is_some() {
        argv.push("-a".to_owned());
        named_at = Some(argv.len());
        argv.push(given.next().unwrap_or_default());
    }

    if own_window {
        argv.extend(["--args".to_owned(), "--new-window".to_owned()]);
        argv.extend(given);
    } else if !targets.is_empty() {
        argv.push("--".to_owned());
        argv.extend(given);
    }

    // A concurrent command may itself open a window. Never take credit
    // for one while another launch could be in progress.
    let claims = task::Claims::of(client);
    let before = match app.and_then(browser_id) {
        Some(id)
            if own_window && claims.recording() && client.controller.require_known().is_ok() =>
        {
            open_before(client, &verified, &claims, &listed, id).await
        }
        _ => None,
    };

    let (finished, from_install) = launch(
        client,
        Run::owned(&ownership).pinned(&verified),
        app,
        argv,
        named_at,
    )
    .await?;

    let opened = finished.succeeded;
    // An app opened by name is only listed for its task: which of its
    // processes the launch started, nothing can tell. One opened from the
    // task's own install is quit by its cleanup, as the install's.
    if let Some(app) =
        app.filter(|app| opened && !from_install && copied.is_empty() && !app.contains('/'))
    {
        let launch = task::Owned::Launch {
            app: atlas_core::name::bounded(app),
        };
        let _ = task::Claims::of(client).claim(&launch, task::State::Made);
    }

    if !opened {
        return Ok(json!(not_opened(&finished, &copied)));
    }

    // A newly launched app was absent from the pre-launch list. Its
    // identity comes from the helper after the successful launch; a read
    // that fails must not turn an already completed launch into a failure.
    if let Some(name) = client
        .doing
        .as_ref()
        .and_then(crate::doing::Doing::app_name)
        && let Ok(current) = client.verify().await
        && current.session().epoch == verified.session().epoch
        && let Ok(apps) = client.apps_in(&verified).await
        && let Some(app) = super::target::named_app(&apps, name)
    {
        client
            .record_app_completion(app.name(), app.bundle_id(), started.elapsed())
            .await;
    }

    let mut value = json!({ "ok": true, "opened": true });
    if !copied.is_empty() {
        value["copied"] = json!(copied);
    }

    if let (Some(app), Some(before)) = (app, before)
        && !from_install
        && let Some((pid, start, number)) = opened_window(client, &verified, &before).await
    {
        let owned = task::Owned::Window {
            app: atlas_core::name::bounded(app),
            pid,
            start,
            number,
        };
        // A record that cannot be written leaves the window unclaimed, as
        // any window the task did not make: the open went ahead and is not
        // failed for it, and the reply names no window that its cleanup
        // would not close.
        if claims.claim(&owned, task::State::Made).is_ok() {
            value["window"] = json!(number);
        }
    }

    Ok(value)
}

/// A missing app is a possible cold launch. Ambiguity, a missing start
/// time or an app using another browser's name is never such evidence.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Browser {
    Absent,
    Running(i64, Start),
}

fn browser_rows<'a>(apps: &'a AppList, id: &'a str) -> impl Iterator<Item = &'a AppRow> {
    apps.rows().iter().filter(move |row| {
        row.name().and_then(browser_id) == Some(id)
            || row
                .bundle_id()
                .is_some_and(|bundle| bundle.eq_ignore_ascii_case(id))
    })
}

fn browser_process(apps: &AppList, id: &str) -> Option<Browser> {
    let mut matching = browser_rows(apps, id);
    let Some(row) = matching.next() else {
        return Some(Browser::Absent);
    };
    if matching.next().is_some() || row.bundle_id()? != id {
        return None;
    }
    running_browser(apps, row)
}

fn running_browser(apps: &AppList, row: &AppRow) -> Option<Browser> {
    let pid = i64::try_from(row.pid()).ok()?;
    let start = *apps.starts().ok()?.get(&pid)?;
    (pid > 0 && start[0] > 0 && start[1] < 1_000_000).then_some(Browser::Running(pid, start))
}

/// Chromium can briefly list a second process under the same name:
/// a copy forwarding the URL to an existing browser, or the browser's
/// embedded notification service starting up. Neither can own a window,
/// and both confirming samples must see the browser alone.
fn launch_peer(apps: &AppList, id: &str, original: Browser) -> Option<(Browser, i64)> {
    let mut rows = browser_rows(apps, id);
    let (one, two) = (rows.next()?, rows.next()?);
    if rows.next().is_some() || one.pid() == two.pid() {
        return None;
    }
    let (host, peer) = if one.bundle_id()? != id
        || matches!(original,Browser::Running(pid,_) if i64::try_from(two.pid()).ok()==Some(pid))
    {
        (two, one)
    } else {
        (one, two)
    };
    let executable = Path::new(host.executable()?);
    if host.bundle_id()? != id || !executable.is_absolute() {
        return None;
    }
    let browser = running_browser(apps, host)?;
    let other = Path::new(peer.executable()?);
    if peer.bundle_id()? == id {
        if browser != original || other != executable {
            return None;
        }
    } else {
        let macos = executable.parent()?;
        let contents = macos.parent()?;
        if peer.bundle_id()?.strip_prefix(id)? != ".framework.AlertNotificationService"
            || !macos.ends_with("Contents/MacOS")
            || !other.starts_with(contents.join("Frameworks"))
            || other
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return None;
        }
    }
    Some((browser, i64::try_from(peer.pid()).ok()?))
}

/// Recheck the browser identity of a window claim just before cleanup.
pub(crate) fn browser_owns(apps: &AppList, app: &str, pid: i64, start: Start) -> bool {
    browser_id(app).and_then(|id| browser_process(apps, id)) == Some(Browser::Running(pid, start))
}

struct OpenBefore {
    id: &'static str,
    browser: Browser,
    highest: i64,
    existing: std::collections::BTreeSet<i64>,
}

/// Include hidden and minimized windows in the baseline. Do not treat
/// an app starting or restarting between these observations as absent.
async fn open_before(
    client: &Client,
    verified: &Verified,
    claims: &task::Claims,
    listed: &AppList,
    id: &'static str,
) -> Option<OpenBefore> {
    client.controller.require_no_run_left().ok()?;
    tokio::time::timeout(
        WINDOW_LOOKUP,
        crate::jobs::require_quiet(client, verified.session().epoch.uid),
    )
    .await
    .ok()?
    .ok()?;
    let browser = browser_process(listed, id)?;
    let open = client
        .ordinary_windows_in(verified, WINDOW_LOOKUP)
        .await
        .ok()?;
    if browser_process(&client.apps_in(verified).await.ok()?, id)? != browser {
        return None;
    }
    for window in &open.windows {
        if window.owner.as_deref().and_then(browser_id) == Some(id) {
            let Browser::Running(pid, start) = browser else {
                return None;
            };
            if window.pid != pid || open.starts.get(&pid) != Some(&start) {
                return None;
            }
        }
    }
    claims.settle_closed_windows(&open);
    Some(OpenBefore {
        id,
        browser,
        existing: open
            .windows
            .iter()
            .filter(|window| matches!(browser, Browser::Running(pid, _) if window.pid == pid))
            .map(|window| window.number)
            .collect(),
        highest: open
            .windows
            .iter()
            .map(|window| window.number)
            .max()
            .unwrap_or(0),
    })
}

/// Chromium creates off-screen backing windows for the menu bar and
/// one-point surfaces at the origin alongside each new browser window.
/// Neither shape is a page, even if it appears on screen.
fn backing_shape(window: &Window, shown: &Shown) -> bool {
    let bounds = &window.bounds;
    (bounds.x == 0.0 && bounds.y == 0.0 && bounds.width == 1.0 && bounds.height == 1.0)
        || shown
            .windows
            .iter()
            .any(|other| other.is_menu_bar() && other.bounds == *bounds)
}

#[derive(Clone, Copy)]
enum Sighting {
    Waiting,
    Starting { page: i64, unresolved: i64 },
    Appearing(i64),
    Visible(i64),
}

/// Chromium allocates the page and its backing windows at the origin
/// before sizing them. Nothing can be confirmed while they are unsized.
fn unsized_surface(window: &Window) -> bool {
    let b = &window.bounds;
    b.x == 0.0 && b.y == 0.0 && b.width == 0.0 && b.height == 0.0
}

impl OpenBefore {
    /// A cold browser can allocate its titled page and a second, as yet
    /// unidentified surface together. Track both until the next sample.
    fn starting_pair(
        &self,
        pid: i64,
        start: Start,
        all: &Shown,
        shown: &Shown,
        pair: [&Window; 2],
    ) -> Option<Sighting> {
        if self.browser != Browser::Absent {
            return None;
        }
        for window in pair {
            if !unsized_surface(window)
                || window.number <= self.highest
                || !all.holds(pid, start, window.number)?
                || window.owner.as_deref().and_then(browser_id) != Some(self.id)
                || shown.windows.iter().any(|w| w.number == window.number)
            {
                return None;
            }
        }
        let [a, b] = pair;
        let (page, other) = if a.title.is_none() { (b, a) } else { (a, b) };
        (other.title.is_none() && !page.title.as_deref()?.is_empty()).then_some(
            Sighting::Starting {
                page: page.number,
                unresolved: other.number,
            },
        )
    }

    /// The unidentified ID must still exist in the same browser, now
    /// positively identifiable as a hidden, untitled backing surface.
    fn confirms_backing(
        &self,
        pid: i64,
        start: Start,
        all: &Shown,
        shown: &Shown,
        number: i64,
    ) -> bool {
        all.holds(pid, start, number) == Some(true)
            && !shown.windows.iter().any(|w| w.number == number)
            && all.windows.iter().any(|w| {
                w.number == number
                    && w.layer == 0
                    && w.owner.as_deref().and_then(browser_id) == Some(self.id)
                    && w.title.as_deref() == Some("")
                    && backing_shape(w, shown)
            })
    }

    /// The inventories are taken in sequence. Remember an ID seen on
    /// either side, even before both lists agree. A second candidate
    /// ends the observation unless both are still being allocated.
    fn sighting(&self, pid: i64, start: Start, all: &Shown, shown: &Shown) -> Option<Sighting> {
        let fresh =
            |w: &&Window| w.pid == pid && w.layer == 0 && !self.existing.contains(&w.number);
        let mut sizing = false;
        let mut ordinary = all.windows.iter().filter(fresh).filter(|w| {
            // Only a hidden, explicitly untitled backing surface can
            // accompany the new window without making it ambiguous.
            sizing |= unsized_surface(w);
            !(w.title.as_deref() == Some("")
                && (backing_shape(w, shown) || unsized_surface(w))
                && !shown.windows.iter().any(|other| other.number == w.number))
        });
        let mut on_screen = shown.windows.iter().filter(fresh);
        let full = ordinary.next();
        let screen = on_screen.next();
        let Some(window) = full.or(screen) else {
            return Some(Sighting::Waiting);
        };
        let number = window.number;
        if number <= self.highest || on_screen.next().is_some() {
            return None;
        }
        if let Some(second) = ordinary.next() {
            if screen.is_some() || ordinary.next().is_some() {
                return None;
            }
            return self.starting_pair(pid, start, all, shown, [window, second]);
        }
        for (list, entry) in [(all, full), (shown, screen)] {
            if let Some(row) = entry {
                if row.number != number
                    || !list.holds(pid, start, number)?
                    || row.owner.as_deref().and_then(browser_id) != Some(self.id)
                    || backing_shape(row, shown)
                {
                    return None;
                }
            } else if list.windows.iter().any(|w| w.number == number) {
                return None;
            }
        }
        if !sizing && full.is_some() && shown.visible(pid, start, number)? {
            Some(Sighting::Visible(number))
        } else {
            Some(Sighting::Appearing(number))
        }
    }
}

/// A claim needs the same single new ordinary window twice, visible
/// and in the same browser instance, without a second hidden candidate.
async fn opened_window(
    client: &Client,
    verified: &Verified,
    before: &OpenBefore,
) -> Option<(i64, Start, i64)> {
    let stopped = || client.controller.interrupt().asked().is_some() || client.stop_marked();
    let observe = async {
        let mut previous = Sighting::Waiting;
        let mut confirming = false;
        let mut expected = before.browser;
        let mut peer_pid = None;
        let mut peer_start = None;
        loop {
            if stopped() {
                return None;
            }
            let apps = client.apps_in(verified).await.ok()?;
            let (browser, peer) = match browser_process(&apps, before.id) {
                Some(browser) => (browser, None),
                None => {
                    let (browser, peer) = launch_peer(&apps, before.id, before.browser)?;
                    (browser, Some(peer))
                }
            };
            if let Some(other) = peer {
                if peer_pid.replace(other).is_some_and(|seen| seen != other) {
                    return None;
                }
                if let Some(&start) = apps.starts().ok()?.get(&other)
                    && (start[0] == 0
                        || start[1] >= 1_000_000
                        || peer_start.replace(start).is_some_and(|seen| seen != start))
                {
                    return None;
                }
            }
            if expected != Browser::Absent && browser != expected {
                return None;
            }
            if let Browser::Running(pid, start) = browser {
                expected = browser;
                let all = client
                    .ordinary_windows_in(verified, WINDOW_LOOKUP)
                    .await
                    .ok()?;
                let shown = client
                    .windows_in(Some(verified), false, WINDOW_LOOKUP)
                    .await
                    .ok()?;
                if all.windows.iter().chain(&shown.windows).any(|w| {
                    Some(w.pid) == peer_pid
                        || (w.pid != pid
                            && w.owner.as_deref().and_then(browser_id) == Some(before.id))
                }) {
                    return None;
                }
                let current = before.sighting(pid, start, &all, &shown)?;
                match (previous, current) {
                    (Sighting::Waiting, _) => {}
                    (
                        Sighting::Starting { page, unresolved },
                        Sighting::Visible(id) | Sighting::Appearing(id),
                    ) if page == id
                        && before.confirms_backing(pid, start, &all, &shown, unresolved) => {}
                    (Sighting::Appearing(a), Sighting::Appearing(b) | Sighting::Visible(b))
                        if a == b => {}
                    (Sighting::Visible(a), Sighting::Visible(b)) if a == b => {
                        if confirming && peer.is_none() {
                            // Stop may have arrived during either window read.
                            return (!stopped()).then_some((pid, start, a));
                        }
                    }
                    _ => return None,
                }
                previous = current;
                confirming = peer.is_none() && matches!(current, Sighting::Visible(_));
                if confirming {
                    tokio::time::sleep(NEW_WINDOW_SETTLE).await;
                    continue;
                }
            }
            tokio::time::sleep(NEW_WINDOW_POLL).await;
        }
    };
    tokio::time::timeout(NEW_WINDOW_WAIT, observe).await.ok()?
}

/// The start of `open`'s command line: each of `environment`, which must be
/// NAME=VALUE, passed to what it opens.
fn open_argv(environment: &[String]) -> Result<Vec<String>> {
    let mut argv = vec!["/usr/bin/open".to_owned()];

    for variable in environment {
        if variable
            .split_once('=')
            .is_none_or(|(name, _)| name.is_empty())
        {
            return Err(Error::new(
                Code::Usage,
                format!("--env takes NAME=VALUE, not {variable}"),
            ));
        }

        argv.extend(["--env".to_owned(), variable.clone()]);
    }

    Ok(argv)
}

/// The one app running in the helper that `app` names: by its name, or,
/// for a path, the app whose executable is inside that bundle. Several
/// processes of it must agree on its bundle.
fn running_app<'a>(listed: &'a AppList, app: &str) -> Option<&'a AppRow> {
    if !app.contains('/') {
        return super::target::named_app(listed, app);
    }

    let inside = Path::new(app).join("Contents/MacOS");
    let mut running = listed.rows().iter().filter(|row| {
        row.executable()
            .is_some_and(|executable| Path::new(executable).starts_with(&inside))
    });
    let first = running.next()?;
    running
        .all(|row| row.bundle_id() == first.bundle_id())
        .then_some(first)
}

/// Whether `target` is a web page's address.
fn web_page(target: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        target
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

/// The arguments of `open` to check as given, beside `wanted`, what they resolved to: each file named, whether or
/// not it exists (a missing `.env` is no URL), and whatever exists here, however it looks. An app given by name is
/// the helper's to look up.
fn given_paths<'a>(
    app: Option<&'a str>,
    targets: &'a [String],
    wanted: &[handoff::Target],
) -> Vec<&'a Path> {
    app.into_iter()
        .map(|app| (app, app.contains('/')))
        .chain(
            targets
                .iter()
                .map(|target| (target.as_str(), !handoff::has_scheme(target))),
        )
        .zip(wanted)
        .filter(|((_, file), target)| *file || matches!(target, handoff::Target::Path(_)))
        .map(|((given, _), _)| Path::new(given))
        .collect()
}

/// What `open` hands over to the helper: the app first, then each file or
/// URL.
fn wanted(app: Option<&str>, targets: &[String]) -> Vec<handoff::Target> {
    // A name is the helper's to look up; a path is this side's file.
    let app = app.map(|app| {
        if app.contains('/') {
            handoff::resolve(app)
        } else {
            handoff::Target::Name(app.to_owned())
        }
    });

    app.into_iter()
        .chain(targets.iter().map(|target| handoff::resolve(target)))
        .collect()
}

/// Run `open`'s `argv`, again once a finished job launchd still held for
/// the app is removed, and from the task's own install when LaunchServices
/// does not know the app named at `named_at`. How the last run ended, and
/// whether that launch was from the install.
async fn launch(
    client: &Client,
    run: Run<'_>,
    app: Option<&str>,
    mut argv: Vec<String>,
    named_at: Option<usize>,
) -> Result<(Finished, bool)> {
    let mut finished = client.run_finished_under(run, argv.clone(), OUTPUT).await?;

    if !finished.succeeded && cleared_stale_launch(client, run, &finished).await? {
        finished = client.run_finished_under(run, argv.clone(), OUTPUT).await?;
    }

    // An app this task installed that LaunchServices does not know by its
    // name yet opens from where the install is.
    if let (Some(app), Some(at)) = (app.filter(|app| !app.contains('/')), named_at)
        && !finished.succeeded
        && finished.said().contains("Unable to find application named")
        && let Some(path) = crate::install_app::installed_path(client, app).await
    {
        argv[at] = path;
        let finished = client.run_finished_under(run, argv, OUTPUT).await?;
        return Ok((finished, true));
    }

    Ok((finished, false))
}

/// How `open`'s message ends for an app that runs in one account at a time
/// and is already open in another (`kLSMultipleSessionsNotSupportedErr`).
/// Only the end is matched: the app's name and path come before it.
const ONE_ACCOUNT_AT_A_TIME: &str = "with error -10829.";

/// A launch that failed, said with its code and with the `copied` copies
/// made for it, which stay reported: the launch may still be on its way (a
/// Gatekeeper question, say), and close removes them.
fn not_opened(finished: &Finished, copied: &[crate::handoff::Copied]) -> Error {
    let mut error = if finished.timed_out {
        Error::new(
            Code::WaitFailed,
            "macOS did not finish opening that in time; it may still be launching: \
             run atlas wait --app NAME, or look with atlas apps",
        )
        .with("timedOut", json!(true))
    } else {
        let said = finished.said();
        let said = said.trim();
        let error = if said.ends_with(ONE_ACCOUNT_AT_A_TIME) {
            Error::new(
                Code::SpawnFailed,
                "That app runs in one account at a time, and it is already open in another \
                 account on this Mac.",
            )
            .with(
                "next",
                json!(atlas_core::error::advice::OPEN_IN_ANOTHER_ACCOUNT),
            )
        } else {
            Error::new(
                Code::SpawnFailed,
                if said.is_empty() {
                    "macOS could not open that in the helper"
                } else {
                    said
                },
            )
        };
        match finished.unread() {
            Some(cause) => error.with_source(cause),
            None => error,
        }
    };

    error = error.with("opened", json!(false));
    if !copied.is_empty() {
        // Non-Unicode paths leave the whole copied detail null, as before.
        let copied: Option<Vec<Value>> = copied
            .iter()
            .map(|copy| Some(json!({"from": copy.from.to_str()?, "to": copy.to.to_str()?})))
            .collect();
        error = error.with("copied", copied.map_or(Value::Null, Value::Array));
    }

    error
}

/// After a failed `open`, remove the finished job launchd still holds for
/// its app, when that is why it failed: an app opened again just as it quit
/// can leave one, and every later launch fails until it is gone. Whether
/// one was removed, so the launch is worth trying again.
async fn cleared_stale_launch(client: &Client, run: Run<'_>, failed: &Finished) -> Result<bool> {
    let said = failed.said();
    let Some(bundle) = stale_launch(&said) else {
        return Ok(false);
    };

    let argv = vec![
        "/bin/sh".to_owned(),
        "-c".to_owned(),
        CLEAR_STALE_JOB.to_owned(),
        "sh".to_owned(),
        bundle.to_owned(),
    ];
    let cleared = client.run_finished_under(run, argv, OUTPUT).await?;

    Ok(!cleared.output().is_empty())
}

/// The app whose launch launchd refused because it still holds that app's
/// finished job (error 37, "Operation already in progress"), from what
/// `open` said.
pub(super) fn stale_launch(said: &str) -> Option<&str> {
    if !said.contains("OSLaunchdErrorDomain Code=37") {
        return None;
    }

    let rest = said.split_once("The application ")?.1;
    let end = rest.find(".app ")? + ".app".len();
    let app = &rest[..end];

    app.starts_with('/').then_some(app)
}

/// In the helper, remove launchd's jobs for the app at `$1` that are not
/// running (none of its windows or processes go with them): exactly the
/// labels `application.<its bundle id>.<n>.<n>`, never an app whose bundle
/// id merely begins with it. It prints only the labels it removed. The next
/// launch submits a fresh job.
const CLEAR_STALE_JOB: &str = r#"id=$(/usr/bin/plutil -extract CFBundleIdentifier raw -o - "$1/Contents/Info.plist" 2>/dev/null) || exit 0
case "$id" in *[!A-Za-z0-9.-]*|'') exit 0;; esac
/bin/launchctl list | /usr/bin/awk -v prefix="application.$id." '
  $1 == "-" && index(tolower($3), tolower(prefix)) == 1 &&
  substr($3, length(prefix) + 1) ~ /^[0-9]+\.[0-9]+$/ { print $3 }' |
while read -r label; do
  /bin/launchctl remove "$label" 2>/dev/null && echo "$label"
done
exit 0"#;

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
