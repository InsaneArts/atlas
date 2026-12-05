//! The viewer as the menu bar app's own: serving it until the person quits,
//! opening its viewer window, and rendering its panel for visual checks.
use super::{
    MENUBAR_RECORD, Viewer,
    http::{CONNECTIONS, accept, bind},
    local::{address, post_local, record_for, running},
    settings::remove_record,
    unanswered, unpoisoned,
};
use crate::menubar::{App, Line};
use atlas_client::client::Client;
use atlas_core::{
    desktop::DesktopId,
    error::{Code, Error, Result},
    files,
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

impl Viewer {
    /// Pass `line` to the app this viewer serves.
    pub(super) fn send(&self, line: Line) -> Result<()> {
        unpoisoned(&self.app)
            .as_ref()
            .ok_or_else(|| Error::new(Code::Menubar, "No menu bar is attached to this viewer"))?
            .send(line)
            .map_err(|_| Error::new(Code::Menubar, "The menu bar is not running"))
    }
}

/// Serve the viewer for the menu bar app until the person quits it, or
/// until interrupted, terminated or hung up: nothing to report then. When
/// the menu bar already runs on `port`, it says so instead; one serving the
/// same records on another port refuses it.
/// `ready` receives the redacted startup record after the app launches and its
/// private record is saved, before accepting requests. Binding, launching or
/// recording failures are returned without reporting readiness.
///
/// # Errors
///
/// Returns configuration, listener, app-launch or service failures. Disconnect and shutdown
/// cleanup retain unknown input outcomes and never acknowledge them from a timeout.
pub async fn serve(
    client: Client,
    port: u16,
    program: crate::menubar::Program,
    ready: impl FnOnce(&Value),
) -> Result<Value> {
    use tokio::signal::unix::{SignalKind, signal};

    let output = client.output_dir()?.to_path_buf();
    let path = output.join(MENUBAR_RECORD);

    let (listener, viewer) = match bind(client, port, Some(&program.config)).await {
        Ok(bound) => bound,
        Err(error) if error.code == Code::PortInUse => {
            return blocking(move || already_running(&output, port, error)).await;
        }
        Err(error) => return Err(error),
    };
    // One menu bar keeps its record in a folder, on whatever port, until
    // the record is gone; another is refused before it launches or records.
    *unpoisoned(&viewer.alone) = Some(crate::menubar::alone(&output)?);
    // And one service runs for this account, whatever its settings.
    let _station = super::station::Station::claim(&program.config, port, &viewer.incarnation)?;
    viewer.idle_leave.give();
    // It serves every desktop the settings list, and views the one the
    // person viewed last, before anything is served.
    let home = atlas_core::config::home()?;
    *unpoisoned(&viewer.station_home) = Some(home.clone());
    viewer.adopt_viewed();
    viewer.follow_settings().await;

    // Stopping it any of these ways releases control and removes its record.
    let mut terminated = signal(SignalKind::terminate())?;
    let mut hung_up = signal(SignalKind::hangup())?;

    let (lines, receiver) = tokio::sync::mpsc::unbounded_channel();
    *unpoisoned(&viewer.app) = Some(lines);
    // A sign-in an earlier service died holding is taken over before
    // anything is served, so no request finds it unheld; a service that
    // cannot take it over does not serve.
    viewer.adopt_interrupted()?;
    // Control an earlier service held when it died is let go by the helper's
    // input service once it runs out: waited for, a short while, so the
    // person's next Take Control finds it gone. An outcome it left unknown
    // stays pending for recovery whatever happens here.
    let _ = tokio::time::timeout(DEAD_CONTROL, viewer.client().wait_for_no_control()).await;

    // The frame service lives as long as this viewer and follows its helper.
    // Without it the app reads pictures over this viewer's address as before.
    let (pipe_stop, pipe) = keep_pipe(viewer.clone());

    // The shipped app attaches itself and outlives this service; one built
    // in a checkout is its child, as before. The record names a viewer with
    // an app; none is left when the app does not start.
    let (mut app, attaching) = if program.attaches {
        let attach = super::attach::Attach::bind().await?;
        // Started by whoever asks for the window or the menu bar, and by
        // the login that brings the menu bar; never by another start of this
        // service, so a service started again does not bring back an app the
        // person quit.
        viewer.attaching.program(program.clone());
        let attaching =
            tokio::spawn(attach.serve(viewer.clone(), program.executable.clone(), receiver));
        if crate::menubar::started_at_login() {
            viewer.attaching.ensure()?;
        }
        (None, Some(attaching))
    } else {
        let app = App::launch(&program, &viewer.url, &viewer.app_secret, receiver).await?;
        *unpoisoned(&viewer.app_process) = app.process();
        (Some(app), None)
    };
    let record = json!({
        "url": viewer.url,
        "pid": std::process::id(),
        "startedAt": atlas_core::time::timestamp().to_string(),
    });
    files::write_private(&path, &serde_json::to_vec_pretty(&record)?)?;
    *unpoisoned(&viewer.record) = Some((path, record.clone()));
    // The record every desktop finds this service by, naming each one's
    // records folder; the one above stays for commands of earlier builds.
    let discovery = super::station::service_record(&home);
    if let Some(folder) = discovery.parent() {
        files::private_folder(folder, Code::Menubar)?;
    }
    files::write_private(&discovery, &serde_json::to_vec_pretty(&record)?)?;
    *unpoisoned(&viewer.discovery) = Some((discovery, record.clone()));
    viewer.follow_settings().await;

    // The URL is a bearer capability: it stays in the private record and
    // with the app, never in output.
    let mut shown = record.clone();
    shown["url"] = json!("held by the menu bar");

    ready(&shown);

    let pictures = tokio::spawn(prune_pictures(viewer.clone()));
    let expiry = expire_control(viewer.clone());
    let upkeep = tokio::spawn(super::upkeep::keep_up(viewer.clone()));
    let producing = tokio::spawn(super::produce::produce(viewer.clone()));

    // Changes in progress in the helper (taking control, input, recovery)
    // end first, however long the helper takes, and no more begin; then
    // control ends. Only then are open connections given a few seconds.
    let shutdown_view = viewer.clone();
    accept(listener, viewer.clone(), CONNECTIONS, async move {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminated.recv() => {}
            _ = hung_up.recv() => {}
            // An app that attaches may quit and come back: the service goes on.
            () = child_exited(&mut app) => {}
        }

        // No restart of the person's idle time begins from here; one under
        // way, a moment's work, is waited for off the runtime.
        let leave = shutdown_view.idle_leave.clone();
        let _ = tokio::task::spawn_blocking(move || leave.take_back()).await;

        // The feed's writer ends before the feed closes, so nothing begins
        // it again while the service ends.
        producing.abort();
        let _ = producing.await;
        shutdown_view.close().await;
        let _ = shutdown_view.release(None).await;
    })
    .await;

    expiry.abort();
    pictures.abort();
    upkeep.abort();
    if let Some(attaching) = attaching {
        attaching.abort();
    }
    viewer.close().await;
    let _ = viewer.release(None).await;
    let _ = pipe_stop.send(());
    let _ = pipe.await;

    // The records go with this viewer, unless another has replaced them.
    if let Some((path, _)) = unpoisoned(&viewer.record).take() {
        remove_record(&path);
    }
    if let Some((path, _)) = unpoisoned(&viewer.discovery).take() {
        remove_record(&path);
    }
    viewer.idle_leave.take_back();
    unpoisoned(&viewer.alone).take();

    Ok(Value::Null)
}

/// How long a starting service waits for control a service that died held
/// to be let go.
const DEAD_CONTROL: Duration = Duration::from_secs(10);

/// The app this service started as its child ending; never, for an app that
/// attaches.
async fn child_exited(app: &mut Option<App>) {
    match app {
        Some(app) => app.exited().await,
        None => std::future::pending().await,
    }
}

/// Keep a frame service for the helper `viewer` serves now, until told to
/// stop: when its settings name another helper, the old service ends, its
/// committed pictures are forgotten and a new one starts. A service that
/// cannot start is tried again each second.
fn keep_pipe(
    viewer: Arc<Viewer>,
) -> (
    tokio::sync::oneshot::Sender<()>,
    tokio::task::JoinHandle<()>,
) {
    let (stop, mut stopped) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let mut running: Option<(Arc<Client>, crate::frame_pipe::service::Service)> = None;
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = &mut stopped => break,
                _ = tick.tick() => {}
            }
            let client = viewer.client();
            let same = |serving: &Arc<Client>| match (serving.link.socket(), client.link.socket()) {
                (Ok(serving), Ok(client)) => {
                    serving.peer_uid == client.peer_uid && serving.path == client.path
                }
                (Err(_), Err(_)) => serving.desktop().id() == client.desktop().id(),
                _ => false,
            };
            if running.as_ref().is_some_and(|(serving, _)| same(serving)) {
                continue;
            }
            if let Some((_, old)) = running.take() {
                unpoisoned(&viewer.pipe).take();
                // Stopped first, so no late commit of the old helper's
                // pictures is kept after they are forgotten.
                old.stop().await;
                viewer.forget_committed();
            }
            running = start_pipe(&viewer, client.clone())
                .await
                .map(|service| (client, service));
        }
        unpoisoned(&viewer.pipe).take();
        if let Some((_, service)) = running {
            service.stop().await;
        }
    });
    (stop, task)
}

/// Start the frame service for `client`'s helper, its committed pictures
/// kept for input, and offer it on `viewer`'s address; none when it cannot
/// start, as when another service already serves this helper.
async fn start_pipe(
    viewer: &Arc<Viewer>,
    client: Arc<Client>,
) -> Option<crate::frame_pipe::service::Service> {
    let held = Arc::downgrade(viewer);
    let witness: crate::frame_pipe::broker::Witness = Arc::new(move |key, epoch, at| {
        if let Some(viewer) = held.upgrade() {
            viewer.remember_committed(key, epoch, at);
        }
    });
    // While the person signs in, only the app this viewer serves is shown
    // the screen; afterwards others see only what was captured since.
    let shown = Arc::downgrade(viewer);
    let controller = client.controller.clone();
    let privacy = crate::frame_pipe::broker::Privacy {
        visible: Arc::new(move || controller.screen_visible().ok()),
        exempt: Arc::new(move |peer| {
            let app = shown
                .upgrade()
                .and_then(|viewer| *unpoisoned(&viewer.app_process));
            app == Some(peer.instance)
        }),
    };
    let service = crate::frame_pipe::service::start(
        client,
        viewer.frame_width,
        witness,
        privacy,
        viewer.input_sent.clone(),
    )
    .await
    .ok()?;
    *unpoisoned(&viewer.pipe) = Some(service.descriptor().clone());
    Some(service)
}

impl Viewer {
    /// End control whose lease ran out. False once shutdown began, whose own
    /// release ends control instead.
    pub(super) async fn end_expired(&self) -> bool {
        // Ending expired control is a change like any other.
        let Some(_changing) = self.changing().await else {
            return false;
        };

        let expired = {
            let mut lease = self.lease.lock().await;
            lease.expire();
            lease.expired()
        };
        if expired {
            let _ = self.release(None).await;
        }
        true
    }
}

/// Keep the pictures taken before agents' actions to their week and room
/// while the viewer runs, even once none is taken any more: pruned now, and
/// again when the oldest left expires or the settings move the output
/// folder, never more often. Every folder served since it started is
/// pruned, so pictures left in an earlier one still expire. Saving a
/// picture prunes too, and none taken later expires before the oldest left.
pub(super) async fn prune_pictures(viewer: Arc<Viewer>) {
    loop {
        let pruning = unpoisoned(&viewer.outputs).clone();
        let keep = viewer.client().selected.desktop.activity().keep();
        let next = tokio::task::spawn_blocking(move || {
            pruning
                .iter()
                .map(|folder| atlas_client::before::prune(folder, keep))
                .min()
        });
        let Ok(Some(next)) = next.await else {
            return;
        };
        tokio::select! {
            () = tokio::time::sleep(next) => {}
            () = viewer.output_moved.notified() => {}
        }
    }
}

/// End control whose lease ran out, in a task of its own, until shutdown
/// begins.
fn expire_control(viewer: Arc<Viewer>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if !viewer.end_expired().await {
                break;
            }
        }
    })
}

/// Run `work`, which waits on the local viewer's socket (for seconds at
/// most), off the async runtime.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| unanswered().with_source(error))?
}

/// The port is taken. When the menu bar holds it, that succeeds: it is
/// already running, as its process.
fn already_running(output: &Path, port: u16, taken: Error) -> Result<Value> {
    let Some(bar) = running(&record_for(output), port) else {
        return Err(taken);
    };

    Ok(json!({"ok": true, "alreadyRunning": true, "running": true, "pid": bar["pid"]}))
}

/// The private address of the menu bar's viewer, starting the menu bar
/// first when it is not running.
pub(crate) async fn launched_url(config: &Path, port: u16, output: &Path) -> Result<String> {
    let (_, record) = crate::menubar::launch(config, port, output).await?;
    address(&record)
        .map(str::to_owned)
        .ok_or_else(|| Error::new(Code::Menubar, "The menu bar's record names no viewer"))
}

/// Have the app run beside the menu bar's service recorded as `record`:
/// started again when the person quit it.
///
/// # Errors
///
/// Returns a record that names no service, and the service's refusal or
/// failure to start the app.
pub async fn keep_app(record: &Value) -> Result<()> {
    let url = address(record)
        .map(str::to_owned)
        .ok_or_else(|| Error::new(Code::Menubar, "The menu bar's record names no viewer"))?;
    blocking(move || post_local(&url, "app/viewer", &json!({"window": false}))).await?;
    Ok(())
}

/// Open the viewer window in the menu bar app on `desktop`, or on the one
/// viewed when it names none, starting the menu bar first when it is not
/// running. It prints nothing.
pub(crate) async fn open_viewer(
    config: &Path,
    port: u16,
    output: &Path,
    desktop: Option<&DesktopId>,
) -> Result<()> {
    let url = launched_url(config, port, output).await?;
    let asked = desktop.map_or_else(|| json!({}), |desktop| json!({"desktop": desktop}));
    blocking(move || post_local(&url, "app/viewer", &asked)).await?;
    Ok(())
}

/// [`open_viewer`] on `client`'s desktop when this command named one, else
/// on the one viewed, saying that the viewer is open: a VM's once it is
/// added and its keeper gives live pictures. Atlas.app opened from Finder
/// names none, so it opens on the desktop the person last chose rather than
/// being refused for asking for the default.
///
/// # Errors
///
/// Returns a VM's refusal of a live window, viewer configuration, launch or
/// readiness failures, and the service's refusal to view that desktop. A
/// failed launch can leave owned work requiring cleanup.
pub async fn monitor(config: &Path, port: u16, client: &Client) -> Result<Value> {
    let desktop = names_a_desktop().then(|| client.desktop().id());
    if desktop.is_some() {
        client.live_window_served().await?;
    }
    open_viewer(config, port, client.output_dir()?, desktop.as_ref()).await?;
    Ok(json!({"ok": true, "viewer": "open"}))
}

/// Whether this process named its desktop: with `--desktop`, its
/// environment, the Atlas command that started it, or the agent session
/// it runs in.
fn names_a_desktop() -> bool {
    atlas_core::config::desktops::process_selection().names_one()
        || atlas_core::host::HostSession::from_env().is_some()
}

/// Render the menu bar panel, fed by a private viewer on a free port, in the
/// light and dark appearances. For visual checks; it never takes control.
///
/// # Errors
///
/// Returns viewer, app-launch, timeout or rendering failures. A successful process exit
/// alone does not prove a later interactive viewer works.
pub async fn render_menubar(
    client: Client,
    program: &crate::menubar::Program,
    directory: &Path,
) -> Result<Value> {
    let (listener, viewer) = bind(client, 0, None).await?;
    let server = tokio::spawn(accept(
        listener,
        viewer.clone(),
        CONNECTIONS,
        std::future::pending(),
    ));
    let outcome = render_into(program, &viewer, directory).await;

    server.abort();
    let _ = viewer.release(None).await;
    let paths = outcome?;

    Ok(json!({"ok": true, "paths": paths}))
}

/// Render each panel into a private folder of this process's own, then
/// publish it into `directory` through that folder's own descriptor: the
/// renderer never writes where another account could have put a link, and
/// the destination is never Atlas's own folder nor one another account can
/// change. The published paths.
async fn render_into(
    program: &crate::menubar::Program,
    viewer: &Arc<Viewer>,
    directory: &Path,
) -> Result<Vec<PathBuf>> {
    use std::os::unix::fs::DirBuilderExt;

    // The destination, proven unchangeable by any other account, opened once.
    let published = atlas_core::checked::folder(directory)?;
    // A private folder of this process's own, which no other account may
    // write, for the renderer to write into.
    let private = std::env::temp_dir().join(format!("atlas-render-{}", atlas_core::files::token()));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&private)
        .map_err(|error| atlas_core::error::Error::writing(&private, error))?;
    let cleanup = scopeguard(&private);

    let mut paths = Vec::new();
    for (name, dark) in [("light", false), ("dark", true)] {
        let file = format!("menubar-{name}.png");
        let into = private.join(&file);
        crate::menubar::render(program, &viewer.url, &into, dark).await?;
        let bytes = std::fs::read(&into)
            .map_err(|error| atlas_core::error::Error::writing(&into, error))?;
        published.replace(std::ffi::OsStr::new(&file), &bytes, 0o644)?;
        paths.push(published.path().join(&file));
    }
    drop(cleanup);
    Ok(paths)
}

/// Remove a private render folder when the render ends, however it ends.
fn scopeguard(folder: &Path) -> impl Drop {
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    Cleanup(folder.to_path_buf())
}
