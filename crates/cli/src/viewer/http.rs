//! The viewer's HTTP server on the loopback interface: connections within
//! their limits, each request only from the viewer's own origin and private
//! address, routed once and answered in a task of its own.
use super::{
    LEASE_SECONDS, LeaseRefusal, SERVICE, Viewer,
    desks::Desk,
    frames::{FRAME_REUSE, FRAME_WIDTH, Frames},
    unpoisoned,
};
use crate::menubar::Line;
use atlas_client::client::Client;
use atlas_control::{HoldKind, Lease};
use atlas_core::screen::frame::Frame;
use atlas_core::{
    error::{Code, Error, Result},
    files,
};
use axum::{
    body::{Body, Bytes, to_bytes},
    extract::Request,
    http::{HeaderMap, HeaderValue, Method, StatusCode},
    response::Response,
};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc, time::Duration};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{Mutex, OwnedSemaphorePermit, RwLock, RwLockReadGuard, Semaphore, watch},
};

/// How many requests the viewer serves at once.
pub(super) const CONCURRENT_REQUESTS: usize = 32;
/// Requests kept for ending control, so a busy viewer still lets go.
const URGENT_REQUESTS: usize = 8;
/// Requests kept for renewing control, so renewals neither wait behind
/// other requests nor take the slots that end control.
pub(super) const RENEWALS: usize = 4;
/// How many connections are open at once; more wait to be accepted.
pub(super) const CONNECTIONS: usize = 64;
/// How long a connection may take to send a request's headers. An idle
/// connection closes after as long.
const HEADER_DEADLINE: Duration = Duration::from_secs(15);
/// How long a new connection may take to ask for something at the viewer's
/// private address. One that has not closes, so connections nobody uses
/// cannot keep every place taken.
pub(super) const FIRST_REQUEST: Duration = Duration::from_secs(3);
/// The largest request body, in bytes.
const MAX_BODY: usize = 32768;
/// The header the Atlas app names itself by on every request: the secret
/// the viewer gave it on its standard input when it started it.
pub(super) const APP_SECRET_HEADER: &str = "x-atlas-app-secret";

/// Bind the viewer for `client` on `port` (0 picks a free one). With
/// `settings`, it follows that file when it names another helper.
pub(super) async fn bind(
    client: Client,
    port: u16,
    settings: Option<&Path>,
) -> Result<(TcpListener, Arc<Viewer>)> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
        .await
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::AddrInUse => Error::new(
                Code::PortInUse,
                format!("Port {port} is in use by another program."),
            ),
            _ => error.into(),
        })?;

    let authority = listener.local_addr()?.to_string();
    Ok((listener, configured(client, authority, settings)))
}

/// Configure the viewer independently of its listener, so control and
/// recording can be checked without networking.
pub(super) fn configured(
    mut client: Client,
    authority: String,
    settings: Option<&Path>,
) -> Arc<Viewer> {
    // Everything this viewer does in the helper is the person's doing, and
    // their input is gathered into a row a span.
    client.actor = atlas_client::client::Actor::Viewer;
    client.person_input = Some(atlas_client::client::PersonInput::default());
    let prefix = format!("/{}/", files::token());
    let outputs = vec![client.records().to_path_buf()];
    Arc::new(Viewer {
        client: std::sync::Mutex::new(Arc::new(client)),
        settings: settings.map(Path::to_path_buf),
        settings_text: std::sync::Mutex::new(None),
        desks: super::desks::Desks::default(),
        elsewhere: super::elsewhere::Elsewhere::default(),
        viewed: std::sync::Mutex::new(None),
        station_home: std::sync::Mutex::new(None),
        discovery: std::sync::Mutex::new(None),
        #[cfg(test)]
        stand_ins: std::sync::Mutex::new(Vec::new()),
        outputs: std::sync::Mutex::new(outputs),
        output_moved: tokio::sync::Notify::new(),
        lease: Arc::new(Mutex::new(Lease::new(Duration::from_secs(LEASE_SECONDS)))),
        lease_epoch: Mutex::new(None),
        lease_client: std::sync::Mutex::new(None),
        guest_owner: std::sync::Mutex::new(None),
        input_recording: Mutex::new(()),
        closed: RwLock::new(false),
        frames: Mutex::new(Frames::default()),
        committed: std::sync::Mutex::new(std::collections::VecDeque::new()),
        pipe: std::sync::Mutex::new(None),
        input_sent: Arc::new(tokio::sync::Notify::new()),
        frame_width: FRAME_WIDTH,
        frame_reuse: FRAME_REUSE,
        capture: std::sync::Mutex::new(None),
        requests: Semaphore::new(CONCURRENT_REQUESTS),
        urgent: Semaphore::new(URGENT_REQUESTS),
        renewals: Semaphore::new(RENEWALS),
        url: format!("http://{authority}{prefix}"),
        prefix,
        authority,
        app: std::sync::Mutex::new(None),
        account_name: tokio::sync::Mutex::new(None),
        look: tokio::sync::Mutex::new(None),
        looks_forgotten: std::sync::atomic::AtomicU64::new(0),
        feed: super::feed::Feed::default(),
        observed: watch::Sender::new(std::collections::BTreeMap::new()),
        accounts_home: std::sync::Mutex::new(atlas_core::config::home().ok()),
        sign_in: Mutex::new(None),
        interrupted: std::sync::Mutex::new(None),
        resolving: Mutex::new(()),
        pinned: tokio::sync::RwLock::new(()),
        #[cfg(test)]
        recovery_pause: super::interrupted::Pause::default(),
        app_process: std::sync::Mutex::new(None),
        attaching: Arc::default(),
        last_status: tokio::sync::watch::Sender::new(None),
        app_secret: atlas_core::name::random_hex(64),
        incarnation: atlas_core::name::random_hex(32),
        input_started: std::sync::Mutex::new(None),
        record: std::sync::Mutex::new(None),
        alone: std::sync::Mutex::new(None),
        idle_leave: atlas_client::idle_time::Leave::default(),
    })
}

/// Answer requests on `listener` until `shutdown` resolves. A connection
/// must send each request's headers within [`HEADER_DEADLINE`], and at most
/// `connections` are open at once; more wait to be accepted.
pub(super) async fn accept(
    listener: TcpListener,
    viewer: Arc<Viewer>,
    connections: usize,
    shutdown: impl std::future::Future<Output = ()>,
) {
    let open = Arc::new(Semaphore::new(connections));
    let (closing, closed) = watch::channel(());
    let mut http = hyper::server::conn::http1::Builder::new();
    http.timer(hyper_util::rt::TokioTimer::new())
        .header_read_timeout(HEADER_DEADLINE);
    tokio::pin!(shutdown);

    loop {
        let next = tokio::select! {
            () = &mut shutdown => break,
            next = connection(&listener, &open) => next,
        };
        let Some((stream, permit)) = next else {
            continue;
        };

        serve_connection(&http, stream, permit, &viewer, closed.clone());
    }

    drop(listener);
    drop(closing);

    // Requests still open finish, within a few seconds. Changes in the
    // helper are not cut here: shutdown waits for those itself.
    let _ = tokio::time::timeout(
        Duration::from_secs(5),
        open.acquire_many(u32::try_from(connections).unwrap_or(u32::MAX)),
    )
    .await;
}

/// Answer requests on `stream` in a task of its own, which holds `permit`
/// until the connection closes. A connection that has not asked for
/// anything at the viewer's private address within [`FIRST_REQUEST`]
/// closes then; one that has stays open between requests for the app.
/// Once `closed` changes, the request in progress finishes and the
/// connection closes.
fn serve_connection(
    http: &hyper::server::conn::http1::Builder,
    stream: TcpStream,
    permit: OwnedSemaphorePermit,
    viewer: &Arc<Viewer>,
    mut closed: watch::Receiver<()>,
) {
    // Small input requests must not wait behind Nagle and delayed ACKs.
    if stream.set_nodelay(true).is_err() {
        return;
    }
    let (named, mut naming) = watch::channel(false);
    let service = hyper::service::service_fn({
        let viewer = viewer.clone();
        move |request: hyper::Request<hyper::body::Incoming>| {
            if request.uri().path().starts_with(&viewer.prefix) {
                named.send_replace(true);
            }

            let viewer = viewer.clone();
            async move {
                Ok::<_, std::convert::Infallible>(handle(viewer, request.map(Body::new)).await)
            }
        }
    });
    let served = http.serve_connection(hyper_util::rt::TokioIo::new(stream), service);

    tokio::spawn(async move {
        let _permit = permit;
        tokio::pin!(served);

        let first = async move {
            tokio::time::timeout(FIRST_REQUEST, naming.wait_for(|named| *named))
                .await
                .is_ok_and(|named| named.is_ok())
        };

        tokio::select! {
            _ = served.as_mut() => return,
            _ = closed.changed() => {}
            named = first => {
                if !named {
                    return;
                }

                tokio::select! {
                    _ = served.as_mut() => return,
                    _ = closed.changed() => {}
                }
            }
        }

        // Closing: the request in progress finishes, then it closes.
        served.as_mut().graceful_shutdown();
        let _ = served.await;
    });
}

/// The next connection, once a place is open for it. None when accepting
/// failed (too many open files, say); it pauses first.
async fn connection(
    listener: &TcpListener,
    open: &Arc<Semaphore>,
) -> Option<(TcpStream, OwnedSemaphorePermit)> {
    let permit = open.clone().acquire_owned().await.ok()?;

    match listener.accept().await {
        Ok((stream, _)) => Some((stream, permit)),
        Err(_) => {
            tokio::time::sleep(Duration::from_millis(100)).await;
            None
        }
    }
}

/// The header `key` in `headers`, when it is there as text.
pub(super) fn header<'a>(headers: &'a HeaderMap, key: &str) -> Option<&'a str> {
    headers.get(key)?.to_str().ok()
}

/// A client can abort any request. Its connection drops the request's
/// future when that happens, which could stop between a quarantine or
/// lease change and its matching cleanup. Each request therefore runs to
/// completion in its own task.
async fn handle(viewer: Arc<Viewer>, request: Request) -> Response {
    // A reader waiting on the feed changes nothing: its wait is its
    // connection's, and ends when the reader goes away.
    if request.method() == Method::GET
        && request.uri().path().strip_prefix(&viewer.prefix) == Some("events.json")
    {
        return respond(viewer, request).await;
    }
    tokio::spawn(respond(viewer, request))
        .await
        .unwrap_or_else(|_| refused(500, "Viewer request failed"))
}

/// What a request at the viewer's private address asks for, by its method
/// and the path after that address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    /// The address itself, which says what serves it.
    Service,
    /// What changed since a reader last looked, waiting a while for it.
    Events,
    Read(Read),
    /// Opening the viewer window in the app.
    OpenViewer,
    Change(Change),
}

/// A route's identity, method and path, declared together.
macro_rules! routes {
    (
        GET { $($read:ident => $read_path:literal,)+ }
        POST { $($change:ident => $change_path:literal,)+ }
    ) => {
        /// A read for the app: it changes nothing in the helper.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Read { $($read),+ }

        /// A change in the helper, which shutdown waits for.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Change { $($change),+ }

        impl Route {
            /// The route `method` asks for at `path`; None for any other.
            fn parse(method: &Method, path: &str) -> Option<Self> {
                if *method == Method::GET {
                    return match path {
                        "" => Some(Self::Service),
                        "events.json" => Some(Self::Events),
                        $($read_path => Some(Self::Read(Read::$read)),)+
                        _ => None,
                    };
                }

                if *method != Method::POST {
                    return None;
                }

                match path {
                    "app/viewer" => Some(Self::OpenViewer),
                    $($change_path => Some(Self::Change(Change::$change)),)+
                    _ => None,
                }
            }
        }
    };
}

routes! {
    GET {
        Status => "status.json",
        Activity => "activity.json",
        Sessions => "sessions.json",
        // What cleaning up a session would do.
        Cleanup => "cleanup.json",
        Screenshots => "screenshots.json",
        Screenshot => "screenshot.png",
        Frame => "frame.png",
        // How to pair with the frame service, when this viewer runs one.
        Pipe => "pipe.json",
        // What Atlas asks the person before an agent sends, with what would
        // be sent: theirs alone.
        Asks => "asks.json",
        // Every desktop served, and which one is viewed.
        Desktops => "desktops.json",
    }
    POST {
        Recover => "recover",
        Cleanup => "cleanup",
        // The person's stop for agents, or their resume.
        Hold => "control/hold",
        Input => "input",
        Acquire => "control/acquire",
        Renew => "control/renew",
        Release => "control/release",
        Revoke => "control/revoke",
        // The person's own list of the helper's accounts.
        AddAccount => "accounts/add",
        RemoveAccount => "accounts/remove",
        SetLevel => "accounts/level",
        // The person's answer to a question, and the end of what they allowed.
        Answer => "asks/answer",
        EndAllowed => "allowed/end",
        // Signing the helper in to a site, or deleting a site's data or the
        // browser's in its own settings, with agents paused and the screen
        // hidden from them; then renewing, finishing or giving up on it.
        SignInStart => "sign-in/start",
        ForgetStart => "forget/start",
        ResetStart => "reset/start",
        SignInRenew => "sign-in/renew",
        SignInDone => "sign-in/done",
        SignInCancel => "sign-in/cancel",
        // Finishing or cancelling a sign-in an earlier service was holding
        // when it died.
        SignInInterrupted => "sign-in/interrupted",
        // Viewing another desktop, and the person's start or stop of a VM.
        View => "view",
        Power => "desktops/power",
        // The person's Show Window on a VM open for maintenance.
        ShowWindow => "desktops/show-window",
    }
}

impl Route {
    /// Whether only the Atlas app may ask for it: the person's questions
    /// with what would be sent, their answers, accounts and sign-ins, the
    /// menu bar's emergency stop, which ends a sign-in, viewing another
    /// desktop, a VM's power and showing its maintenance window. Taking,
    /// renewing, giving back and using control, and Stop, stay open to the
    /// terminal viewer too, but for a VM's control ([`Route::persons_on_vm`]);
    /// Resume is the app's alone, by its body.
    fn app_only(self) -> bool {
        match self {
            Self::Read(Read::Asks) => true,
            Self::Change(
                Change::Revoke
                | Change::AddAccount
                | Change::RemoveAccount
                | Change::SetLevel
                | Change::Answer
                | Change::EndAllowed
                | Change::SignInStart
                | Change::ForgetStart
                | Change::ResetStart
                | Change::SignInRenew
                | Change::SignInDone
                | Change::SignInCancel
                | Change::SignInInterrupted
                | Change::View
                | Change::Power
                | Change::ShowWindow,
            ) => true,
            Self::Service
            | Self::Events
            | Self::Read(_)
            | Self::OpenViewer
            | Self::Change(
                Change::Recover
                | Change::Cleanup
                | Change::Hold
                | Change::Input
                | Change::Acquire
                | Change::Renew
                | Change::Release,
            ) => false,
        }
    }

    /// Whether it is the person's alone, which on a VM only the Atlas app
    /// may ask for, the desktop it is for held from before it is judged:
    /// taking, renewing, using and giving back control, recovery and
    /// cleanup, and every step of a sign-in. A VM is never controlled from
    /// a terminal, nor by anything an agent runs.
    fn persons_on_vm(self) -> bool {
        match self {
            Self::Change(
                Change::Input
                | Change::Acquire
                | Change::Renew
                | Change::Release
                | Change::Recover
                | Change::Cleanup
                | Change::SignInStart
                | Change::ForgetStart
                | Change::ResetStart
                | Change::SignInRenew
                | Change::SignInDone
                | Change::SignInCancel
                | Change::SignInInterrupted,
            ) => true,
            Self::Service
            | Self::Events
            | Self::Read(_)
            | Self::OpenViewer
            | Self::Change(
                Change::Hold
                | Change::Revoke
                | Change::AddAccount
                | Change::RemoveAccount
                | Change::SetLevel
                | Change::Answer
                | Change::EndAllowed
                | Change::View
                | Change::Power
                | Change::ShowWindow,
            ) => false,
        }
    }

    /// Whether it keeps or ends control or stops agents, which have slots
    /// of their own.
    fn urgent(self) -> bool {
        match self {
            // The person's answer ends an agent's wait, and finishing a
            // sign-in ends control: neither waits behind other requests.
            Self::Change(
                Change::Hold
                | Change::Release
                | Change::Revoke
                | Change::Answer
                | Change::SignInDone
                | Change::SignInCancel
                | Change::SignInInterrupted,
            ) => true,
            Self::Service
            | Self::Events
            | Self::Read(_)
            | Self::OpenViewer
            | Self::Change(
                Change::Recover
                | Change::Cleanup
                | Change::Input
                | Change::Acquire
                | Change::Renew
                | Change::AddAccount
                | Change::RemoveAccount
                | Change::SetLevel
                | Change::EndAllowed
                | Change::SignInStart
                | Change::ForgetStart
                | Change::ResetStart
                | Change::SignInRenew
                | Change::View
                | Change::Power
                | Change::ShowWindow,
            ) => false,
        }
    }
}

/// Answer one request: only from the viewer's own origin and private
/// address, within a free slot, and for a known route.
pub(super) async fn respond(viewer: Arc<Viewer>, request: Request) -> Response {
    let incarnation = viewer.incarnation.clone();
    let mut response = reply_to(viewer, request).await;
    if let Ok(value) = axum::http::HeaderValue::from_str(&incarnation) {
        response
            .headers_mut()
            .insert(super::INCARNATION_HEADER, value);
    }
    response
}

/// The reply to `request`, before it names this viewer's incarnation.
async fn reply_to(viewer: Arc<Viewer>, request: Request) -> Response {
    let origin = format!("http://{}", viewer.authority);
    if header(request.headers(), "host") != Some(&viewer.authority)
        || (request.method() == Method::POST
            && header(request.headers(), "origin") != Some(&origin))
        || header(request.headers(), "origin").is_some_and(|given| given != origin)
    {
        return refused(403, "Local same-origin access only");
    }

    let Some(path) = request.uri().path().strip_prefix(&viewer.prefix) else {
        return refused(404, "Unknown viewer address");
    };
    let route = Route::parse(request.method(), path);

    // The address itself answers, with the process serving it, so a
    // running viewer can be found and stopped however busy it is.
    if route == Some(Route::Service) {
        return json_response(
            200,
            json!({
                "ok": true,
                "service": SERVICE,
                "pid": std::process::id(),
                "protocol": super::PROTOCOL,
                "capabilities": super::CAPABILITIES,
                "incarnation": viewer.incarnation,
                "desktopKey": viewer.client().desktop().record_key().as_str(),
                "events": if viewer.feed.available() { "available" } else { "unavailable" },
            }),
        );
    }

    // The app names itself by the secret only it was given.
    let app = header(request.headers(), APP_SECRET_HEADER)
        .is_some_and(|given| same_secret(given.as_bytes(), viewer.app_secret.as_bytes()));
    if route.is_some_and(Route::app_only) && !app {
        return json_response(403, json!(not_the_app()));
    }

    // The feed's waits have a pool of their own, outside every other
    // route's slots.
    if route == Some(Route::Events) {
        let (feed, after) = feed_position(request.uri().query());
        let (code, body) = viewer.feed.answer(feed, after).await;
        return json_response(code, body);
    }

    // Ending control has slots of its own, so a busy viewer still lets go;
    // so has renewing it, which kept waiting would end control the person
    // holds.
    let slots = match route {
        Some(Route::Change(Change::Renew)) => &viewer.renewals,
        Some(route) if route.urgent() => &viewer.urgent,
        _ => &viewer.requests,
    };
    let Ok(_slot) = slots.try_acquire() else {
        return json_response(
            503,
            json!({"ok": false, "code": "busy", "error": "Viewer is busy"}),
        );
    };

    match route {
        // The list of desktops is of every one, whichever the request names.
        Some(Route::Read(Read::Desktops)) => {
            viewer.follow_settings().await;
            json_response(200, viewer.listed())
        }
        Some(Route::Read(read)) => {
            let named = named_in_query(request.uri().query());
            if named.is_none() && app && viewer.unnamed_refused().await {
                return json_response(400, json!(unnamed()));
            }
            // The status of any desktop served, the one viewed or another.
            if read == Read::Status
                && let Some(named) = named
                && let Some(status) = viewer.status_named(named, app).await
            {
                return json_response(200, status);
            }
            // What was done on any other desktop served, from its records.
            if read == Read::Activity
                && let Some(named) = named
                && let Some(desk) = viewer.named_other(Some(&json!(named))).await.flatten()
            {
                return match viewer
                    .activity_elsewhere(&desk, request.uri().query(), app)
                    .await
                {
                    Err(error) if error.code == Code::Input => json_response(400, json!(error)),
                    outcome => read_reply(outcome),
                };
            }
            let named = named.map(|named| json!(named));
            let Some(_pinned) = viewer.pin(named.as_ref()).await else {
                return json_response(409, json!(another_desktop()));
            };
            answer(&viewer, read, request.uri().query(), app).await
        }
        Some(Route::OpenViewer) => match read_named(request).await {
            Ok(body) if body.get("desktop").is_none() && app && viewer.unnamed_refused().await => {
                json_response(400, json!(unnamed()))
            }
            Ok(body) => match viewer.open_on(body.get("desktop"), app).await {
                Err(error) if error.code == Code::Permission => json_response(403, json!(error)),
                Err(error) => json_response(409, json!(error)),
                Ok(()) => match viewer.pin(body.get("desktop")).await {
                    Some(_pinned) => open_app_viewer(&viewer, body["window"] != false),
                    None => json_response(409, json!(another_desktop())),
                },
            },
            Err(response) => response,
        },
        Some(Route::Change(change)) => match read_named(request).await {
            // Resume is the person's: only the app may lift a Stop.
            Ok(body) if change == Change::Hold && body["on"] == false && !app => {
                json_response(403, json!(not_the_app()))
            }
            // A Stop is for every desktop, whichever one a request names;
            // viewing one and a VM's power name their own.
            Ok(body)
                if (change == Change::Hold && body["on"] == true)
                    || matches!(change, Change::View | Change::Power | Change::ShowWindow) =>
            {
                apply(&viewer, change, &body).await
            }
            Ok(body) if body.get("desktop").is_none() && app && viewer.unnamed_refused().await => {
                json_response(400, json!(unnamed()))
            }
            // Resume is for the desktop named, any one served; a desktop
            // named by anything but its ID is refused.
            Ok(body) if change == Change::Hold && body["on"] == false => {
                match viewer.named_other(body.get("desktop")).await {
                    Some(Some(desk)) => resume_other(&viewer, &desk.client, &body).await,
                    Some(None) => {
                        let Some(_pinned) = viewer.pin(body.get("desktop")).await else {
                            return json_response(409, json!(another_desktop()));
                        };
                        apply(&viewer, change, &body).await
                    }
                    None => json_response(409, json!(another_desktop())),
                }
            }
            // A person's own route holds the desktop it is for, named or
            // not, from before it is judged to its end: a VM's is the
            // person's, in their app alone, whichever desktop is viewed or
            // holds the control taken.
            Ok(body) if Route::Change(change).persons_on_vm() => {
                let Some(_pinned) = viewer.pin_held(body.get("desktop")).await else {
                    return json_response(409, json!(another_desktop()));
                };
                if !app
                    && let Some(refused) =
                        persons_vm(&viewer.client()).or_else(|| persons_vm(&viewer.holder()))
                {
                    return json_response(403, json!(refused));
                }
                apply(&viewer, change, &body).await
            }
            // Anything else is for the one viewed.
            Ok(body) => {
                let Some(_pinned) = viewer.pin(body.get("desktop")).await else {
                    return json_response(409, json!(another_desktop()));
                };
                apply(&viewer, change, &body).await
            }
            Err(response) => response,
        },
        Some(Route::Service | Route::Events) | None => refused(404, "Unknown operation"),
    }
}

/// The feed position a reader names: `feed=F&after=N`.
fn feed_position(query: Option<&str>) -> (Option<&str>, u64) {
    let value = |key: &str| {
        query?
            .split('&')
            .find_map(|pair| pair.strip_prefix(key)?.strip_prefix('='))
    };
    let after = value("after").and_then(|after| after.parse().ok());
    (
        value("feed").filter(|_| after.is_some()),
        after.unwrap_or(0),
    )
}

/// The desktop `query` names, as `desktop=` its ID.
fn named_in_query(query: Option<&str>) -> Option<&str> {
    query?
        .split('&')
        .find_map(|pair| pair.strip_prefix("desktop="))
}

/// The refusal of a request for a desktop this service does not serve.
pub(super) fn another_desktop() -> Error {
    Error::new(
        Code::ConfigInvalid,
        "This Atlas serves another desktop than the one asked for",
    )
}

/// The refusal of the app's request that names no desktop, once more than
/// one is served.
fn unnamed() -> Error {
    Error::new(
        Code::Input,
        "Name the desktop this is for: Atlas serves more than one",
    )
}

impl Viewer {
    /// Whether a request naming the desktop `named` by its ID, or none,
    /// is for the desktop this viewer serves: one that names none means
    /// the only one.
    fn serves(&self, named: Option<&str>) -> bool {
        named.is_none_or(|named| named == self.client().desktop().id().as_str())
    }

    /// Hold the desktop a request names, `named`, for as long as the
    /// request runs: the settings are followed first, then the helper does
    /// not change until it ends. None when this viewer serves another
    /// desktop, or `named` is anything but an ID; a request that names none
    /// is for the only one, and holds nothing.
    async fn pin(
        self: &Arc<Self>,
        named: Option<&Value>,
    ) -> Option<Option<RwLockReadGuard<'_, ()>>> {
        let Some(named) = named else {
            return Some(None);
        };
        let Value::String(named) = named else {
            return None;
        };
        self.follow_settings().await;
        let pinned = self.pinned.read().await;
        self.serves(Some(named)).then_some(Some(pinned))
    }

    /// [`Viewer::pin`], holding the desktop served for as long as the
    /// request runs even when it names none.
    async fn pin_held(self: &Arc<Self>, named: Option<&Value>) -> Option<RwLockReadGuard<'_, ()>> {
        match named {
            Some(_) => self.pin(named).await.flatten(),
            None => Some(self.pinned.read().await),
        }
    }

    /// Whether an app request that names no desktop is refused: once more
    /// than one is served, the settings followed first.
    async fn unnamed_refused(self: &Arc<Self>) -> bool {
        self.follow_settings().await;
        self.several()
    }

    /// The desktop served that `named` names by its ID, when it is another
    /// than the one viewed: `Some(None)` for the one viewed or none named,
    /// and None for anything else.
    async fn named_other(self: &Arc<Self>, named: Option<&Value>) -> Option<Option<Desk>> {
        let Some(named) = named else {
            return Some(None);
        };
        let Value::String(named) = named else {
            return None;
        };
        self.follow_settings().await;
        let desk = self.desk(named)?;
        Some((!Arc::ptr_eq(&desk.client, &self.client())).then_some(desk))
    }

    /// The status of `named`, by its ID, when it is a desktop served other
    /// than the one viewed, as the person's app (`person`) or anyone else
    /// is shown it; None for the one viewed or any other name.
    async fn status_named(self: &Arc<Self>, named: &str, person: bool) -> Option<Value> {
        let until = tokio::time::Instant::now() + atlas_client::overview::READ_DEADLINE;
        let desk = self.named_other(Some(&json!(named))).await.flatten()?;
        Some(self.status_of(&desk.client, person, until).await)
    }

    /// Before the viewer window opens on `named`, by its ID: view it, when
    /// it is another desktop served than the one viewed and the person's
    /// own app (`app`) asks, unless the person controls the one viewed,
    /// which is never taken from them for it. Anyone else opens only the
    /// desktop viewed. Anything else is judged as the window's own request.
    async fn open_on(self: &Arc<Self>, named: Option<&Value>, app: bool) -> Result<()> {
        let Some(Some(desk)) = self.named_other(named).await else {
            return Ok(());
        };
        if !app {
            return Err(Error::new(
                Code::Permission,
                format!(
                    "Atlas shows {} now. Only the person switches it to {}, in the Atlas app.",
                    self.client().selected.name,
                    desk.name
                ),
            ));
        }
        if self.lease.lock().await.active() || unpoisoned(&self.interrupted).is_some() {
            return Err(Error::new(
                Code::Busy,
                format!(
                    "You control {} in Atlas; give control back before opening {}.",
                    self.client().selected.name,
                    desk.name
                ),
            ));
        }
        self.view(&json!({"desktop": named})).await.map(|_| ())
    }
}

/// Ask the app to open its viewer window.
fn open_app_viewer(viewer: &Viewer, window: bool) -> Response {
    // The app the person quit is started again; the window waits for it,
    // asked for again of each app that comes until one takes it up.
    if window {
        viewer.attaching.want_window();
    }
    if let Err(error) = viewer.attaching.ensure() {
        return json_response(409, json!(error));
    }
    if !window {
        return json_response(200, json!({"ok": true}));
    }
    match viewer.send(Line::Viewer) {
        Ok(()) => json_response(200, json!({"ok": true, "viewer": "open"})),
        Err(error) => json_response(409, json!(error)),
    }
}

/// Make `change` in the helper as `body` asks. Absent tokens read as empty,
/// so the lease and frame checks keep their precedence.
async fn apply(viewer: &Arc<Viewer>, change: Change, body: &Value) -> Response {
    // Held to the end of the request, cleanup included, so shutdown waits
    // for it.
    let Some(_changing) = viewer.changing().await else {
        return refused(503, "The viewer is closing");
    };

    let owner = body["lease"].as_str();
    let lease = owner.unwrap_or_default();
    let frame = body["frame"].as_str().unwrap_or_default();
    let outcome = match change {
        Change::Recover => viewer.recover().await,
        Change::Cleanup => viewer.clean_up(body["session"].as_str()).await,
        // Control a viewer holds is left alone either way. A Stop holds
        // every desktop served, as atlas stop does.
        Change::Hold => match body["on"].as_bool() {
            Some(true) => {
                let each = viewer.every_desktop_now().await;
                let held = atlas_client::stop_all::stop_each(each).await;
                // The shared look says how the helper stood before.
                viewer.forget_look();
                held
            }
            Some(false) => resumed(viewer, &viewer.client()).await,
            None => Err(Error::new(Code::Input, "Hold requires a boolean on")),
        },
        Change::View => viewer.view(body).await,
        Change::Power => viewer.power(body).await,
        Change::ShowWindow => viewer.show_window(body).await,
        Change::Input => viewer.input(lease, frame, &body["actions"]).await,
        Change::Acquire => viewer.acquire(frame).await,
        Change::Renew => viewer.renew(lease, frame).await,
        Change::Release => viewer
            .release(Some(lease))
            .await
            .map(|()| json!({"ok": true})),
        Change::Revoke => viewer.revoke().await,
        Change::AddAccount => super::accounts::add(&viewer.accounts_home(), body),
        Change::RemoveAccount => super::accounts::remove(&viewer.accounts_home(), body),
        Change::SetLevel => super::accounts::set_level(&viewer.accounts_home(), body),
        Change::Answer => super::accounts::answer(&viewer.client(), body),
        Change::EndAllowed => super::accounts::end_allowed(&viewer.client(), body),
        Change::SignInStart => viewer.sign_in_start(HoldKind::SignIn, body).await,
        Change::ForgetStart => viewer.sign_in_start(HoldKind::Forget, body).await,
        Change::ResetStart => viewer.sign_in_start(HoldKind::Reset, body).await,
        Change::SignInRenew => viewer.sign_in_renew(lease).await,
        Change::SignInDone => viewer.sign_in_done(lease).await,
        Change::SignInCancel => viewer.sign_in_cancel(lease).await,
        Change::SignInInterrupted => viewer.sign_in_interrupted(body).await,
    };

    mutation_reply(viewer, owner, outcome).await
}

/// The person's Resume of `client`'s desktop. A VM's carries its keeper's
/// capability, which only this service reads.
async fn resumed(viewer: &Viewer, client: &Client) -> Result<Value> {
    let resumed = match client.desktop().kind() {
        atlas_core::desktop::Kind::Vm(vm) => {
            match atlas_client::vm::keeper::resume_capability(&vm.id) {
                Ok(capability) => client.resume_vm(&capability).await,
                Err(error) => Err(error),
            }
        }
        _ => client.hold(false).await,
    };
    // The shared look says how the helper stood before.
    viewer.forget_look();
    resumed
}

/// [`resumed`] of a desktop served other than the one viewed, as a change
/// like any other, as `body` asks.
async fn resume_other(viewer: &Arc<Viewer>, client: &Client, body: &Value) -> Response {
    let Some(_changing) = viewer.changing().await else {
        return refused(503, "The viewer is closing");
    };
    let outcome = resumed(viewer, client).await;
    mutation_reply(viewer, body["lease"].as_str(), outcome).await
}

/// [`read_body`], naming the desktop the request's query names, as the app
/// names it on every request, when its body names none.
async fn read_named(request: Request) -> std::result::Result<Value, Response> {
    let named = named_in_query(request.uri().query()).map(str::to_owned);
    let mut body = read_body(request).await?;
    if let (Some(named), Value::Object(fields)) = (named, &mut body) {
        fields.entry("desktop").or_insert(json!(named));
    }
    Ok(body)
}

/// Read one bounded JSON object with the existing last-member interpretation.
async fn read_body(request: Request) -> std::result::Result<Value, Response> {
    if request.headers().contains_key("transfer-encoding")
        || header(request.headers(), "content-type").and_then(|kind| kind.split(';').next())
            != Some("application/json")
    {
        return Err(refused(400, "Send JSON with Content-Length"));
    }

    let length = header(request.headers(), "content-length")
        .and_then(|given| given.parse::<usize>().ok())
        .filter(|length| (1..=MAX_BODY).contains(length))
        .ok_or_else(|| {
            refused(
                400,
                &format!("Request body must contain 1–{MAX_BODY} bytes"),
            )
        })?;

    let body = tokio::time::timeout(
        Duration::from_secs(5),
        to_bytes(request.into_body(), MAX_BODY),
    )
    .await
    .ok()
    .and_then(std::result::Result::ok)
    .filter(|bytes| bytes.len() == length)
    .ok_or_else(|| refused(400, "Incomplete or oversized body"))?;

    match serde_json::from_slice::<Value>(&body) {
        Ok(value @ Value::Object(_)) => Ok(value),
        _ => Err(refused(400, "Request must be a JSON object")),
    }
}

/// What a change's outcome does to the lease its request named.
enum LeaseAfter {
    Kept,
    Ended,
}

/// Map a mutation's outcome and finish only the lease that request named.
async fn mutation_reply(viewer: &Viewer, owner: Option<&str>, outcome: Result<Value>) -> Response {
    let (status, lease, reply) = match outcome {
        Ok(result) if result["ok"] == true => (200, LeaseAfter::Kept, result),
        Ok(result) => (409, LeaseAfter::Ended, result),
        Err(error) => {
            let (status, lease) = match LeaseRefusal::from(error.code) {
                LeaseRefusal::Unread => (400, LeaseAfter::Kept),
                LeaseRefusal::Busy | LeaseRefusal::Lost => (409, LeaseAfter::Kept),
                LeaseRefusal::Unanswered | LeaseRefusal::Failed => (409, LeaseAfter::Ended),
            };
            (status, lease, json!(error))
        }
    };

    // Only the lease this request named ends; a request without one never
    // ends someone else's. The reply says what went wrong already, and a
    // release that fails keeps its own outcome pending for recovery.
    if let (LeaseAfter::Ended, Some(owner)) = (lease, owner) {
        let _ = viewer.release(Some(owner)).await;
    }

    json_response(status, reply)
}

/// Answer `read`, which the request's `query` may say more of. Only the
/// app (`app`) is shown the screen, or the windows on it, while the person
/// signs the helper in to an account.
async fn answer(viewer: &Arc<Viewer>, read: Read, query: Option<&str>, app: bool) -> Response {
    // A VM's live picture is the person's window alone: neither its frame
    // service nor its frames go to anyone without the app's secret, and
    // nothing is captured or read for them.
    if matches!(read, Read::Pipe | Read::Frame)
        && !app
        && let Some(refused) = app_only(&viewer.client())
    {
        return json_response(403, json!(refused));
    }
    match read {
        // The person's own app alone is shown which account each row acted in.
        Read::Status => json_response(200, viewer.status_for(app).await),
        Read::Activity => match viewer.activity_for(query, app).await {
            Err(error) if error.code == Code::Input => json_response(400, json!(error)),
            outcome => read_reply(outcome),
        },
        Read::Sessions => read_reply(viewer.sessions().await),
        Read::Cleanup => match viewer.cleanup_preview(query).await {
            Err(error) if error.code == Code::Input => json_response(400, json!(error)),
            outcome => read_reply(outcome),
        },
        Read::Screenshots => read_reply(viewer.screenshots().await),
        Read::Screenshot => viewer.screenshot(query).await,
        Read::Asks => json_response(200, super::accounts::asks(&viewer.client())),
        Read::Desktops => json_response(200, viewer.listed()),
        // The frame service of the desktop served now: one still serving
        // the desktop the settings named before is not offered while it is
        // replaced.
        Read::Pipe => match unpoisoned(&viewer.pipe).clone().filter(|descriptor| {
            crate::frame_pipe::owner::Owner::of(&viewer.client())
                .is_ok_and(|owner| owner.serves(descriptor))
        }) {
            Some(descriptor) => json_response(200, descriptor),
            None => json_response(
                404,
                json!({"ok": false, "code": "not-offered", "error": "This viewer runs no frame service"}),
            ),
        },
        Read::Frame if !app => match viewer.shown_frame().await {
            Ok((key, frame)) => frame_reply(key, &frame),
            // Refused for the screen's privacy: the person's control, and
            // their sign-in, are left alone.
            Err(error) => json_response(503, json!(error)),
        },
        Read::Frame => match viewer.frame().await {
            Ok((key, frame)) => frame_reply(key, &frame),
            Err(error) => {
                // Ending control finishes by itself; the answer is not held.
                viewer.release_in_background();
                json_response(503, json!(error))
            }
        },
    }
}

/// Why the live picture of `client`'s desktop is refused to anyone but the
/// app: a VM's is shown only in the person's window. None for Second
/// Login's.
fn app_only(client: &Client) -> Option<Error> {
    crate::frame_pipe::owner::Owner::of(client)
        .is_ok_and(|owner| owner.app_only())
        .then(|| {
            Error::new(
                Code::Permission,
                format!(
                    "{}'s live picture shows only in the Atlas app.",
                    client.selected.name
                ),
            )
        })
}

/// Why the person's own request for `client`'s desktop is refused to anyone
/// but the app: a VM's control, recovery and cleanup are theirs, in the
/// Atlas app alone. None for Second Login's.
fn persons_vm(client: &Client) -> Option<Error> {
    matches!(client.desktop().kind(), atlas_core::desktop::Kind::Vm(_)).then(|| {
        Error::new(
            Code::Permission,
            format!(
                "Only the Atlas app can do this on {}.",
                client.selected.name
            ),
        )
    })
}

/// A read's reply: what it found, or why the helper could not be read.
fn read_reply(outcome: Result<Value>) -> Response {
    match outcome {
        Ok(found) => json_response(200, found),
        Err(error) => json_response(503, json!(error)),
    }
}

/// `frame` as a PNG, with the key control requests name it by, the
/// display's size and the session it shows.
fn frame_reply(key: String, frame: &Frame) -> Response {
    response(
        200,
        "image/png",
        // Served from the shared frame, not copied.
        Body::from(Bytes::from_owner(frame.png.clone())),
        &[
            ("X-Frame-Id", key),
            ("X-Display-Width", frame.epoch.display.width.to_string()),
            ("X-Display-Height", frame.epoch.display.height.to_string()),
            (
                "X-Session-Revision",
                format!(
                    "{}:{}:{}:{}:{}:{}:{}:{}",
                    frame.epoch.uid,
                    frame.epoch.capture_pid,
                    frame.epoch.display.width,
                    frame.epoch.display.height,
                    frame.epoch.display.scale,
                    frame.epoch.security_session_id,
                    frame.epoch.display_id,
                    frame.epoch.input_pid
                ),
            ),
        ],
    )
}

/// What a request for the app's own routes hears from anyone else.
fn not_the_app() -> Error {
    Error::new(Code::Permission, "Only the Atlas app can do this")
}

/// Whether `given` is the app's `secret`, compared in time that doesn't
/// depend on where they differ.
fn same_secret(given: &[u8], secret: &[u8]) -> bool {
    let differs = given
        .iter()
        .zip(secret)
        .fold(0_u8, |differs, (a, b)| differs | (a ^ b));
    given.len() == secret.len() && std::hint::black_box(differs) == 0
}

/// A refusal in `message`'s words, with status `code`.
fn refused(code: u16, message: &str) -> Response {
    json_response(code, json!({"ok": false, "error": message}))
}

/// A reply of `value` as JSON, with status `code`.
pub(super) fn json_response(code: u16, value: Value) -> Response {
    response(code, "application/json", Body::from(value.to_string()), &[])
}

/// A reply of `body` as `mime`, with status `code`, the headers every
/// reply carries (not cached, not shown inside other pages, nothing
/// loaded from elsewhere) and then `headers`.
pub(super) fn response(code: u16, mime: &str, body: Body, headers: &[(&str, String)]) -> Response {
    let mut response = Response::new(body);
    *response.status_mut() =
        StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);

    let fixed = [
        ("Content-Type", mime),
        ("Cache-Control", "no-store"),
        ("Referrer-Policy", "no-referrer"),
        ("X-Content-Type-Options", "nosniff"),
        (
            "Content-Security-Policy",
            concat!(
                "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; ",
                "img-src 'self' blob:; connect-src 'self'; frame-ancestors 'none'; ",
                "base-uri 'none'; form-action 'none'",
            ),
        ),
    ];
    let given = headers.iter().map(|(key, value)| (*key, value.as_str()));

    for (key, value) in fixed.into_iter().chain(given) {
        if let (Ok(key), Ok(value)) = (
            axum::http::HeaderName::try_from(key),
            HeaderValue::from_str(value),
        ) {
            response.headers_mut().insert(key, value);
        }
    }

    response
}
