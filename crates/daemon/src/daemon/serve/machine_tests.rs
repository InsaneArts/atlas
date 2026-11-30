use super::*;
use crate::test_support::{own_session, synthetic};
use atlas_core::{files::Token, session::Console};
use atlas_session::{
    clock::Manual,
    generation::Counted,
    standin::{
        Controlling,
        link::{Conditions, Link},
        station_control,
    },
    station::{Desktop, Dial, Dialing, Peers},
};
use serde_json::json;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    sync::mpsc,
};

/// A guest's change records.
type Kept = Changes<Arc<dyn Vault>>;

/// A guest's records' folder, the vault vouching for them, and its change
/// records.
type Records = (tempfile::TempDir, Arc<dyn Vault>, Arc<Kept>);

/// A guest's change records as pairing leaves them, in a folder of their
/// own, and the vault vouching for them.
fn records() -> Records {
    let folder = tempfile::tempdir().unwrap();
    let vault: Arc<dyn Vault> = Arc::new(crate::machine::vault::Memory::default());
    crate::machine::commitment::create(&vault, crate::machine::changes::STORE).unwrap();
    let changes = Arc::new(Changes::new(folder.path(), vault.clone()));
    (folder, vault, changes)
}

/// Where a guest notes its Screen Recording, in a folder beside its change
/// records, as its records folder holds them: never among them.
fn recording_at(records: &tempfile::TempDir) -> std::path::PathBuf {
    let folder = records.path().join("machine");
    std::fs::create_dir_all(&folder).unwrap();
    folder.join("recording.json")
}

/// A guest's Stop as pairing leaves it, beside its change records.
fn stopping(records: &tempfile::TempDir, vault: &Arc<dyn Vault>) -> Arc<Stop<Arc<dyn Vault>>> {
    crate::machine::commitment::create(vault, crate::machine::stop::STORE).unwrap();
    Arc::new(Stop::new(records.path().join("stop"), vault.clone()))
}

/// A guest's updates as pairing leaves them, beside its change records.
fn updating(
    records: &tempfile::TempDir,
    vault: &Arc<dyn Vault>,
) -> Arc<crate::machine::update::Updates<Arc<dyn Vault>>> {
    crate::machine::commitment::create(vault, crate::machine::update::STORE).unwrap();
    Arc::new(crate::machine::update::Updates::new(
        records.path().join("updates.json"),
        vault.clone(),
    ))
}

/// What a guest's commands run under, its supervisors kept in a folder of
/// their own beside its change records, as pairing leaves them.
fn supervising(records: &tempfile::TempDir, vault: &Arc<dyn Vault>) -> Supervising {
    crate::machine::commitment::create(vault, crate::machine::processes::STORE).unwrap();
    let folder = records.path().join("supervisors");
    let proofs = folder.join("proofs");
    std::fs::create_dir_all(&proofs).unwrap();
    Supervising {
        supervisor: crate::machine::supervise::invocation::Supervisor::of_these_tests(),
        proofs,
        kept: Arc::new(crate::machine::processes::Processes::new(
            folder.join("processes.json"),
            vault.clone(),
        )),
        worker: environment_worker(records.path()),
    }
}

/// A stand-in for the guest's own Atlas as an environment change runs it,
/// in `folder`: it keeps the packet it is handed as `handed` and its words
/// as `words` there, then does what `does` there says, as a shell would.
fn environment_worker(folder: &std::path::Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let worker = folder.join("worker");
    std::fs::write(
        &worker,
        "#!/bin/sh\nhere=$(/usr/bin/dirname \"$0\")\n/bin/cat > \"$here/handed\"\necho \"$@\" > \"$here/words\"\n. \"$here/does\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&worker, std::fs::Permissions::from_mode(0o755)).unwrap();
    worker
}

/// Connections the station makes, as the guest's listener hands them over.
struct Channel(Mutex<mpsc::UnboundedReceiver<Framing>>);

impl Listener for Channel {
    fn accept(&self) -> Accepting<'_> {
        Box::pin(async {
            let connection = self.0.lock().await.recv().await;
            let connection = connection.ok_or(io::ErrorKind::BrokenPipe)?;
            Ok(connection)
        })
    }
}

/// A connection that says at once what it is for, as the guest's listener
/// hands it over.
fn framed(purpose: Purpose, raw: Raw) -> Framing {
    Box::pin(std::future::ready(Ok((purpose, raw))))
}

/// The station dialling lanes across the link, each handed to the guest.
struct Lanes(Arc<Link>, mpsc::UnboundedSender<Framing>);

impl Dial for Lanes {
    fn dial(&self) -> Dialing<'_> {
        let (station, guest, _cut) = self.0.connect();
        let _ = self.1.send(framed(Purpose::Lane, Box::new(guest)));
        Box::pin(async move { Ok(Box::new(station) as Raw) })
    }
}

/// A paired guest serving across a healthy link, and the station's end.
struct Served {
    machine: Arc<Machine>,
    clock: Arc<Manual>,
    link: Arc<Link>,
    station: Arc<Keypair>,
    guest_key: PeerKey,
    desktop: DesktopId,
    connections: mpsc::UnboundedSender<Framing>,
    changes: Arc<Kept>,
    vault: Arc<dyn Vault>,
    records: tempfile::TempDir,
    _serving: tokio::task::JoinHandle<Result<()>>,
}

impl Served {
    async fn start() -> Self {
        Self::on(records()).await
    }

    /// A guest serving with `records`, as a daemon that started finds them.
    async fn on(records: Records) -> Self {
        Self::with_input(records, None).await
    }

    /// A guest serving with `records`, its input service `input` if any.
    async fn with_input(records: Records, input: Option<crate::machine::input::Input>) -> Self {
        Self::with_parts(records, input, true).await
    }

    /// A guest serving with `records`, its input service `input` if any,
    /// and stages if `staging`.
    async fn with_parts(
        records: Records,
        input: Option<crate::machine::input::Input>,
        staging: bool,
    ) -> Self {
        Self::built(records, input, staging, |_| {}).await
    }

    /// A guest serving with `records`, its screen as `seeing` makes it.
    async fn seeing(records: Records, seeing: fn(&mut Daemon)) -> Self {
        Self::built(records, None, true, seeing).await
    }

    /// A guest serving, its apps installed in the folders `applications`.
    async fn looking_in(applications: &[&std::path::Path]) -> Self {
        let applications = applications
            .iter()
            .map(|folder| folder.to_path_buf())
            .collect();
        Self::built(records(), None, true, move |daemon| {
            daemon.applications = applications;
        })
        .await
    }

    /// A guest serving with `records`, its input service `input` if any,
    /// stages if `staging`, and its screen, which may be recorded, and its
    /// Applications folder, as `seeing` makes them.
    async fn built(
        records: Records,
        input: Option<crate::machine::input::Input>,
        staging: bool,
        seeing: impl FnOnce(&mut Daemon),
    ) -> Self {
        let (records, vault, changes) = records;
        let mut daemon = Daemon::new("Aqua".into(), synthetic, || true, own_session);
        daemon.screen.console = Console::Own;
        daemon.screen.recording = || true;
        seeing(&mut daemon);
        let (station, guest) = (Keypair::generate().unwrap(), Keypair::generate().unwrap());
        let desktop = atlas_core::desktop::Desktop::from(atlas_core::user::User { uid: 502 }).id();
        let guest_key = guest.public();
        let clock = Arc::new(Manual::default());
        let paired = Paired {
            keys: guest,
            desktop: desktop.clone(),
            station: station.public(),
            enrolment: Token::new(),
            pairing: Arc::new(crate::machine::pairing::Pairing::new(
                vault.clone(),
                records.path().join("pairing-secret"),
            )),
            generations: Arc::new(Counted::default()),
            changes: changes.clone(),
            stop: stopping(&records, &vault),
            updates: updating(&records, &vault),
            recording: recording_at(&records),
            accessibility: records.path().join("accessibility.json"),
        };
        let machine = Machine::new(
            daemon,
            paired,
            clock.clone(),
            supervising(&records, &vault),
            input,
            staging.then(|| crate::machine::stage::Stages::new(records.path().join("open"))),
            Some(crate::machine::mirror::Mirrors::default()),
        );
        machine.seen_as(crate::daemon::facts::Posture::CLOSED);
        let (connections, accepted) = mpsc::unbounded_channel();
        let serving = tokio::spawn({
            let machine = machine.clone();
            async move { machine.serve(&Channel(Mutex::new(accepted))).await }
        });
        Self {
            machine,
            clock,
            link: Arc::new(Link::new(Conditions::default())),
            station: Arc::new(station),
            guest_key,
            desktop,
            connections,
            changes,
            vault,
            records,
            _serving: serving,
        }
    }

    /// The station's control connection to the guest, in a new generation,
    /// and the station's way to its lanes in it.
    async fn control(&self) -> (Controlling, Desktop) {
        let (controlling, desktop, _connection) = self.control_cut().await;
        (controlling, desktop)
    }

    /// [`Served::control`], and the control connection, to cut.
    async fn control_cut(
        &self,
    ) -> (
        Controlling,
        Desktop,
        atlas_session::standin::link::Connection,
    ) {
        let (station_end, guest_end, connection) = self.link.connect();
        self.connections
            .send(framed(Purpose::Control, Box::new(guest_end)))
            .unwrap();
        let controlling =
            station_control(station_end, &self.station, self.guest_key, &self.desktop)
                .await
                .unwrap();
        let peers = Peers {
            desktop: self.desktop.clone(),
            own: self.station.clone(),
            key: self.guest_key,
        };
        let desktop = Desktop::new(
            peers,
            controlling.generation,
            controlling.outbox.clone(),
            Box::new(Lanes(self.link.clone(), self.connections.clone())),
        );
        (controlling, desktop, connection)
    }

    fn retired(&self) -> Vec<(Generation, Retired)> {
        self.machine.said.retired.lock().unwrap().clone()
    }
}

/// A read answered from what the guest keeps, asking macOS nothing: a
/// hello reads permissions and displays, which a busy Mac can take many
/// seconds to give.
static QUICK_READ: std::sync::LazyLock<Value> =
    std::sync::LazyLock::new(|| json!({"op": "job", "action": "show"}));

/// Send `request` on a lane of `kind`, and read its lines until the lane
/// ends: none when it was refused before any reply.
async fn ask(desktop: &Desktop, kind: LaneKind, request: &Value) -> Vec<Value> {
    let opened = desktop.open(kind).await.unwrap();
    let mut stream = opened.stream;
    let mut line = serde_json::to_vec(request).unwrap();
    line.push(b'\n');
    if stream.write_all(&line).await.is_err() || stream.flush().await.is_err() {
        return Vec::new();
    }
    let mut lines = BufReader::new(stream).lines();
    let mut replies = Vec::new();
    while let Ok(Ok(Some(line))) =
        tokio::time::timeout(Duration::from_secs(10), lines.next_line()).await
    {
        replies.push(serde_json::from_str(&line).unwrap());
    }
    replies
}

#[tokio::test]
async fn a_read_on_a_lane_of_the_live_generation_is_answered() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;

    let replies = ask(&desktop, LaneKind::Read, &QUICK_READ).await;

    assert_eq!(replies.last().unwrap()["ok"], true, "{replies:?}");
}

#[tokio::test]
async fn a_request_that_is_not_what_its_lane_was_opened_for_is_refused_before_it_runs() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let marker = tempfile::tempdir().unwrap();
    let touched = marker.path().join("ran");
    let run = |change: &Token| json!({"op": "run", "argv": ["/usr/bin/touch", touched], "change": change});
    let (change, other) = (Token::new(), Token::new());

    for (kind, request) in [
        (LaneKind::Read, run(&change)),
        (LaneKind::Change { change: other }, run(&change)),
        (LaneKind::Read, json!({"op": "screenshot"})),
        (
            LaneKind::Read,
            json!({"op": "read", "path": "notes", "offset": 0, "length": 1,
                "maxSize": 1, "session": {"securitySessionId": 42, "displayId": 7}}),
        ),
        (LaneKind::Picture, json!({"op": "hello"})),
        (
            LaneKind::Read,
            json!({"op": "frame", "maxDimension": 320,
                "session": {"securitySessionId": 42, "displayId": 7}}),
        ),
        (
            LaneKind::Change {
                change: change.clone(),
            },
            json!({"op": "hello"}),
        ),
    ] {
        let replies = ask(&desktop, kind, &request).await;
        assert_eq!(replies.len(), 1, "{request}");
        assert_eq!(replies[0]["code"], "bad-request", "{request}");
    }
    assert!(!touched.exists(), "nothing ran");
}

#[tokio::test]
async fn a_change_on_the_lane_of_that_change_runs() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    let request = json!({"op": "run", "argv": ["/bin/echo", "hi"], "change": change});

    let replies = ask(&desktop, LaneKind::Change { change }, &request).await;

    assert_eq!(replies.last().unwrap()["ok"], true, "{replies:?}");
}

#[tokio::test]
async fn a_guest_open_to_more_than_atlas_holds_agents_lanes_and_still_answers_reads() {
    let served = Served::start().await;
    served.machine.seen_as(crate::daemon::facts::Posture {
        remote_login: Some(true),
        admin: Some(false),
    });
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    let request = json!({"op": "run", "argv": ["/bin/echo", "hi"], "change": change});

    let held = ask(&desktop, LaneKind::Change { change }, &request).await;
    let read = ask(&desktop, LaneKind::Read, &QUICK_READ).await;

    assert!(held.is_empty(), "{held:?}");
    assert_eq!(read.last().unwrap()["ok"], true, "{read:?}");
}

#[tokio::test]
async fn a_newer_control_connection_retires_the_generation_before_it_and_refuses_its_lanes() {
    let served = Served::start().await;
    let (_first, old) = served.control().await;
    let (_second, new) = served.control().await;

    assert_eq!(served.retired(), [(Generation(1), Retired::Replaced)]);
    assert!(
        ask(&old, LaneKind::Read, &json!({"op": "hello"}))
            .await
            .is_empty()
    );
    let replies = ask(&new, LaneKind::Read, &QUICK_READ).await;
    assert_eq!(replies.last().unwrap()["ok"], true);
}

#[tokio::test]
async fn a_cancel_over_control_ends_a_running_command_with_its_lane_still_open() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let change = Token::new();
    let opened = desktop
        .open(LaneKind::Change {
            change: change.clone(),
        })
        .await
        .unwrap();
    let mut stream = opened.stream;
    let request = json!({"op": "run", "argv": ["/bin/sleep", "30"], "timeoutMs": 60000,
        "change": change});
    stream
        .write_all(format!("{request}\n").as_bytes())
        .await
        .unwrap();
    stream.flush().await.unwrap();
    let mut lines = BufReader::new(stream).lines();
    let started: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    let group = nix::unistd::Pid::from_raw(started["pid"].as_i64().unwrap() as i32);

    controlling
        .outbox
        .say(atlas_session::control::Said::Cancel { lane: opened.lane })
        .unwrap();

    tokio::time::timeout(Duration::from_secs(10), async {
        while nix::sys::signal::killpg(group, None).is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the command was ended");
}

#[tokio::test]
async fn the_watchdog_retires_a_generation_whose_lease_lapsed_with_nothing_else_happening() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    // A silent partition: the connection stays open, nothing crosses, and
    // nothing is asked.
    served.link.set(Conditions {
        partitioned: true,
        ..Conditions::default()
    });
    served.clock.advance(atlas_session::authority::LEASE * 2);

    tokio::time::timeout(Duration::from_secs(5), async {
        while served.retired().is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the generation retired");
    assert_eq!(served.retired(), [(Generation(1), Retired::Lapsed)]);
    served.link.set(Conditions::default());
    assert!(
        ask(&desktop, LaneKind::Read, &json!({"op": "hello"}))
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn a_change_whose_lane_was_cancelled_after_admission_never_runs() {
    let served = Served::start().await;
    let (_controlling, _desktop) = served.control().await;
    let (authority, lanes) = {
        let live = served.machine.live.lock().await;
        let live = live.as_ref().unwrap();
        (live.authority.clone(), live.lanes.clone())
    };
    let asker = Asker {
        controller: true,
        host: None,
        gate: Some(Gate {
            authority,
            lanes: lanes.clone(),
            lane: LaneId(9),
            halted: tokio::sync::watch::Sender::new(super::super::Halt::default()).subscribe(),
            stops: 0,
            held: true,
            person: None,
        }),
    };
    assert!(asker.refused_now().is_none());

    lanes.cancel(LaneId(9));

    assert_eq!(asker.refused_now().unwrap()["code"], "cancelled");
}

#[tokio::test]
async fn a_machine_desktop_refuses_every_change_but_a_command_for_now() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();

    let replies = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &json!({"op": "sound", "muted": true, "change": change}),
    )
    .await;

    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0]["code"], "platform", "{replies:?}");
}

#[tokio::test]
async fn a_lapsed_generation_stays_silent_once_its_partition_heals() {
    let served = Served::start().await;
    let (controlling, _desktop) = served.control().await;
    served.link.set(Conditions {
        partitioned: true,
        ..Conditions::default()
    });
    served.clock.advance(atlas_session::authority::LEASE * 2);
    tokio::time::timeout(Duration::from_secs(5), async {
        while served.retired().is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();

    served.link.set(Conditions::default());

    // The guest closed its side: the station's reading ends, never heard
    // from again in that generation.
    tokio::time::timeout(Duration::from_secs(5), controlling.reading)
        .await
        .expect("control was closed")
        .ok();
    assert_eq!(
        controlling
            .heard
            .again
            .load(std::sync::atomic::Ordering::SeqCst),
        0
    );
}

#[tokio::test]
async fn lanes_over_the_bound_are_closed_before_any_handshake() {
    let served = Served::start().await;
    // Lanes that never begin their handshake fill the room.
    let mut held = Vec::new();
    for _ in 0..LANES {
        let (station, guest, cut) = served.link.connect();
        served
            .connections
            .send(framed(Purpose::Lane, Box::new(guest)))
            .unwrap();
        held.push((station, cut));
    }
    let (mut over, guest, _cut) = served.link.connect();
    served
        .connections
        .send(framed(Purpose::Lane, Box::new(guest)))
        .unwrap();

    let mut byte = [0; 1];
    let read = tokio::time::timeout(Duration::from_secs(5), over.read(&mut byte))
        .await
        .expect("closed at once");
    assert_eq!(read.unwrap(), 0);
}

/// Set in the guest process the test below starts: its socket and its
/// station's key. The guest makes its own key and says only its public
/// half, beside the socket, once it listens there.
const GUEST: &str = "ATLAS_TEST_MACHINE_GUEST";

/// The guest's own listener on a Unix socket, as a stand-in for its vsock
/// port: each connection names what it is for in its first byte.
fn socket_listener(path: &std::path::Path) -> super::listen::Guest {
    let listening = std::os::unix::net::UnixListener::bind(path).unwrap();
    listening.set_nonblocking(true).unwrap();
    super::listen::Guest::of(std::os::fd::OwnedFd::from(listening)).unwrap()
}

/// Reach the guest's socket at `path` for `purpose`.
async fn reach(path: &std::path::Path, purpose: Purpose) -> tokio::net::UnixStream {
    let mut stream = tokio::net::UnixStream::connect(path).await.unwrap();
    stream.write_all(&[purpose.byte()]).await.unwrap();
    stream
}

/// The station dialling lanes to the guest's socket.
struct SocketLanes(std::path::PathBuf);

impl Dial for SocketLanes {
    fn dial(&self) -> Dialing<'_> {
        Box::pin(async move {
            let mut stream = tokio::net::UnixStream::connect(&self.0).await?;
            stream.write_all(&[Purpose::Lane.byte()]).await?;
            Ok(Box::new(stream) as Raw)
        })
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Serve as the guest, in this process, until the parent ends it.
async fn be_the_guest(spec: &str) {
    let (_records, _vault, changes) = records();
    let [socket, station] = spec.split(' ').collect::<Vec<_>>()[..] else {
        panic!("not a guest's spec: {spec}");
    };
    Console::Own.keep().unwrap();
    let keys = Keypair::generate().unwrap();
    let said = hex(keys.public().as_bytes());
    let mut daemon = Daemon::new("Aqua".into(), synthetic, || true, own_session);
    daemon.screen.console = Console::Own;
    daemon.proof_starter = crate::daemon::proof::Starter::TheseTests;
    let paired = Paired {
        keys,
        desktop: atlas_core::desktop::Desktop::from(atlas_core::user::User { uid: 502 }).id(),
        station: PeerKey::from_hex(station).unwrap(),
        enrolment: Token::new(),
        pairing: Arc::new(crate::machine::pairing::Pairing::new(
            _vault.clone(),
            _records.path().join("pairing-secret"),
        )),
        generations: Arc::new(Counted::default()),
        stop: stopping(&_records, &_vault),
        updates: updating(&_records, &_vault),
        recording: recording_at(&_records),
        accessibility: _records.path().join("accessibility.json"),
        changes,
    };
    let listener = socket_listener(std::path::Path::new(socket));
    // Said once it listens, whole: the parent connects only after.
    let public = std::path::Path::new(socket).with_extension("pub");
    let writing = public.with_extension("pub.new");
    std::fs::write(&writing, said).unwrap();
    std::fs::rename(writing, public).unwrap();
    // Its input service, a child of its own, as a guest's daemon keeps one.
    let input_folder = _records.path().join("input");
    std::fs::create_dir_all(&input_folder).unwrap();
    let input = crate::machine::input::Input::start(
        crate::machine::input::Starter::of_these_tests(&input_folder),
        input_folder,
    );
    let machine = Machine::new(
        daemon,
        paired,
        Arc::new(atlas_session::clock::Continuous),
        supervising(&_records, &_vault),
        Some(input),
        None,
        None,
    );
    machine.seen_as(crate::daemon::facts::Posture::CLOSED);
    let _ = machine.serve(&listener).await;
}

/// A guest in a process of its own, the test binary again, and the
/// station's control of it and way to its lanes.
struct Guest {
    child: tokio::process::Child,
    desktop: Desktop,
    /// The key it said it made, which the station pinned.
    key: PeerKey,
    _controlling: Controlling,
    _folder: Option<tempfile::TempDir>,
}

/// Start the guest as the test named `test`, which must serve as the guest
/// when [`GUEST`] is set, and take control of it.
async fn guest(test: &str) -> Guest {
    let folder = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
    let station = Arc::new(Keypair::generate().unwrap());
    let program = std::env::current_exe().unwrap();
    let mut guest = guest_at(test, folder.path(), &program, station).await;
    guest._folder = Some(folder);
    guest
}

/// Start the guest as the test named `test` from `program`, listening in
/// `folder`, paired with the station `station`, and take control of it.
async fn guest_at(
    test: &str,
    folder: &std::path::Path,
    program: &std::path::Path,
    station: Arc<Keypair>,
) -> Guest {
    let socket = folder.join("guest.sock");
    // What a guest that ended left there.
    let _ = std::fs::remove_file(&socket);
    let _ = std::fs::remove_file(socket.with_extension("pub"));
    let spec = format!("{} {}", socket.display(), hex(station.public().as_bytes()));
    let mut command = tokio::process::Command::new(program);
    command
        .args(["--exact", test, "--test-threads=1"])
        .env(GUEST, spec)
        .kill_on_drop(true);
    let child = atlas_core::spawn::spawn_async(&mut command).unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        while !socket.with_extension("pub").exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the guest listens");
    let guest =
        PeerKey::from_hex(&std::fs::read_to_string(socket.with_extension("pub")).unwrap()).unwrap();
    let desktop = atlas_core::desktop::Desktop::from(atlas_core::user::User { uid: 502 }).id();
    let controlling = station_control(
        reach(&socket, Purpose::Control).await,
        &station,
        guest,
        &desktop,
    )
    .await
    .unwrap();
    let peers = Peers {
        desktop,
        own: station,
        key: guest,
    };
    let lanes = Desktop::new(
        peers,
        controlling.generation,
        controlling.outbox.clone(),
        Box::new(SocketLanes(socket.clone())),
    );
    Guest {
        child,
        desktop: lanes,
        key: guest,
        _controlling: controlling,
        _folder: None,
    }
}

#[tokio::test]
async fn a_guest_in_a_process_of_its_own_serves_its_station_and_is_not_the_hidden_login() {
    if let Ok(spec) = std::env::var(GUEST) {
        return be_the_guest(&spec).await;
    }
    let mut guest = guest(
        "daemon::serve::machine::tests::a_guest_in_a_process_of_its_own_serves_its_station_and_is_not_the_hidden_login",
    )
    .await;
    let child_pid = guest.child.id().unwrap();

    // A guest still starting under load may take a few tries to answer.
    let mut replies = Vec::new();
    for _ in 0..3 {
        replies = ask(&guest.desktop, LaneKind::Read, &json!({"op": "hello"})).await;
        if !replies.is_empty() {
            break;
        }
    }
    let hello = replies.last().unwrap().clone();
    guest.child.kill().await.unwrap();

    assert_eq!(hello["ok"], true, "{hello}");
    assert_eq!(
        hello["daemon"]["pid"].as_u64(),
        Some(u64::from(child_pid)),
        "{hello}"
    );
    // As a guest account of its own would answer: this test runs as the
    // person, whom no proof takes for a helper. Its screen is as the child
    // saw it.
    let mut answered = hello.clone();
    answered["user"]["uid"] = json!(502);
    let hidden = atlas_core::session::require_hidden(&answered, 502).unwrap_err();
    assert_eq!(hidden.code, Code::OnConsole, "{}", hidden.error);
}

/// The last reply to `request` on a lane of `kind`, asked again while the
/// guest says nothing whole or `taken` refuses what it says: a guest and its
/// input service still starting under load take a while to answer.
async fn answered_by(
    desktop: &Desktop,
    kind: LaneKind,
    request: &Value,
    taken: impl Fn(&Value) -> bool,
) -> Value {
    let mut last = Value::Null;
    for _ in 0..100 {
        if let Some(reply) = ask(desktop, kind.clone(), request).await.pop() {
            if taken(&reply) {
                return reply;
            }
            last = reply;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    panic!("never answered {request}: {last}");
}

/// What the guest says of itself, its input service's own hello and its
/// proof for `challenge`, as one status, each read on a lane of its own.
async fn status_of(guest: &Guest, challenge: &str) -> Value {
    let mut hello = answered_by(
        &guest.desktop,
        LaneKind::Read,
        &json!({"op": "hello"}),
        |hello| hello["ok"] == true,
    )
    .await;
    let input = answered_by(
        &guest.desktop,
        LaneKind::Input { change: None },
        &json!({"op": "hello"}),
        |hello| hello["ready"] == true,
    )
    .await;
    let proof = answered_by(
        &guest.desktop,
        LaneKind::Read,
        &json!({"op": "session-proof", "challenge": challenge}),
        |proof| proof["ok"] == true,
    )
    .await;
    assert_eq!(proof["challenge"], challenge, "{proof}");
    hello["inputService"] = input;
    hello["sessionProof"] = proof["proof"].clone();
    hello
}

/// The session `status` proves of the guest `key` paired with `station`
/// as this account, nothing else held against it.
fn proved_as(
    status: &Value,
    key: PeerKey,
    station: &Keypair,
) -> atlas_core::session::MachineSession {
    let paired = atlas_core::session::paired::Paired {
        station: station.public().fingerprint(),
        guest: key,
        uid: nix::unistd::getuid().as_raw(),
        boot: "the boot it paired in".to_owned(),
        change: Token::new(),
    };
    let expect = atlas_core::session::MachineExpect {
        paired: &paired,
        peer: key,
        station: station.public(),
        eligible: true,
        hands_off: Some(true),
    };
    atlas_core::session::Observation::decode(status)
        .require_machine(&expect)
        .unwrap_or_else(|refused| panic!("{}: {status}", refused.error))
}

/// Whether a read on `desktop`, a generation's way to its lanes, is refused
/// before anything is answered.
async fn refused_read(desktop: &Desktop) -> bool {
    let Ok(opened) = desktop.open(LaneKind::Read).await else {
        return true;
    };
    let mut stream = opened.stream;
    let mut line = serde_json::to_vec(&json!({"op": "hello"})).unwrap();
    line.push(b'\n');
    if stream.write_all(&line).await.is_err() || stream.flush().await.is_err() {
        return true;
    }
    let mut lines = BufReader::new(stream).lines();
    !matches!(
        tokio::time::timeout(Duration::from_secs(10), lines.next_line()).await,
        Ok(Ok(Some(_)))
    )
}

#[tokio::test]
async fn a_guest_in_a_process_of_its_own_is_proved_as_paired_and_afresh_once_started_again() {
    if let Ok(spec) = std::env::var(GUEST) {
        return be_the_guest(&spec).await;
    }
    let _turn = crate::machine::input::tests::ONE_AT_A_TIME.lock().await;
    let test = "daemon::serve::machine::tests::a_guest_in_a_process_of_its_own_is_proved_as_paired_and_afresh_once_started_again";
    let folder = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
    let station = Arc::new(Keypair::generate().unwrap());
    let program = std::env::current_exe().unwrap();
    let mut first = guest_at(test, folder.path(), &program, station.clone()).await;
    let child = first.child.id().unwrap();

    let status = status_of(&first, "first-proof").await;
    let session = proved_as(&status, first.key, &station);

    assert_eq!(
        session.epoch.capture_pid, child,
        "the capture is the child's"
    );
    assert_eq!(
        status["sessionProof"]["parentPID"].as_u64(),
        Some(u64::from(child)),
        "the proof's parent is the child"
    );
    assert_eq!(
        status["inputService"]["pid"].as_u64(),
        Some(u64::from(session.epoch.input_pid)),
        "the input epoch is the service's own"
    );
    assert_ne!(session.epoch.input_pid, child);
    assert!(
        session.input,
        "its input is the very build it started: {status}"
    );
    assert_eq!(
        status["daemon"]["build"], status["inputService"]["build"],
        "{status}"
    );
    let again = status_of(&first, "second-proof").await;
    assert_eq!(proved_as(&again, first.key, &station).epoch, session.epoch);

    first.child.kill().await.unwrap();
    let second = guest_at(test, folder.path(), &program, station.clone()).await;
    let restarted = status_of(&second, "third-proof").await;
    let renewed = proved_as(&restarted, second.key, &station);

    assert_ne!(
        renewed.epoch, session.epoch,
        "another process, another epoch"
    );
    assert_ne!(renewed.epoch.capture_pid, child);
    assert!(
        refused_read(&first.desktop).await,
        "a read of the generation before is refused"
    );
    drop(second);
}

#[tokio::test]
async fn a_guests_build_is_the_executable_it_started_from_whatever_replaces_that_file() {
    if let Ok(spec) = std::env::var(GUEST) {
        return be_the_guest(&spec).await;
    }
    let test = "daemon::serve::machine::tests::a_guests_build_is_the_executable_it_started_from_whatever_replaces_that_file";
    let folder = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
    let program = folder.path().join("atlas");
    std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
    let started = atlas_core::digest::sha256(&std::fs::File::open(&program).unwrap());
    let station = Arc::new(Keypair::generate().unwrap());
    let mut guest = guest_at(test, folder.path(), &program, station).await;
    let asking = json!({"op": "hello"});
    let hello = || {
        answered_by(&guest.desktop, LaneKind::Read, &asking, |hello| {
            hello["ok"] == true
        })
    };
    let before = hello().await;

    let replacement = folder.path().join("atlas.new");
    std::fs::write(&replacement, b"another build").unwrap();
    std::fs::rename(&replacement, &program).unwrap();
    let after = hello().await;
    guest.child.kill().await.unwrap();

    assert!(started.is_some());
    assert_eq!(before["daemon"]["build"].as_str(), started.as_deref());
    assert_eq!(after["daemon"]["build"], before["daemon"]["build"]);
    assert_ne!(
        after["daemon"]["build"].as_str(),
        atlas_core::digest::sha256(&std::fs::File::open(&program).unwrap()).as_deref()
    );
}

/// `reply` as a command's kept one is without what it printed: the reply
/// that was sent as its final line.
fn without_printed(reply: &Value) -> Value {
    let mut reply = reply.clone();
    if let Some(row) = reply.as_object_mut() {
        row.remove("events");
        row.remove("truncated");
    }
    reply
}

/// A command that adds a line to `file` each time it runs.
fn appending(file: &std::path::Path, change: &Token) -> Value {
    json!({"op": "run", "argv": ["/bin/sh", "-c", format!("echo ran >> '{}'", file.display())],
        "change": change})
}

#[tokio::test]
async fn a_change_asked_for_twice_runs_once_and_is_answered_from_what_it_came_to() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("runs");
    let change = Token::new();
    let lane = || LaneKind::Change {
        change: change.clone(),
    };

    let first = ask(&desktop, lane(), &appending(&file, &change)).await;
    let again = ask(&desktop, lane(), &appending(&file, &change)).await;

    assert_eq!(first.last().unwrap()["ok"], true, "{first:?}");
    assert_eq!(again.len(), 1, "{again:?}");
    assert_eq!(without_printed(&again[0]), *first.last().unwrap());
    assert_eq!(again[0]["truncated"], false);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "ran\n");
    assert!(matches!(
        served.changes.of(&change).unwrap(),
        Some(crate::machine::changes::State::Done { .. })
    ));
}

#[tokio::test]
async fn what_a_change_came_to_is_answered_by_a_daemon_that_started_since() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let folder = tempfile::tempdir().unwrap();
    let change = Token::new();
    // Its reply lost on the way: the station never read it.
    let ran = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &appending(&folder.path().join("runs"), &change),
    )
    .await;
    let Served { records, vault, .. } = served;

    // A daemon that started since, with nothing in its memory.
    let changes = Arc::new(Changes::new(records.path(), vault.clone()));
    let restarted = Served::on((records, vault, changes)).await;
    let (_controlling, desktop) = restarted.control().await;
    let asked = ask(
        &desktop,
        LaneKind::Read,
        &json!({"op": "outcome", "change": change}),
    )
    .await;

    assert_eq!(
        atlas_core::outcomes::Outcome::remembered(&asked[0])
            .as_ref()
            .map(without_printed),
        Some(ran.last().unwrap().clone()),
        "{asked:?}"
    );
}

/// What `reply`'s output events say, decoded.
fn printed(reply: &Value) -> Vec<u8> {
    atlas_core::transport::run_output(reply, 1 << 20).unwrap()
}

#[tokio::test]
async fn a_commands_supervisor_is_kept_naming_its_change_before_its_program_starts() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    let kept = served.records.path().join("supervisors/processes.json");
    let request = json!({"op": "run", "argv": ["/bin/cat", kept], "change": change});

    let replies = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &request,
    )
    .await;

    let mut said = json!({"ok": true});
    said["events"] = json!(replies[..replies.len() - 1]);
    let record: Value = serde_json::from_slice(&printed(&said)).unwrap();
    let supervisors = record["work"].as_array().unwrap();
    assert!(
        supervisors
            .iter()
            .any(|supervised| supervised["change"] == json!(change)),
        "{record}"
    );
    assert_eq!(replies.last().unwrap()["exitCode"], 0, "{replies:?}");
}

#[tokio::test]
async fn what_a_command_printed_is_kept_with_what_it_came_to_and_cut_past_its_bound() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let (small, large) = (Token::new(), Token::new());
    let bound = crate::machine::changes::OUTPUT;

    ask(
        &desktop,
        LaneKind::Change {
            change: small.clone(),
        },
        &json!({"op": "run", "argv": ["/usr/bin/printf", "hi"], "change": small}),
    )
    .await;
    ask(
        &desktop,
        LaneKind::Change {
            change: large.clone(),
        },
        &json!({"op": "run", "argv": ["/usr/bin/head", "-c", (bound + 1000).to_string(),
            "/dev/zero"], "change": large}),
    )
    .await;

    let kept = |change: &Token| match served.changes.of(change).unwrap() {
        Some(crate::machine::changes::State::Done { reply }) => reply,
        other => panic!("{other:?}"),
    };
    let small = kept(&small);
    assert_eq!(printed(&small), b"hi");
    assert_eq!(small["truncated"], false);
    assert!(
        small["events"][0]["pid"]
            .as_i64()
            .is_some_and(|pid| pid > 1),
        "{small}"
    );
    let large = kept(&large);
    assert_eq!(printed(&large).len(), bound);
    assert_eq!(large["truncated"], true);
    assert_eq!(large["exitCode"], 0);
}

#[tokio::test]
async fn a_change_asked_again_when_its_records_cannot_be_trusted_is_uncertain() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let folder = tempfile::tempdir().unwrap();
    let change = Token::new();
    let request = appending(&folder.path().join("runs"), &change);
    let lane = || LaneKind::Change {
        change: change.clone(),
    };
    ask(&desktop, lane(), &request).await;
    // The records gone, as a guest command could make them.
    std::fs::remove_file(served.records.path().join("manifest.json")).unwrap();
    let Served { records, vault, .. } = served;
    let changes = Arc::new(Changes::new(records.path(), vault.clone()));
    let restarted = Served::on((records, vault, changes)).await;
    let (_controlling, desktop) = restarted.control().await;

    let replies = ask(&desktop, lane(), &request).await;

    assert_eq!(replies[0]["uncertain"], true, "{replies:?}");
}

#[tokio::test]
async fn a_change_whose_outcome_is_unknown_is_never_run_again() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("runs");
    let change = Token::new();
    let request = appending(&file, &change);
    // Asked before by a daemon that died before it said what it came to.
    served.changes.ask(&change, "run", &request).unwrap();

    let replies = ask(&desktop, LaneKind::Change { change }, &request).await;

    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0]["code"], "uncertain", "{replies:?}");
    assert_eq!(replies[0]["uncertain"], true);
    assert!(!file.exists(), "it did not run");
}

#[tokio::test]
async fn a_change_refused_at_admission_is_kept_as_refused_and_can_be_asked_for() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    // Pinned to a session that is not this one.
    let request = json!({"op": "run", "argv": ["/usr/bin/true"], "change": change,
        "session": {"securitySessionId": 1, "displayId": 1}});

    let refused = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &request,
    )
    .await;
    let asked = ask(
        &desktop,
        LaneKind::Read,
        &json!({"op": "outcome", "change": change}),
    )
    .await;

    assert_eq!(refused[0]["ok"], false, "{refused:?}");
    assert_eq!(asked[0]["outcome"], "done", "{asked:?}");
    assert_eq!(asked[0]["reply"], refused[0]);
}

#[tokio::test]
async fn a_change_that_is_not_a_request_leaves_no_intent_behind() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();

    let replies = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &json!({"op": "run", "argv": "not a list", "change": change}),
    )
    .await;

    assert_eq!(replies[0]["code"], "bad-request", "{replies:?}");
    assert_eq!(served.changes.of(&change).unwrap(), None);
}

#[tokio::test]
async fn a_change_whose_reply_was_lost_is_still_answered_after_the_memory_moved_on() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let folder = tempfile::tempdir().unwrap();
    let change = Token::new();
    // Its reply is lost: the station hangs up once the request is sent.
    let opened = desktop
        .open(LaneKind::Change {
            change: change.clone(),
        })
        .await
        .unwrap();
    let mut stream = opened.stream;
    let request = appending(&folder.path().join("runs"), &change);
    stream
        .write_all(format!("{request}\n").as_bytes())
        .await
        .unwrap();
    stream.flush().await.unwrap();
    drop(stream);
    let kept = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(crate::machine::changes::State::Done { reply }) =
                served.changes.of(&change).unwrap()
            {
                return reply;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("what it came to was kept");
    // More changes since than the daemon's memory holds.
    for _ in 0..260 {
        let other = Token::new();
        let refused = json!({"op": "run", "argv": ["/usr/bin/true"], "change": other,
            "session": {"securitySessionId": 1, "displayId": 1}});
        ask(&desktop, LaneKind::Change { change: other }, &refused).await;
    }

    let asked = ask(
        &desktop,
        LaneKind::Read,
        &json!({"op": "outcome", "change": change}),
    )
    .await;

    assert_eq!(
        atlas_core::outcomes::Outcome::remembered(&asked[0]),
        Some(kept),
        "{asked:?}"
    );
}

#[tokio::test]
async fn a_done_change_is_named_at_every_hello_until_the_station_settles_it() {
    let served = Served::start().await;
    let (_first, desktop) = served.control().await;
    let folder = tempfile::tempdir().unwrap();
    let change = Token::new();
    ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &appending(&folder.path().join("runs"), &change),
    )
    .await;

    // A settlement lost with its connection: the next hello names it again.
    let (second, _desktop) = served.control().await;
    assert_eq!(second.unsettled, std::slice::from_ref(&change));
    let settling = atlas_session::control::settling(&second.unsettled, |_| false);
    second
        .outbox
        .say(atlas_session::control::Said::Settled { changes: settling })
        .unwrap();

    tokio::time::timeout(Duration::from_secs(5), async {
        while served.changes.of(&change).unwrap().is_some() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("forgotten once settled");
    let (third, _desktop) = served.control().await;
    assert!(third.unsettled.is_empty());
}

#[tokio::test]
async fn a_guest_whose_owner_went_ends_its_control_though_heartbeats_keep_coming() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let (link, machine) = (served.link.clone(), Arc::downgrade(&served.machine));

    // Everything of the guest goes, the way this test reaches it too. The
    // link and the station's control stay, its heartbeats still coming.
    drop(desktop);
    drop(served);

    tokio::time::timeout(Duration::from_secs(5), async {
        while machine.upgrade().is_some() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the guest went");
    tokio::time::timeout(Duration::from_secs(5), controlling.reading)
        .await
        .expect("its control ended")
        .ok();
    drop(link);
}

/// Wait until `served` keeps agents stopped as `kept`.
async fn kept_as(served: &Served, kept: crate::machine::stop::Kept) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while served.machine.paired.stop.kept().ok() != Some(kept.clone()) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the Stop as it should be");
}

#[tokio::test]
async fn a_stop_ends_a_running_command_and_refuses_every_change_until_resumed() {
    use crate::machine::stop::{Kept, Why};
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let change = Token::new();
    let opened = desktop
        .open(LaneKind::Change {
            change: change.clone(),
        })
        .await
        .unwrap();
    let mut stream = opened.stream;
    let request = json!({"op": "run", "argv": ["/bin/sleep", "30"], "timeoutMs": 60000,
        "change": change});
    stream
        .write_all(format!("{request}\n").as_bytes())
        .await
        .unwrap();
    stream.flush().await.unwrap();
    let mut lines = BufReader::new(stream).lines();
    let started: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    let group = nix::unistd::Pid::from_raw(started["pid"].as_i64().unwrap() as i32);

    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();

    let ended: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(ended["code"], "stopped", "{ended}");
    assert!(nix::sys::signal::killpg(group, None).is_err());
    kept_as(&served, Kept::Stopped { why: Why::Person }).await;
    let other = Token::new();
    let refused = ask(
        &desktop,
        LaneKind::Change {
            change: other.clone(),
        },
        &json!({"op": "run", "argv": ["/usr/bin/true"], "change": other}),
    )
    .await;
    assert_eq!(refused[0]["code"], "stopped", "{refused:?}");

    controlling
        .outbox
        .say(atlas_session::control::Said::Resume)
        .unwrap();
    kept_as(&served, Kept::Clear).await;
    let again = Token::new();
    let ran = ask(
        &desktop,
        LaneKind::Change {
            change: again.clone(),
        },
        &json!({"op": "run", "argv": ["/usr/bin/true"], "change": again}),
    )
    .await;
    assert_eq!(ran.last().unwrap()["ok"], true, "{ran:?}");
}

#[tokio::test]
async fn a_generation_that_lapsed_leaves_agents_stopped_on_the_guests_disk() {
    use crate::machine::stop::{Kept, Why};
    let served = Served::start().await;
    let (_controlling, _desktop) = served.control().await;
    served.link.set(Conditions {
        partitioned: true,
        ..Conditions::default()
    });

    served.clock.advance(atlas_session::authority::LEASE * 2);

    kept_as(&served, Kept::Stopped { why: Why::Lapsed }).await;
}

#[tokio::test]
async fn a_guest_restarted_with_a_saved_stop_takes_no_change_until_resumed() {
    use crate::machine::stop::Why;
    let served = Served::start().await;
    served.machine.paired.stop.stop(Why::Person).unwrap();
    let Served { records, vault, .. } = served;
    let changes = Arc::new(Changes::new(records.path(), vault.clone()));
    let restarted = Served::on((records, vault, changes)).await;
    let (_controlling, desktop) = restarted.control().await;
    let change = Token::new();

    let refused = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &json!({"op": "run", "argv": ["/usr/bin/true"], "change": change}),
    )
    .await;

    assert_eq!(refused[0]["code"], "stopped", "{refused:?}");
}

#[tokio::test]
async fn a_newer_generation_taking_the_place_of_one_is_no_stop() {
    let served = Served::start().await;
    let (_first, _old) = served.control().await;

    let (_second, _new) = served.control().await;

    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        served.machine.paired.stop.kept().unwrap(),
        crate::machine::stop::Kept::Clear
    );
}

/// Start `/bin/sleep 30` on a change lane of `desktop`: the lines its
/// reply comes in, and its process group.
async fn sleeping(
    desktop: &Desktop,
) -> (
    tokio::io::Lines<BufReader<atlas_session::secure::Secure<Raw>>>,
    nix::unistd::Pid,
) {
    let change = Token::new();
    let opened = desktop
        .open(LaneKind::Change {
            change: change.clone(),
        })
        .await
        .unwrap();
    let mut stream = opened.stream;
    let request = json!({"op": "run", "argv": ["/bin/sleep", "30"], "timeoutMs": 60000,
        "change": change});
    stream
        .write_all(format!("{request}\n").as_bytes())
        .await
        .unwrap();
    stream.flush().await.unwrap();
    let mut lines = BufReader::new(stream).lines();
    let started: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    let group = nix::unistd::Pid::from_raw(started["pid"].as_i64().unwrap() as i32);
    (lines, group)
}

/// Whether a new change on `desktop` is refused as stopped.
async fn refused_as_stopped(desktop: &Desktop) -> bool {
    let change = Token::new();
    let replies = ask(
        desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &json!({"op": "run", "argv": ["/usr/bin/true"], "change": change}),
    )
    .await;
    replies
        .first()
        .is_some_and(|reply| reply["code"] == "stopped")
}

#[tokio::test]
async fn a_command_admitted_before_a_stop_ends_though_a_resume_follows_at_once() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let (mut lines, group) = sleeping(&desktop).await;

    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    controlling
        .outbox
        .say(atlas_session::control::Said::Resume)
        .unwrap();

    let ended: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(ended["code"], "stopped", "{ended}");
    assert!(nix::sys::signal::killpg(group, None).is_err());
}

#[tokio::test]
async fn a_resume_from_a_generation_that_retired_lifts_nothing() {
    let served = Served::start().await;
    let (old, _old_desktop) = served.control().await;
    old.outbox.say(atlas_session::control::Said::Stop).unwrap();
    kept_as(
        &served,
        crate::machine::stop::Kept::Stopped {
            why: crate::machine::stop::Why::Person,
        },
    )
    .await;
    let (_new, desktop) = served.control().await;

    old.outbox
        .say(atlas_session::control::Said::Resume)
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert!(matches!(
        served.machine.paired.stop.kept().unwrap(),
        crate::machine::stop::Kept::Stopped { .. }
    ));
    assert!(refused_as_stopped(&desktop).await);
}

#[tokio::test]
async fn a_stop_that_could_not_be_saved_holds_and_no_resume_lifts_it() {
    use std::os::unix::fs::PermissionsExt;
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let folder = served.records.path().to_owned();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o500)).unwrap();

    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    controlling
        .outbox
        .say(atlas_session::control::Said::Resume)
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;

    let halted = served.machine.daemon.halted.borrow().halted;
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(halted, "still stopped");
    assert!(refused_as_stopped(&desktop).await);
}

#[tokio::test]
async fn a_generation_that_lapsed_ends_its_running_command_once_its_stop_is_saved() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let (_lines, group) = sleeping(&desktop).await;
    served.link.set(Conditions {
        partitioned: true,
        ..Conditions::default()
    });

    served.clock.advance(atlas_session::authority::LEASE * 2);

    tokio::time::timeout(Duration::from_secs(10), async {
        while nix::sys::signal::killpg(group, None).is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the command was ended");
    assert!(matches!(
        served.machine.paired.stop.kept().unwrap(),
        crate::machine::stop::Kept::Stopped { .. }
    ));
}

/// Run a command on `desktop` that leaves a process behind, and that
/// process's PID once the command has replied.
async fn leaving(desktop: &Desktop) -> i32 {
    use base64::Engine;
    let change = Token::new();
    let request = json!({"op": "run",
        "argv": ["/bin/sh", "-c", "/bin/sleep 30 >/dev/null 2>&1 & echo $!"],
        "change": change});
    let replies = ask(desktop, LaneKind::Change { change }, &request).await;
    assert_eq!(replies.last().unwrap()["exitCode"], 0, "{replies:?}");
    let said: Vec<u8> = replies
        .iter()
        .filter(|reply| reply["event"] == "output")
        .flat_map(|reply| {
            base64::engine::general_purpose::STANDARD
                .decode(reply["data"].as_str().unwrap())
                .unwrap()
        })
        .collect();
    String::from_utf8(said).unwrap().trim().parse().unwrap()
}

/// Whether process `pid` is gone, or only waits to be reaped, within `within`.
async fn gone_within(pid: i32, within: Duration) -> bool {
    let started = std::time::Instant::now();
    loop {
        if atlas_core::process::info(pid)
            .unwrap()
            .is_none_or(|info| info.zombie)
        {
            return true;
        }
        if started.elapsed() >= within {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn what_a_command_left_ends_once_agents_are_stopped_though_a_resume_follows() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let left = leaving(&desktop).await;
    assert!(!gone_within(left, Duration::ZERO).await);

    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    controlling
        .outbox
        .say(atlas_session::control::Said::Resume)
        .unwrap();

    assert!(gone_within(left, Duration::from_secs(2)).await);
}

#[tokio::test]
async fn what_a_command_left_ends_once_its_generation_is_replaced() {
    let served = Served::start().await;
    let (_old, desktop) = served.control().await;
    let left = leaving(&desktop).await;

    let _new = served.control().await;

    assert!(gone_within(left, Duration::from_secs(2)).await);
}

#[tokio::test]
async fn a_guest_killed_with_no_restart_leaves_none_of_its_work_running() {
    if let Ok(spec) = std::env::var(GUEST) {
        return be_the_guest(&spec).await;
    }
    let mut guest = guest(
        "daemon::serve::machine::tests::a_guest_killed_with_no_restart_leaves_none_of_its_work_running",
    )
    .await;
    let left = leaving(&guest.desktop).await;
    assert!(!gone_within(left, Duration::ZERO).await);
    let input = input_services_of(guest.child.id().unwrap()).await;
    assert!(!input.is_empty(), "the guest runs its input service");

    guest.child.kill().await.unwrap();

    assert!(gone_within(left, Duration::from_secs(2)).await);
    for pid in input {
        assert!(
            gone_within(pid, Duration::from_secs(5)).await,
            "its input service outlived it"
        );
    }
}

/// The input services the guest `parent` started, once one is up.
async fn input_services_of(parent: u32) -> Vec<i32> {
    let parent = i32::try_from(parent).unwrap();
    for _ in 0..100 {
        let found: Vec<i32> = atlas_core::process::children(parent)
            .unwrap_or_default()
            .into_iter()
            .filter(|pid| {
                atlas_core::process::arguments(*pid).is_ok_and(|arguments| {
                    arguments
                        .iter()
                        .any(|argument| argument.contains("an_input_service_runs"))
                })
            })
            .collect();
        if !found.is_empty() {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Vec::new()
}

#[tokio::test]
async fn a_command_on_a_machine_lane_with_nothing_to_supervise_it_is_refused() {
    let served = Served::start().await;
    let (_controlling, _desktop) = served.control().await;
    let (authority, lanes) = {
        let live = served.machine.live.lock().await;
        let live = live.as_ref().unwrap();
        (live.authority.clone(), live.lanes.clone())
    };
    let asker = Asker {
        controller: true,
        host: None,
        gate: Some(Gate {
            authority,
            lanes,
            lane: LaneId(9),
            halted: tokio::sync::watch::Sender::new(super::super::Halt::default()).subscribe(),
            stops: 0,
            held: true,
            person: None,
        }),
    };
    let unsupervised = Daemon::new("Aqua".into(), synthetic, || true, own_session);
    assert!(super::super::unsupervised(&served.machine.daemon, &asker).is_none());

    let refusal = super::super::unsupervised(&unsupervised, &asker).unwrap();

    assert_eq!(refusal["code"], "platform", "{refusal}");
    assert_eq!(refusal["uncertain"], false, "{refusal}");
}

#[tokio::test]
async fn a_supervisor_killed_from_outside_stops_every_change_after_it() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let (_lines, supervisor) = sleeping(&desktop).await;
    assert!(!refused_as_stopped(&desktop).await);

    nix::sys::signal::kill(supervisor, nix::sys::signal::Signal::SIGKILL).unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;

    assert!(refused_as_stopped(&desktop).await);
    let _ = nix::sys::signal::killpg(supervisor, nix::sys::signal::Signal::SIGKILL);
}

#[tokio::test]
async fn a_resume_while_stopped_work_is_still_being_ended_lifts_nothing() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let left = leaving(&desktop).await;

    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    controlling
        .outbox
        .say(atlas_session::control::Said::Resume)
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert!(
        refused_as_stopped(&desktop).await,
        "resumed over work being ended"
    );
    assert!(gone_within(left, Duration::from_secs(2)).await);
    // Once its work is judged, a later Resume lifts it.
    let mut lifted = false;
    for _ in 0..25 {
        controlling
            .outbox
            .say(atlas_session::control::Said::Resume)
            .unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        if !refused_as_stopped(&desktop).await {
            lifted = true;
            break;
        }
    }
    assert!(lifted, "a later Resume lifts it");
}

/// A guest's records with one supervisor an earlier daemon left, its PID
/// one no process can have, and its proof of `code` if it left one.
fn left_behind(code: Option<u8>) -> (Records, crate::machine::processes::Supervised) {
    let records = records();
    let supervising = supervising(&records.0, &records.1);
    let supervised = crate::machine::processes::Supervised {
        boot: atlas_core::process::boot().unwrap(),
        generation: atlas_session::generation::Generation(1),
        supervisor: atlas_core::process::Instance::new(100_500, [1, 0]),
        change: None,
        job: None,
    };
    supervising.kept.add(supervised.clone()).unwrap();
    if let Some(code) = code {
        crate::machine::supervise::proof::leave(&supervising.proofs, &supervised.supervisor, code)
            .unwrap();
    }
    (records, supervised)
}

/// Resume on `controlling` until changes are taken again, within 5 s.
async fn resumed(controlling: &Controlling, desktop: &Desktop) -> bool {
    for _ in 0..25 {
        controlling
            .outbox
            .say(atlas_session::control::Said::Resume)
            .unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        if !refused_as_stopped(desktop).await {
            return true;
        }
    }
    false
}

#[tokio::test]
async fn a_guest_that_starts_on_work_left_behind_stops_agents_until_resumed() {
    let (records, left) = left_behind(Some(crate::machine::supervise::ENDED));

    let served = Served::on(records).await;
    let (controlling, desktop) = served.control().await;

    assert_eq!(
        served.machine.paired.stop.kept().unwrap(),
        crate::machine::stop::Kept::Stopped {
            why: crate::machine::stop::Why::Restarted
        }
    );
    assert!(refused_as_stopped(&desktop).await);
    assert!(
        resumed(&controlling, &desktop).await,
        "a Resume lifts it once recovered"
    );
    let kept = served
        .machine
        .daemon
        .supervising
        .as_ref()
        .unwrap()
        .kept
        .kept()
        .unwrap();
    assert!(
        !kept.contains(&left),
        "what was left is forgotten: {kept:?}"
    );
}

#[tokio::test]
async fn a_guest_whose_left_work_is_not_known_to_have_ended_lifts_no_stop() {
    let (records, left) = left_behind(None);

    let served = Served::on(records).await;
    let (controlling, desktop) = served.control().await;

    assert!(
        !resumed(&controlling, &desktop).await,
        "lifted over work not known to have ended"
    );
    let kept = served
        .machine
        .daemon
        .supervising
        .as_ref()
        .unwrap()
        .kept
        .kept()
        .unwrap();
    assert_eq!(kept, [left]);
}

#[tokio::test]
async fn a_guest_that_could_not_save_its_stop_at_start_forgets_nothing_it_was_left() {
    let (records, left) = left_behind(Some(crate::machine::supervise::ENDED));
    // The Stop's file cannot be written: a folder stands in its place.
    std::fs::create_dir(records.0.path().join("stop")).unwrap();

    let served = Served::on(records).await;
    let (controlling, desktop) = served.control().await;

    assert!(
        !resumed(&controlling, &desktop).await,
        "lifted with no Stop saved"
    );
    let kept = served
        .machine
        .daemon
        .supervising
        .as_ref()
        .unwrap()
        .kept
        .kept()
        .unwrap();
    assert_eq!(kept, [left], "forgotten with no Stop saved");
}

/// What the guest says of the work it left.
async fn leftovers(desktop: &Desktop) -> Value {
    let replies = ask(desktop, LaneKind::Read, &json!({"op": "leftovers"})).await;
    replies.last().unwrap()["leftovers"].clone()
}

#[tokio::test]
async fn a_guest_that_ran_nothing_has_no_leftover_work() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;

    assert_eq!(leftovers(&desktop).await, "none");
}

#[tokio::test]
async fn a_guest_has_leftover_work_while_a_command_or_what_it_left_runs() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let (_lines, _group) = sleeping(&desktop).await;

    assert_eq!(leftovers(&desktop).await, "running");
}

#[tokio::test]
async fn work_left_running_is_leftover_until_it_ends_by_itself() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let left = leaving(&desktop).await;
    assert_eq!(leftovers(&desktop).await, "running");

    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(left),
        nix::sys::signal::Signal::SIGKILL,
    )
    .unwrap();

    let mut answered = Value::Null;
    for _ in 0..25 {
        answered = leftovers(&desktop).await;
        if answered == "none" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(answered, "none");
}

#[tokio::test]
async fn work_left_by_an_earlier_daemon_with_no_proof_is_unknown() {
    let (records, _left) = left_behind(None);

    let served = Served::on(records).await;
    let (_controlling, desktop) = served.control().await;

    assert_eq!(leftovers(&desktop).await, "unknown");
}

#[tokio::test]
async fn work_kept_from_another_boot_is_forgotten_before_none_is_said() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let kept = served
        .machine
        .daemon
        .supervising
        .as_ref()
        .unwrap()
        .kept
        .clone();
    let earlier = crate::machine::processes::Supervised {
        boot: "an earlier boot".into(),
        generation: atlas_session::generation::Generation(1),
        supervisor: atlas_core::process::Instance::new(100_500, [1, 0]),
        change: None,
        job: None,
    };
    kept.add(earlier).unwrap();

    assert_eq!(leftovers(&desktop).await, "none");
    assert_eq!(kept.kept().unwrap(), []);
}

#[tokio::test]
async fn running_work_never_hides_a_record_that_cannot_be_trusted() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let (_lines, _group) = sleeping(&desktop).await;
    // Once its supervisor is kept: the word to start comes after.
    let kept = served
        .machine
        .daemon
        .supervising
        .as_ref()
        .unwrap()
        .kept
        .clone();
    for _ in 0..50 {
        if kept.kept().is_ok_and(|work| !work.is_empty()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    std::fs::write(
        served
            .records
            .path()
            .join("supervisors")
            .join("processes.json"),
        b"{",
    )
    .unwrap();

    assert_eq!(leftovers(&desktop).await, "unknown");
}

#[tokio::test]
async fn a_stop_holds_input_and_a_resume_lifts_it_once_it_is_settled() {
    let _turn = crate::machine::input::tests::ONE_AT_A_TIME.lock().await;
    let folder = tempfile::tempdir().unwrap();
    let input = crate::machine::input::Input::start(
        crate::machine::input::Starter::of_these_tests(folder.path()),
        folder.path().to_owned(),
    );
    let served = Served::with_input(records(), Some(input)).await;
    let (controlling, desktop) = served.control().await;
    let input = served.machine.daemon.input.clone().unwrap();
    let standing = input.standing();
    for _ in 0..200 {
        if *standing.borrow() == crate::machine::input::Standing::Ready {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(*standing.borrow(), crate::machine::input::Standing::Ready);

    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(input.word(), (1, true), "a Stop holds input");

    assert!(
        resumed(&controlling, &desktop).await,
        "a Resume lifts it once input is settled"
    );
    assert_eq!(input.word(), (2, false), "a Resume lifts the hold");
    let mut settled = false;
    for _ in 0..50 {
        if !input.unsettled() {
            settled = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(settled, "the lifting was acknowledged");
}

#[tokio::test]
async fn a_resume_while_input_is_not_ready_lifts_nothing() {
    // An input service that never starts.
    let folder = tempfile::tempdir().unwrap();
    let input = crate::machine::input::Input::start(
        crate::machine::input::Starter::new("/nonexistent/atlas".into(), Vec::new()),
        folder.path().to_owned(),
    );
    let served = Served::with_input(records(), Some(input)).await;
    let (controlling, desktop) = served.control().await;
    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;

    assert!(
        !resumed(&controlling, &desktop).await,
        "lifted with input not ready"
    );
    let input = served.machine.daemon.input.as_ref().unwrap();
    assert_eq!(input.word(), (1, true), "the hold was lifted");
}

/// A guest with a real input service, and the station's way to its lanes,
/// once the service is ready.
async fn with_input_service() -> (
    Served,
    Controlling,
    Desktop,
    tempfile::TempDir,
    tokio::sync::MutexGuard<'static, ()>,
) {
    with_input_service_on(records()).await
}

/// [`with_input_service`], the guest's daemon finding `records` as it starts.
async fn with_input_service_on(
    records: Records,
) -> (
    Served,
    Controlling,
    Desktop,
    tempfile::TempDir,
    tokio::sync::MutexGuard<'static, ()>,
) {
    let turn = crate::machine::input::tests::ONE_AT_A_TIME.lock().await;
    let folder = tempfile::tempdir().unwrap();
    let input = crate::machine::input::Input::start(
        crate::machine::input::Starter::of_these_tests(folder.path()),
        folder.path().to_owned(),
    );
    let served = Served::with_input(records, Some(input)).await;
    let (controlling, desktop) = served.control().await;
    let standing = served.machine.daemon.input.as_ref().unwrap().standing();
    for _ in 0..200 {
        if *standing.borrow() == crate::machine::input::Standing::Ready {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(*standing.borrow(), crate::machine::input::Standing::Ready);
    (served, controlling, desktop, folder, turn)
}

#[tokio::test]
async fn a_stop_while_an_apps_elements_are_looked_at_lets_the_look_be_answered_and_holds_changes() {
    use crate::machine::input::tests::{ANSWER, SCANNING};
    let _turn = crate::machine::input::tests::ONE_AT_A_TIME.lock().await;
    let folder = tempfile::tempdir().unwrap();
    let input = crate::machine::input::Input::start(
        crate::machine::input::Starter::scripted_for_these_tests(folder.path()),
        folder.path().to_owned(),
    );
    let served = Served::with_input(records(), Some(input)).await;
    let (controlling, desktop) = served.control().await;
    let standing = served.machine.daemon.input.as_ref().unwrap().standing();
    for _ in 0..200 {
        if *standing.borrow() == crate::machine::input::Standing::Ready {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(*standing.borrow(), crate::machine::input::Standing::Ready);
    let look = json!({"op": "elements", "epoch": {"uid": 502}, "expect": {"pid": 812}});

    let (looked, ()) = tokio::join!(
        ask(&desktop, LaneKind::Input { change: None }, &look),
        async {
            for _ in 0..500 {
                if folder.path().join(SCANNING).exists() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert!(folder.path().join(SCANNING).exists(), "the scan began");
            controlling
                .outbox
                .say(atlas_session::control::Said::Stop)
                .unwrap();
            let mut halted = served.machine.daemon.halted.subscribe();
            tokio::time::timeout(
                Duration::from_secs(10),
                halted.wait_for(|halt| halt.halted && halt.stops > 0),
            )
            .await
            .expect("the Stop took hold")
            .unwrap();
            std::fs::write(folder.path().join(ANSWER), b"").unwrap();
        }
    );
    let change = Token::new();
    let taken = ask(
        &desktop,
        LaneKind::Input {
            change: Some(change.clone()),
        },
        &json!({"op": "acquire", "owner": Token::new(), "epoch": {"uid": 502},
            "person": false, "change": change}),
    )
    .await;

    let looked = looked.last().unwrap();
    assert_eq!(looked["ok"], true, "{looked}");
    assert_eq!(looked["look"], "8123abc", "{looked}");
    let taken = taken.last().unwrap();
    assert_eq!(taken["code"], "stopped", "{taken}");
}

/// Say the person's Stop on `controlling`, and wait until the guest
/// `served` has taken `stops` Stops in all.
async fn stopped(served: &Served, controlling: &Controlling, stops: u64) {
    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    let mut halted = served.machine.daemon.halted.subscribe();
    tokio::time::timeout(
        Duration::from_secs(10),
        halted.wait_for(|halt| halt.halted && halt.stops >= stops),
    )
    .await
    .expect("the Stop took hold")
    .unwrap();
}

#[tokio::test]
async fn the_persons_control_goes_on_while_agents_stay_stopped_and_no_stop_refuses_it() {
    let _turn = crate::machine::input::tests::ONE_AT_A_TIME.lock().await;
    let folder = tempfile::tempdir().unwrap();
    let input = crate::machine::input::Input::start(
        crate::machine::input::Starter::scripted_for_these_tests(folder.path()),
        folder.path().to_owned(),
    );
    let served = Served::with_input(records(), Some(input)).await;
    let (controlling, desktop) = served.control().await;
    let standing = served.machine.daemon.input.as_ref().unwrap().standing();
    for _ in 0..200 {
        if *standing.borrow() == crate::machine::input::Standing::Ready {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(*standing.borrow(), crate::machine::input::Standing::Ready);
    stopped(&served, &controlling, 1).await;
    let (owner, agents) = (Token::new(), Token::new());
    let persons = |op: &str, change: &Token| {
        let mut request = json!({"op": op, "owner": owner, "person": true, "change": change});
        match op {
            "acquire" => request["epoch"] = json!({"uid": 502}),
            "input" => {
                request["epoch"] = json!({"uid": 502});
                request["actions"] = json!([{"kind": "click", "x": 1, "y": 1}]);
            }
            _ => {}
        }
        request
    };
    let asked = |op: &'static str| {
        let change = Token::new();
        let request = persons(op, &change);
        let desktop = &desktop;
        async move { ask(desktop, LaneKind::Person { change }, &request).await }
    };

    let taken = asked("acquire").await;
    let agent = Token::new();
    let refused = ask(&desktop, input_lane(&agent), &acquire_for(&agent, &agents)).await;
    let sent = asked("input").await;
    // Another Stop meanwhile refuses none of it.
    stopped(&served, &controlling, 2).await;
    let kept = asked("renew").await;
    let released = asked("release").await;

    for (reply, said) in [(&taken, "taken"), (&sent, "sent"), (&kept, "kept")] {
        let reply = reply.last().unwrap();
        assert_eq!(reply["ok"], true, "{said}: {reply}");
    }
    assert_eq!(sent.last().unwrap()["performed"], 1);
    assert_eq!(released.last().unwrap()["released"], true, "{released:?}");
    let refused = refused.last().unwrap();
    assert_eq!(refused["code"], "stopped", "{refused}");
    assert!(
        matches!(served.changes.of(&owner).unwrap(),
            Some(crate::machine::changes::State::Done { ref reply }) if reply["released"] == true),
        "the person's owner is kept as let go of"
    );
}

#[tokio::test]
async fn the_persons_mark_on_an_input_lane_is_refused_by_the_guest_and_never_lifts_its_stop() {
    let _turn = crate::machine::input::tests::ONE_AT_A_TIME.lock().await;
    let folder = tempfile::tempdir().unwrap();
    let input = crate::machine::input::Input::start(
        crate::machine::input::Starter::scripted_for_these_tests(folder.path()),
        folder.path().to_owned(),
    );
    let served = Served::with_input(records(), Some(input)).await;
    let (controlling, desktop) = served.control().await;
    let standing = served.machine.daemon.input.as_ref().unwrap().standing();
    for _ in 0..200 {
        if *standing.borrow() == crate::machine::input::Standing::Ready {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(*standing.borrow(), crate::machine::input::Standing::Ready);
    let owner = Token::new();
    let marked = |change: &Token| {
        json!({"op": "acquire", "owner": owner, "epoch": {"uid": 502}, "person": true,
            "change": change})
    };
    let (before, stopped_change, unmarked) = (Token::new(), Token::new(), Token::new());

    // As an older keeper would forward it: the mark on an ordinary lane.
    let open = ask(&desktop, input_lane(&before), &marked(&before)).await;
    stopped(&served, &controlling, 1).await;
    let under_stop = ask(
        &desktop,
        input_lane(&stopped_change),
        &marked(&stopped_change),
    )
    .await;
    // Nor does a person's lane take a request without the mark.
    let bare = ask(
        &desktop,
        LaneKind::Person {
            change: unmarked.clone(),
        },
        &acquire_for(&unmarked, &Token::new()),
    )
    .await;

    for refused in [&open, &under_stop, &bare] {
        let refused = refused.last().unwrap();
        assert_eq!(refused["code"], "bad-request", "{refused}");
        assert_ne!(refused["uncertain"], true, "{refused}");
    }
    assert_eq!(served.changes.of(&owner).unwrap(), None, "no owner kept");
    for change in [&before, &stopped_change, &unmarked] {
        assert_eq!(served.changes.of(change).unwrap(), None, "nothing intended");
    }
}

#[tokio::test]
async fn a_page_for_the_person_opens_under_a_stop_only_on_their_lane_while_their_owner_holds_input()
{
    let _turn = crate::machine::input::tests::ONE_AT_A_TIME.lock().await;
    let folder = tempfile::tempdir().unwrap();
    let input = crate::machine::input::Input::start(
        crate::machine::input::Starter::scripted_for_these_tests(folder.path()),
        folder.path().to_owned(),
    );
    let served = Served::with_input(records(), Some(input)).await;
    let (controlling, desktop) = served.control().await;
    let standing = served.machine.daemon.input.as_ref().unwrap().standing();
    for _ in 0..200 {
        if *standing.borrow() == crate::machine::input::Standing::Ready {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(*standing.borrow(), crate::machine::input::Standing::Ready);
    stopped(&served, &controlling, 1).await;
    let owner = Token::new();
    let persons = |op: &str, change: &Token| {
        json!({"op": op, "owner": owner, "epoch": {"uid": 502}, "person": true,
            "change": change})
    };
    let page = |change: &Token, lease: &Token| {
        json!({"op": "person-open", "app": "Google Chrome", "url": "https://github.com",
            "lease": lease, "person": true, "change": change})
    };
    let on_their_lane = |change: &Token| LaneKind::Person {
        change: change.clone(),
    };
    let taking = Token::new();
    let taken = ask(
        &desktop,
        on_their_lane(&taking),
        &persons("acquire", &taking),
    )
    .await;
    assert_eq!(taken.last().unwrap()["ok"], true, "{taken:?}");

    let (opening, stranger, unlaned, after) =
        (Token::new(), Token::new(), Token::new(), Token::new());
    let opened = ask(&desktop, on_their_lane(&opening), &page(&opening, &owner)).await;
    let again = ask(&desktop, on_their_lane(&opening), &page(&opening, &owner)).await;
    let not_theirs = ask(
        &desktop,
        on_their_lane(&stranger),
        &page(&stranger, &Token::new()),
    )
    .await;
    let on_a_change_lane = ask(
        &desktop,
        LaneKind::Change {
            change: unlaned.clone(),
        },
        &page(&unlaned, &owner),
    )
    .await;
    let misnamed = Token::new();
    let another = ask(
        &desktop,
        on_their_lane(&misnamed),
        &page(&Token::new(), &owner),
    )
    .await;
    let releasing = Token::new();
    ask(
        &desktop,
        on_their_lane(&releasing),
        &persons("release", &releasing),
    )
    .await;
    let let_go = ask(&desktop, on_their_lane(&after), &page(&after, &owner)).await;

    let opened = opened.last().unwrap();
    assert_eq!(opened["ok"], true, "{opened}");
    assert_eq!(opened["exitCode"], 0, "{opened}");
    let again = again.last().unwrap();
    assert_eq!(again["exitCode"], 0, "{again}");
    assert_eq!(
        again["durationMs"], opened["durationMs"],
        "answered from what it came to, never opened again: {again}"
    );
    assert!(
        matches!(served.changes.of(&opening).unwrap(),
            Some(crate::machine::changes::State::Done { ref reply }) if reply["exitCode"] == 0),
        "kept as what it came to"
    );
    for refused in [&not_theirs, &let_go] {
        let refused = refused.last().unwrap();
        assert_eq!(refused["code"], "lease-lost", "{refused}");
        assert_ne!(refused["uncertain"], true, "{refused}");
    }
    for refused in [&on_a_change_lane, &another] {
        let refused = refused.last().unwrap();
        assert_eq!(refused["code"], "bad-request", "{refused}");
    }
    for change in [&unlaned, &misnamed] {
        assert_eq!(served.changes.of(change).unwrap(), None, "nothing intended");
    }
}

#[tokio::test]
async fn a_page_whose_persons_control_ends_before_its_program_starts_never_opens() {
    let _turn = crate::machine::input::tests::ONE_AT_A_TIME.lock().await;
    let folder = tempfile::tempdir().unwrap();
    let input = crate::machine::input::Input::start(
        crate::machine::input::Starter::scripted_for_these_tests(folder.path()),
        folder.path().to_owned(),
    );
    let served = Served::with_input(records(), Some(input)).await;
    let (_controlling, desktop) = served.control().await;
    let standing = served.machine.daemon.input.as_ref().unwrap().standing();
    for _ in 0..200 {
        if *standing.borrow() == crate::machine::input::Standing::Ready {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(*standing.borrow(), crate::machine::input::Standing::Ready);
    let owner = Token::new();
    let persons = |op: &str, change: &Token| {
        json!({"op": op, "owner": owner, "epoch": {"uid": 502}, "person": true,
            "change": change})
    };
    let on_their_lane = |change: &Token| LaneKind::Person {
        change: change.clone(),
    };
    let taking = Token::new();
    let taken = ask(
        &desktop,
        on_their_lane(&taking),
        &persons("acquire", &taking),
    )
    .await;
    assert_eq!(taken.last().unwrap()["ok"], true, "{taken:?}");
    // Commands wait to be registered while this is held: the page passes
    // its first check, then waits before its supervisor starts.
    let registering = served.machine.daemon.runs.lock().await;
    let (opening, releasing) = (Token::new(), Token::new());
    let page = json!({"op": "person-open", "app": "Google Chrome", "url": "https://github.com",
        "lease": owner, "person": true, "change": opening});

    let (opened, released) = tokio::join!(ask(&desktop, on_their_lane(&opening), &page), async {
        for _ in 0..500 {
            if matches!(
                served.changes.of(&opening),
                Ok(Some(crate::machine::changes::State::Intended))
            ) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        let released = ask(
            &desktop,
            on_their_lane(&releasing),
            &persons("release", &releasing),
        )
        .await;
        drop(registering);
        released
    });

    assert_eq!(released.last().unwrap()["released"], true, "{released:?}");
    let opened = opened.last().unwrap();
    assert_eq!(opened["code"], "lease-lost", "{opened}");
    assert_ne!(opened["uncertain"], true, "{opened}");
    assert!(opened.get("exitCode").is_none(), "never started: {opened}");
    assert!(
        matches!(served.changes.of(&opening).unwrap(),
            Some(crate::machine::changes::State::Done { ref reply }) if reply["code"] == "lease-lost"),
        "kept as refused"
    );
}

#[tokio::test]
async fn a_read_on_an_input_lane_is_answered_by_the_input_service() {
    let (_served, _controlling, desktop, _folder, _turn) = with_input_service().await;

    let replies = ask(
        &desktop,
        LaneKind::Input { change: None },
        &json!({"op": "hello"}),
    )
    .await;

    let hello = replies.last().unwrap();
    assert!(
        hello.get("ready").is_some(),
        "not the input service's hello: {hello}"
    );
}

#[tokio::test]
async fn a_change_on_an_input_lane_is_kept_and_answered_again_from_what_it_came_to() {
    let (served, _controlling, desktop, _folder, _turn) = with_input_service().await;
    let change = Token::new();
    let release = json!({"op": "release", "owner": Token::new(), "change": change});
    let lane = LaneKind::Input {
        change: Some(change.clone()),
    };
    let first = ask(&desktop, lane.clone(), &release).await;
    let first = first.last().unwrap().clone();
    let kept = served.changes.of(&change).unwrap();
    assert!(
        matches!(kept, Some(crate::machine::changes::State::Done { ref reply }) if *reply == first),
        "{kept:?}"
    );
    // A reply the service never gives: only the record can answer with it.
    let recorded = json!({"ok": true, "only": "the record"});
    served.changes.done(&change, &recorded).unwrap();

    let again = tokio::join!(
        ask(&desktop, lane.clone(), &release),
        ask(&desktop, lane.clone(), &release),
        ask(&desktop, lane.clone(), &release),
    );

    for again in [again.0, again.1, again.2] {
        assert_eq!(again.last(), Some(&recorded), "run again: {again:?}");
    }
}

#[tokio::test]
async fn a_change_asked_again_while_agents_are_stopped_is_answered_from_its_record() {
    let (served, controlling, desktop, _folder, _turn) = with_input_service().await;
    let (done, intended, new) = (Token::new(), Token::new(), Token::new());
    let request = |change: &Token| json!({"op": "release", "owner": "agent", "change": change});
    let recorded = json!({"ok": true, "only": "the record"});
    served
        .changes
        .ask(&done, "release", &request(&done))
        .unwrap();
    served.changes.done(&done, &recorded).unwrap();
    served
        .changes
        .ask(&intended, "release", &request(&intended))
        .unwrap();
    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let lane = |change: &Token| LaneKind::Input {
        change: Some(change.clone()),
    };

    let done_again = ask(&desktop, lane(&done), &request(&done)).await;
    let intended_again = ask(&desktop, lane(&intended), &request(&intended)).await;
    let refused = ask(&desktop, lane(&new), &request(&new)).await;

    assert_eq!(done_again.last(), Some(&recorded), "{done_again:?}");
    let intended_again = intended_again.last().unwrap();
    assert_eq!(intended_again["uncertain"], true, "{intended_again}");
    let refused = refused.last().unwrap();
    assert_eq!(refused["ok"], false, "{refused}");
    assert_ne!(refused["uncertain"], true, "{refused}");
    let kept = served.changes.of(&new).unwrap();
    assert!(
        matches!(kept, Some(crate::machine::changes::State::Done { ref reply }) if reply == refused),
        "{kept:?}"
    );
}

#[tokio::test]
async fn what_an_input_lane_was_not_opened_for_is_refused() {
    let (_served, _controlling, desktop, _folder, _turn) = with_input_service().await;
    let change = Token::new();

    let unnamed = ask(
        &desktop,
        LaneKind::Input {
            change: Some(change.clone()),
        },
        &json!({"op": "release", "owner": Token::new()}),
    )
    .await;
    let held = ask(
        &desktop,
        LaneKind::Input {
            change: Some(change),
        },
        &json!({"op": "hold", "on": false}),
    )
    .await;
    let read_with_a_change = ask(
        &desktop,
        LaneKind::Input {
            change: Some(Token::new()),
        },
        &json!({"op": "hello"}),
    )
    .await;

    for replies in [unnamed, held, read_with_a_change] {
        let reply = replies.last().unwrap();
        assert_eq!(reply["code"], "bad-request", "{reply}");
    }
}

/// An acquire of input for `owner`, the change `change`.
fn acquire_for(change: &Token, owner: &Token) -> Value {
    json!({"op": "acquire", "owner": owner, "epoch": {"uid": 502}, "person": false,
        "change": change})
}

/// The lane of the change `change` to input.
fn input_lane(change: &Token) -> LaneKind {
    LaneKind::Input {
        change: Some(change.clone()),
    }
}

#[tokio::test]
async fn an_owner_its_input_service_refused_for_certain_ends_with_nothing_taken_and_is_settled() {
    let (served, controlling, desktop, _folder, _turn) = with_input_service().await;
    let (owner, taken) = (Token::new(), Token::new());

    let refused = ask(&desktop, input_lane(&taken), &acquire_for(&taken, &owner)).await;
    let ended = served.changes.of(&owner).unwrap();
    controlling
        .outbox
        .say(atlas_session::control::Said::Settled {
            changes: vec![taken.clone(), owner.clone()],
        })
        .unwrap();

    // The service's own refusal, which took nothing.
    let refused = refused.last().unwrap();
    assert_eq!(refused["ok"], false, "{refused}");
    assert_ne!(refused["uncertain"], true, "{refused}");
    assert!(
        matches!(&ended, Some(crate::machine::changes::State::Done { reply })
            if reply["taken"] == false && reply["uncertain"] != true),
        "{ended:?}"
    );
    tokio::time::timeout(Duration::from_secs(5), async {
        while served.changes.of(&owner).unwrap().is_some()
            || served.changes.of(&taken).unwrap().is_some()
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("both settled");
    assert!(served.changes.unresolved().unwrap().is_empty());
}

#[tokio::test]
async fn input_is_taken_only_by_an_owner_kept_first_and_never_by_one_that_let_go() {
    let owner = Token::new();
    // An owner a daemon that went left taking input.
    let records = records();
    let kept = json!({"op": "owner", "owner": owner});
    records.2.ask(&owner, "owner", &kept).unwrap();
    let (served, _controlling, desktop, _folder, _turn) = with_input_service_on(records).await;
    let (released, again, unnamed) = (Token::new(), Token::new(), Token::new());

    // A release the service does not acknowledge leaves the owner kept.
    let release = json!({"op": "release", "owner": owner, "change": released});
    let refused = ask(&desktop, input_lane(&released), &release).await;
    let still = served.changes.of(&owner).unwrap();
    // Proven let go of once the service holds nothing.
    let ended = outcome_of(&desktop, &owner).await;
    let after = ask(&desktop, input_lane(&again), &acquire_for(&again, &owner)).await;
    let nameless = ask(
        &desktop,
        input_lane(&unnamed),
        &json!({"op": "acquire", "owner": "agent", "epoch": {"uid": 502}, "change": unnamed}),
    )
    .await;

    assert_ne!(refused.last().unwrap()["released"], true, "{refused:?}");
    assert_eq!(still, Some(crate::machine::changes::State::Intended));
    assert_eq!(ended["reply"]["ended"], true, "{ended}");
    for refused in [after, nameless] {
        let refused = refused.last().unwrap();
        assert_eq!(refused["code"], "bad-request", "{refused}");
        assert_ne!(refused["uncertain"], true, "{refused}");
    }
}

#[tokio::test]
async fn a_reset_of_the_input_service_is_never_taken_from_the_station() {
    let (served, _controlling, desktop, _folder, _turn) = with_input_service().await;
    let (change, epoch) = (Token::new(), json!({"uid": 502}));

    let as_a_change = ask(
        &desktop,
        LaneKind::Input {
            change: Some(change.clone()),
        },
        &json!({"op": "reset", "epoch": epoch, "change": change}),
    )
    .await;
    let as_a_read = ask(
        &desktop,
        LaneKind::Input { change: None },
        &json!({"op": "reset", "epoch": epoch}),
    )
    .await;

    for replies in [as_a_change, as_a_read] {
        let reply = replies.last().unwrap();
        assert_eq!(reply["code"], "bad-request", "{reply}");
    }
    assert_eq!(served.changes.of(&change).unwrap(), None, "nothing kept");
}

/// Records holding an acquire whose outcome is unknown, and a release a
/// Stop cut short, both of the owner `owner`, as a daemon that went left
/// them.
fn left_input(taken: &Token, let_go: &Token, owner: &Token) -> Records {
    let records = records();
    let acquire = json!({"op": "acquire", "owner": owner, "epoch": {}, "change": taken});
    records.2.ask(taken, "acquire", &acquire).unwrap();
    let release = json!({"op": "release", "owner": owner, "change": let_go});
    records.2.ask(let_go, "release", &release).unwrap();
    let stopped = json!({"ok": false, "code": "stopped",
        "error": "Agents were stopped while the change ran", "uncertain": true});
    records.2.done(let_go, &stopped).unwrap();
    records
}

#[tokio::test]
async fn changes_to_input_left_unknown_are_ended_once_the_input_service_says_nothing_is_held() {
    let (taken, let_go, owner) = (Token::new(), Token::new(), Token::new());
    let (_served, _controlling, desktop, _folder, _turn) =
        with_input_service_on(left_input(&taken, &let_go, &owner)).await;

    let acquired = outcome_of(&desktop, &taken).await;
    let released = outcome_of(&desktop, &let_go).await;

    for answered in [acquired, released] {
        assert_eq!(answered["outcome"], "done", "{answered}");
        assert_eq!(answered["reply"]["ended"], true, "{answered}");
        assert_eq!(answered["reply"]["uncertain"], true, "{answered}");
    }
}

#[tokio::test]
async fn a_change_to_input_still_carried_out_here_is_never_ended() {
    let (taken, let_go, owner) = (Token::new(), Token::new(), Token::new());
    let (served, _controlling, desktop, _folder, _turn) =
        with_input_service_on(left_input(&taken, &let_go, &owner)).await;
    let carrying = served.machine.daemon.keepers.carry(&taken);

    let carried = outcome_of(&desktop, &taken).await;
    drop(carrying);
    let after = outcome_of(&desktop, &taken).await;

    assert_eq!(carried["outcome"], "unknown", "{carried}");
    assert_eq!(after["reply"]["ended"], true, "{after}");
}

#[tokio::test]
async fn changes_to_input_on_a_guest_whose_input_service_cannot_say_stay_unknown() {
    let (taken, let_go, owner) = (Token::new(), Token::new(), Token::new());
    let served = Served::on(left_input(&taken, &let_go, &owner)).await;
    let (controlling, desktop) = served.control().await;

    let acquired = outcome_of(&desktop, &taken).await;
    let released = outcome_of(&desktop, &let_go).await;

    assert_eq!(controlling.unsettled, std::slice::from_ref(&let_go));
    assert_eq!(acquired["outcome"], "unknown", "{acquired}");
    assert_eq!(released["outcome"], "done", "{released}");
    assert_ne!(released["reply"]["ended"], true, "{released}");
}

#[tokio::test]
async fn an_input_lane_of_a_desktop_with_no_input_service_is_refused() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;

    let replies = ask(
        &desktop,
        LaneKind::Input { change: None },
        &json!({"op": "hello"}),
    )
    .await;

    assert_eq!(replies.last().unwrap()["code"], "platform");
}

/// How a test's station sends a stage's bytes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sending {
    /// The manifest and every file, as they are.
    Whole,
    /// The last byte of the last file changed.
    Changed,
    /// The manifest and half the contents, then nothing more.
    Halfway,
    /// Every file, then one byte more.
    Extra,
}

/// A small tree to stage: a script, a nested file, a link and a
/// quarantine flag, in a folder of its own.
fn tree_to_stage() -> (tempfile::TempDir, std::path::PathBuf) {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let folder = tempfile::tempdir().unwrap();
    let tree = folder.path().join("Tool.app");
    std::fs::create_dir_all(tree.join("Contents/MacOS")).unwrap();
    std::fs::write(tree.join("Contents/Info.plist"), b"<plist/>").unwrap();
    let script = tree.join("Contents/MacOS/tool");
    std::fs::write(&script, b"#!/bin/sh\necho staged\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    symlink("MacOS/tool", tree.join("Contents/run")).unwrap();
    let marked = atlas_core::spawn::status(
        std::process::Command::new("/usr/bin/xattr")
            .args(["-w", "com.apple.quarantine", "0081;5f;Atlas;"])
            .arg(&tree),
    )
    .unwrap();
    assert!(marked.success());
    (folder, tree)
}

/// Stage `source` as `change` on a lane, its bytes paced by `credit` and
/// sent as `sending` says: every line the guest said, in order.
async fn stage(
    desktop: &Desktop,
    credit: &Credit,
    change: &Token,
    source: &std::path::Path,
    sending: Sending,
) -> Vec<Value> {
    stage_for(desktop, credit, change, source, sending, None).await
}

/// Stage `source` as [`stage`] does, for `purpose` when one is given.
async fn stage_for(
    desktop: &Desktop,
    credit: &Credit,
    change: &Token,
    source: &std::path::Path,
    sending: Sending,
    purpose: Option<&str>,
) -> Vec<Value> {
    use std::io::Read;
    let snapshot = atlas_core::stage::Snapshot::of(source).unwrap();
    let manifest = serde_json::to_vec(&snapshot).unwrap();
    let mut request = json!({
        "op": "stage",
        "change": change,
        "name": snapshot.name,
        "digest": snapshot.digest,
        "entries": snapshot.entries.len(),
        "size": snapshot.size(),
        "attributes": snapshot.attribute_bytes(),
        "manifest": manifest.len(),
    });
    if let Some(purpose) = purpose {
        request["purpose"] = json!(purpose);
    }
    let opened = desktop
        .open(LaneKind::Stage {
            change: change.clone(),
        })
        .await
        .unwrap();
    let lane = opened.lane;
    let (reading, mut writing) = tokio::io::split(opened.stream);
    let mut lines = BufReader::new(reading).lines();
    let mut line = serde_json::to_vec(&request).unwrap();
    line.push(b'\n');
    writing.write_all(&line).await.unwrap();
    writing.flush().await.unwrap();
    let mut said = Vec::new();
    let Ok(Ok(Some(first))) =
        tokio::time::timeout(Duration::from_secs(10), lines.next_line()).await
    else {
        return said;
    };
    let first: Value = serde_json::from_str(&first).unwrap();
    said.push(first.clone());
    if first != json!({"ready": true}) {
        return said;
    }
    let mut bytes = (manifest.len() as u64).to_be_bytes().to_vec();
    bytes.extend(&manifest);
    let contents_at = bytes.len();
    for (entry, _, _) in snapshot.files() {
        let mut read = Vec::new();
        atlas_core::stage::open_file(source, &entry.path)
            .unwrap()
            .read_to_end(&mut read)
            .unwrap();
        bytes.extend(read);
    }
    match sending {
        Sending::Whole => {}
        Sending::Changed => *bytes.last_mut().unwrap() ^= 1,
        Sending::Halfway => bytes.truncate(contents_at + (bytes.len() - contents_at) / 2),
        Sending::Extra => bytes.push(b'!'),
    }
    // Bounded, so a send the guest stopped taking never holds the test.
    let _ = tokio::time::timeout(Duration::from_secs(30), async {
        credit.send(lane, &mut writing, &bytes).await?;
        writing
            .flush()
            .await
            .map_err(atlas_core::error::Error::from)
    })
    .await;
    while let Ok(Ok(Some(line))) =
        tokio::time::timeout(Duration::from_secs(20), lines.next_line()).await
    {
        said.push(serde_json::from_str(&line).unwrap());
    }
    credit.closed(lane);
    said
}

/// The guest's copies folder.
fn copies(served: &Served) -> std::path::PathBuf {
    served.records.path().join("open")
}

#[tokio::test]
async fn a_tree_staged_is_placed_whole_and_what_it_came_to_is_kept() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let (_source, tree) = tree_to_stage();
    let change = Token::new();

    let said = stage(
        &desktop,
        &controlling.credit,
        &change,
        &tree,
        Sending::Whole,
    )
    .await;

    let reply = said.last().unwrap();
    assert_eq!(reply["ok"], true, "{said:?}");
    let placed = std::path::PathBuf::from(reply["path"].as_str().unwrap());
    assert_eq!(
        placed,
        copies(&served).join(change.as_str()).join("Tool.app")
    );
    assert_eq!(
        atlas_core::stage::Snapshot::of(&placed).unwrap().entries,
        atlas_core::stage::Snapshot::of(&tree).unwrap().entries
    );
    assert!(
        matches!(served.changes.of(&change).unwrap(), Some(State::Done { reply: ref kept }) if kept == reply)
    );
}

#[tokio::test]
async fn while_agents_are_stopped_only_a_few_bundles_for_an_update_are_staged() {
    use crate::machine::stop::{Kept, Why};
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let (_source, tree) = tree_to_stage();
    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    kept_as(&served, Kept::Stopped { why: Why::Person }).await;

    let agents = stage(
        &desktop,
        &controlling.credit,
        &Token::new(),
        &tree,
        Sending::Whole,
    )
    .await;
    let update = stage_for(
        &desktop,
        &controlling.credit,
        &Token::new(),
        &tree,
        Sending::Whole,
        Some("update"),
    )
    .await;

    assert_eq!(agents.last().unwrap()["code"], "stopped", "{agents:?}");
    assert_eq!(update.last().unwrap()["ok"], true, "{update:?}");
    for _ in 0..2 {
        let again = stage_for(
            &desktop,
            &controlling.credit,
            &Token::new(),
            &tree,
            Sending::Whole,
            Some("update"),
        )
        .await;
        assert_eq!(again.last().unwrap()["ok"], true, "{again:?}");
    }
    let past = stage_for(
        &desktop,
        &controlling.credit,
        &Token::new(),
        &tree,
        Sending::Whole,
        Some("update"),
    )
    .await;
    assert_eq!(past.last().unwrap()["code"], "busy", "{past:?}");
}

#[tokio::test]
async fn a_stage_asked_again_after_a_restart_is_answered_from_its_record_with_no_bytes_sent() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let (_source, tree) = tree_to_stage();
    let change = Token::new();
    let first = stage(
        &desktop,
        &controlling.credit,
        &change,
        &tree,
        Sending::Whole,
    )
    .await;
    let Served { records, vault, .. } = served;

    let changes = Arc::new(Changes::new(records.path(), vault.clone()));
    let restarted = Served::on((records, vault, changes)).await;
    let (controlling, desktop) = restarted.control().await;
    let again = stage(
        &desktop,
        &controlling.credit,
        &change,
        &tree,
        Sending::Whole,
    )
    .await;

    assert_eq!(again.len(), 1, "it asked for the bytes again: {again:?}");
    assert_eq!(again.last(), first.last());
}

#[tokio::test]
async fn bytes_that_are_not_the_manifest_s_leave_nothing_placed_and_are_kept_as_refused() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let (_source, tree) = tree_to_stage();
    let change = Token::new();

    let said = stage(
        &desktop,
        &controlling.credit,
        &change,
        &tree,
        Sending::Changed,
    )
    .await;

    let reply = said.last().unwrap();
    assert_eq!(reply["ok"], false, "{said:?}");
    assert_ne!(reply["uncertain"], true, "{reply}");
    let left: Vec<_> = std::fs::read_dir(copies(&served)).unwrap().collect();
    assert!(left.is_empty(), "something was left: {left:?}");
    assert!(
        matches!(served.changes.of(&change).unwrap(), Some(State::Done { reply: ref kept }) if kept == reply)
    );
}

#[tokio::test]
async fn a_stage_naming_another_change_than_its_lane_is_refused() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let (lane, asked) = (Token::new(), Token::new());

    let said = ask(
        &desktop,
        LaneKind::Stage { change: lane },
        &json!({
            "op": "stage", "change": asked, "name": "Tool.app", "digest": "0",
            "entries": 1, "size": 0, "attributes": 0, "manifest": 2,
        }),
    )
    .await;

    assert_eq!(said.last().unwrap()["code"], "bad-request", "{said:?}");
    assert_eq!(served.changes.of(&asked).unwrap(), None);
}

#[tokio::test]
async fn a_stop_while_a_stage_s_bytes_arrive_leaves_nothing_placed() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let (_source, tree) = tree_to_stage();
    let change = Token::new();
    let staging = copies(&served).join(format!(".staging-{}", change.as_str()));
    let credit = controlling.credit.clone();
    let staged = {
        let (change, tree) = (change.clone(), tree.clone());
        tokio::spawn(
            async move { stage(&desktop, &credit, &change, &tree, Sending::Halfway).await },
        )
    };
    for _ in 0..100 {
        if staging.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(staging.exists(), "the stage never began writing");

    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    let said = staged.await.unwrap();

    let reply = said.last().unwrap();
    assert_eq!(reply["ok"], false, "{said:?}");
    assert!(!staging.exists());
    assert!(!copies(&served).join(change.as_str()).exists());
}

#[tokio::test]
async fn a_stage_larger_than_the_bulk_credit_is_placed_whole() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let (_source, tree) = tree_to_stage();
    let big: Vec<u8> = (0..3 << 20).map(|at: u32| (at % 251) as u8).collect();
    std::fs::write(tree.join("Contents/big.bin"), &big).unwrap();
    let change = Token::new();

    let said = stage(
        &desktop,
        &controlling.credit,
        &change,
        &tree,
        Sending::Whole,
    )
    .await;

    let reply = said.last().unwrap();
    assert_eq!(reply["ok"], true, "{said:?}");
    let placed = std::path::PathBuf::from(reply["path"].as_str().unwrap());
    assert_eq!(std::fs::read(placed.join("Contents/big.bin")).unwrap(), big);
    assert_eq!(
        controlling.credit.left(),
        atlas_session::credit::BULK as usize
    );
}

#[tokio::test]
async fn one_change_staged_twice_at_once_runs_once_and_both_hear_what_it_came_to() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let (_source, tree) = tree_to_stage();
    let change = Token::new();

    let (first, second) = tokio::join!(
        stage(
            &desktop,
            &controlling.credit,
            &change,
            &tree,
            Sending::Whole
        ),
        stage(
            &desktop,
            &controlling.credit,
            &change,
            &tree,
            Sending::Whole
        ),
    );

    assert_eq!(first.last(), second.last(), "{first:?} {second:?}");
    assert_eq!(first.last().unwrap()["ok"], true);
    let readies = [&first, &second]
        .iter()
        .filter(|said| said.first() == Some(&json!({"ready": true})))
        .count();
    assert_eq!(readies, 1, "both were told to send");
}

#[tokio::test]
async fn a_station_that_hangs_up_once_its_bytes_are_in_has_its_stage_ended_before_it_is_placed() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let (_source, tree) = tree_to_stage();
    let change = Token::new();
    let stages = served.machine.daemon.stages.clone().unwrap();
    let (held, release) = stages.hold_before_commit();
    let credit = controlling.credit.clone();
    let staging = {
        let (change, tree) = (change.clone(), tree.clone());
        tokio::spawn(async move { stage(&desktop, &credit, &change, &tree, Sending::Whole).await })
    };
    tokio::time::timeout(Duration::from_secs(10), held)
        .await
        .unwrap()
        .unwrap();

    // The station goes, its lane with it, while the stage waits to commit.
    staging.abort();
    let _ = staging.await;
    let _ = release.send(());

    let mut kept = None;
    for _ in 0..100 {
        if let Some(State::Done { reply }) = served.changes.of(&change).unwrap() {
            kept = Some(reply);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let kept = kept.expect("what it came to was never kept");
    assert_eq!(kept["ok"], false, "{kept}");
    assert!(!copies(&served).join(change.as_str()).exists());
}

#[tokio::test]
async fn a_stop_received_while_a_stage_waits_to_commit_refuses_its_commit() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let (_source, tree) = tree_to_stage();
    let change = Token::new();
    let stages = served.machine.daemon.stages.clone().unwrap();
    let (held, release) = stages.hold_before_commit();
    let credit = controlling.credit.clone();
    let staging = {
        let (change, tree) = (change.clone(), tree.clone());
        tokio::spawn(async move { stage(&desktop, &credit, &change, &tree, Sending::Whole).await })
    };
    tokio::time::timeout(Duration::from_secs(10), held)
        .await
        .unwrap()
        .unwrap();

    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let _ = release.send(());
    let said = staging.await.unwrap();

    let reply = said.last().unwrap();
    assert_eq!(reply["ok"], false, "{said:?}");
    assert!(!copies(&served).join(change.as_str()).exists());
}

#[tokio::test]
async fn bytes_past_a_stage_s_last_file_end_it_with_nothing_placed() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let (_source, tree) = tree_to_stage();
    let change = Token::new();
    let stages = served.machine.daemon.stages.clone().unwrap();
    // Held until the extra byte has surely come.
    let (held, release) = stages.hold_before_commit();
    let credit = controlling.credit.clone();
    let staging = {
        let (change, tree) = (change.clone(), tree.clone());
        tokio::spawn(async move { stage(&desktop, &credit, &change, &tree, Sending::Extra).await })
    };
    tokio::time::timeout(Duration::from_secs(10), held)
        .await
        .unwrap()
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let _ = release.send(());

    let said = staging.await.unwrap();

    let reply = said.last().unwrap();
    assert_eq!(reply["ok"], false, "{said:?}");
    assert!(!copies(&served).join(change.as_str()).exists());
}

#[tokio::test]
async fn a_staged_copy_is_listed_then_removed_as_a_change_answered_again_from_its_record() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let (_source, tree) = tree_to_stage();
    let copy = Token::new();
    let staged = stage(&desktop, &controlling.credit, &copy, &tree, Sending::Whole).await;
    assert_eq!(staged.last().unwrap()["ok"], true, "{staged:?}");

    let listed = ask(
        &desktop,
        LaneKind::Read,
        &json!({"op": "copies", "copy": copy}),
    )
    .await;
    let listed = listed.last().unwrap()["copies"][0].clone();
    assert_eq!(listed["state"], "placed", "{listed}");
    assert_eq!(listed["path"], staged.last().unwrap()["path"]);
    let change = Token::new();
    let removal =
        json!({"op": "remove-copy", "copy": copy, "node": listed["node"], "change": change});
    let lane = || LaneKind::Change {
        change: change.clone(),
    };
    let removed = ask(&desktop, lane(), &removal).await;
    // Its reply lost on the way, it is asked for again.
    let again = ask(&desktop, lane(), &removal).await;

    assert_eq!(removed.last().unwrap()["outcome"], "removed", "{removed:?}");
    assert_eq!(again.last(), removed.last());
    assert!(!copies(&served).join(copy.as_str()).exists());
    let left = ask(&desktop, LaneKind::Read, &json!({"op": "copies"})).await;
    assert_eq!(left.last().unwrap()["copies"], json!([]), "{left:?}");
}

#[tokio::test]
async fn a_guest_declares_only_what_it_was_made_to_serve() {
    use atlas_session::compatibility::{
        ACKNOWLEDGED, CHANGES, COPIES, INPUT_LANES, LEFTOVERS, MACHINE_PROOF, PROTOCOL, STAGE,
        STOP_REPORT, Usable, judge,
    };
    let served = Served::start().await;

    let (controlling, _desktop) = served.control().await;

    let declared = &controlling.declared;
    assert_eq!(declared.protocol, PROTOCOL);
    assert_eq!(declared.version, env!("CARGO_PKG_VERSION"));
    for served in [
        CHANGES,
        LEFTOVERS,
        STAGE,
        COPIES,
        STOP_REPORT,
        ACKNOWLEDGED,
        MACHINE_PROOF,
    ] {
        assert!(
            declared.capabilities.iter().any(|has| has == served),
            "{declared:?}"
        );
    }
    assert!(!declared.capabilities.iter().any(|has| has == INPUT_LANES));
    assert_eq!(judge(declared, &[STAGE, COPIES]), Usable::Usable);
    assert_eq!(
        judge(declared, &[INPUT_LANES]),
        Usable::MissingCapabilities {
            missing: vec![INPUT_LANES.to_owned()]
        }
    );
}

#[tokio::test]
async fn a_guest_with_an_input_service_declares_its_input_lanes() {
    let (_served, controlling, _desktop, _folder, _turn) = with_input_service().await;

    assert!(
        controlling
            .declared
            .capabilities
            .iter()
            .any(|has| has == atlas_session::compatibility::INPUT_LANES)
    );
}

#[tokio::test]
async fn a_guest_started_again_without_stages_is_judged_by_what_it_declares_now() {
    use atlas_session::compatibility::{COPIES, STAGE, Usable, judge};
    let served = Served::start().await;
    let (first, _desktop) = served.control().await;
    assert_eq!(judge(&first.declared, &[STAGE]), Usable::Usable);
    let Served { records, vault, .. } = served;

    let changes = Arc::new(Changes::new(records.path(), vault.clone()));
    let restarted = Served::with_parts((records, vault, changes), None, false).await;
    let (second, _desktop) = restarted.control().await;

    let has = |name: &str| second.declared.capabilities.iter().any(|has| has == name);
    assert!(!has(STAGE) && !has(COPIES), "{:?}", second.declared);
    assert_eq!(
        judge(&second.declared, &[STAGE]),
        Usable::MissingCapabilities {
            missing: vec![STAGE.to_owned()]
        }
    );
}

/// A loopback port free now.
fn free_port(family: atlas_session::mirror::Family) -> u16 {
    let endpoint = atlas_session::mirror::Endpoint {
        family,
        port: 0,
        incarnation: 0,
    };
    std::net::TcpListener::bind(endpoint.address())
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// A server on this Mac that answers each connection with what it read,
/// upper-cased, once the client has finished sending.
async fn shouting(address: std::net::SocketAddr) -> std::net::SocketAddr {
    use tokio::io::AsyncReadExt;
    let listener = tokio::net::TcpListener::bind(address).await.unwrap();
    let bound = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut heard = Vec::new();
                let _ = stream.read_to_end(&mut heard).await;
                let _ = stream.write_all(&heard.to_ascii_uppercase()).await;
            });
        }
    });
    bound
}

/// The test's station for mirrors, as step 5's will be: it says a list
/// only to a guest that declares mirrors, says it again until it is
/// answered, and opens a lane only for a connection on an endpoint of its
/// current list in that very incarnation, once each, at most twelve at
/// once, connecting each to the server `targets` names for its port: the
/// translation a test on one Mac needs, as the guest cannot listen on the
/// server's own port.
struct MirrorStation {
    controlling: Arc<Controlling>,
    /// Its way to the generation's lanes, shared with its relays: lane IDs
    /// are given by one counter per generation.
    desktop: Arc<Desktop>,
    listed: tokio::sync::watch::Sender<Vec<atlas_session::mirror::Endpoint>>,
    relaying: tokio::task::JoinHandle<()>,
}

impl Drop for MirrorStation {
    /// The station goes: every relay it owns ends with it.
    fn drop(&mut self) {
        self.relaying.abort();
    }
}

impl MirrorStation {
    /// Say list `list` and wait for its answer, saying it again meanwhile.
    async fn mirror(
        &self,
        list: u64,
        endpoints: Vec<atlas_session::mirror::Endpoint>,
    ) -> Vec<atlas_session::mirror::Refused> {
        let declared = &self.controlling.declared;
        assert_eq!(
            atlas_session::compatibility::judge(declared, &[atlas_session::compatibility::MIRRORS]),
            atlas_session::compatibility::Usable::Usable,
            "a guest without mirrors is never sent a list"
        );
        self.listed.send_replace(endpoints.clone());
        for _ in 0..10 {
            self.controlling
                .outbox
                .say(atlas_session::control::Said::Mirror {
                    list,
                    endpoints: endpoints.clone(),
                })
                .unwrap();
            let answered =
                tokio::time::timeout(Duration::from_secs(1), self.controlling.heard.taken(list))
                    .await;
            if let Ok(refused) = answered {
                return refused;
            }
        }
        panic!("the guest never answered list {list}");
    }
}

fn relaying(
    controlling: Controlling,
    desktop: Desktop,
    targets: std::collections::HashMap<u16, std::net::SocketAddr>,
) -> MirrorStation {
    let controlling = Arc::new(controlling);
    let listed = tokio::sync::watch::Sender::new(Vec::new());
    let (station, mut current) = (controlling.clone(), listed.subscribe());
    let desktop = Arc::new(desktop);
    let shared = desktop.clone();
    let lanes = Arc::new(tokio::sync::Semaphore::new(atlas_session::mirror::LANES));
    let relaying = tokio::spawn(async move {
        let mut seen = std::collections::HashSet::new();
        // Every relay it runs, owned here: one for an endpoint no longer
        // listed ends, and all end when this does.
        let mut relays = tokio::task::JoinSet::new();
        let mut by_endpoint = Vec::new();
        let mut looking = tokio::time::interval(Duration::from_millis(200));
        loop {
            let asked = tokio::select! {
                // Its control connection gone, its generation is over: every
                // relay ends as this does.
                _ = looking.tick() => {
                    if station.reading.is_finished() {
                        return;
                    }
                    continue;
                }
                asked = station.heard.connect() => asked,
                changed = current.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let still = current.borrow_and_update().clone();
                    by_endpoint.retain(|(endpoint, relay): &(atlas_session::mirror::Endpoint, tokio::task::AbortHandle)| {
                        let kept = still.contains(endpoint);
                        if !kept {
                            relay.abort();
                        }
                        kept
                    });
                    continue;
                }
                Some(_) = relays.join_next(), if !relays.is_empty() => continue,
            };
            let listed = current.borrow().contains(&asked.endpoint);
            let target = targets.get(&asked.endpoint.port).copied();
            let (Some(target), true, true) = (target, listed, seen.insert(asked.connection)) else {
                continue;
            };
            let Ok(place) = lanes.clone().try_acquire_owned() else {
                continue;
            };
            let (desktop, station) = (desktop.clone(), station.clone());
            let relay = relays.spawn(async move {
                let _place = place;
                let _ = atlas_session::mirror::relay(
                    &desktop,
                    &station.credit,
                    &station.outbox,
                    asked.connection,
                    asked.endpoint,
                    target,
                    |_, _| async { Ok(()) },
                )
                .await;
            });
            by_endpoint.push((asked.endpoint, relay));
        }
    });
    MirrorStation {
        controlling,
        desktop: shared,
        listed,
        relaying,
    }
}

/// What a client gets back sending `said` to `address`, its own end of
/// stream passed on.
async fn shout_through(address: std::net::SocketAddr, said: &[u8]) -> std::io::Result<Vec<u8>> {
    use tokio::io::AsyncReadExt;
    let mut stream = tokio::net::TcpStream::connect(address).await?;
    stream.write_all(said).await?;
    stream.shutdown().await?;
    let mut heard = Vec::new();
    tokio::time::timeout(Duration::from_secs(20), stream.read_to_end(&mut heard))
        .await
        .map_err(|_| std::io::Error::other("no answer"))??;
    Ok(heard)
}

fn endpoint(family: atlas_session::mirror::Family, port: u16) -> atlas_session::mirror::Endpoint {
    atlas_session::mirror::Endpoint {
        family,
        port,
        incarnation: 1,
    }
}

#[tokio::test]
async fn a_client_in_the_guest_reaches_the_station_s_server_through_its_mirror() {
    use atlas_session::mirror::Family::Ipv4;
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let server = shouting((std::net::Ipv4Addr::LOCALHOST, 0).into()).await;
    let port = free_port(Ipv4);
    let station = relaying(controlling, desktop, [(port, server)].into());

    let refused = station.mirror(1, vec![endpoint(Ipv4, port)]).await;
    let heard = shout_through((std::net::Ipv4Addr::LOCALHOST, port).into(), b"hello").await;

    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(heard.unwrap(), b"HELLO");
}

#[tokio::test]
async fn an_ipv6_mirror_listens_on_ipv6_alone() {
    use atlas_session::mirror::Family::Ipv6;
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let server = shouting((std::net::Ipv6Addr::LOCALHOST, 0).into()).await;
    let port = free_port(Ipv6);
    let station = relaying(controlling, desktop, [(port, server)].into());

    station.mirror(1, vec![endpoint(Ipv6, port)]).await;
    let on_v6 = shout_through((std::net::Ipv6Addr::LOCALHOST, port).into(), b"six").await;
    let on_v4 = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await;

    assert_eq!(on_v6.unwrap(), b"SIX");
    assert!(on_v4.is_err(), "IPv4 was listened on too");
}

#[tokio::test]
async fn a_port_held_in_the_guest_is_reported_and_the_others_still_mirrored() {
    use atlas_session::mirror::{Family::Ipv4, Reason};
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let server = shouting((std::net::Ipv4Addr::LOCALHOST, 0).into()).await;
    let held = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let held_port = held.local_addr().unwrap().port();
    let port = free_port(Ipv4);
    let station = relaying(controlling, desktop, [(port, server)].into());

    let refused = station
        .mirror(1, vec![endpoint(Ipv4, held_port), endpoint(Ipv4, port)])
        .await;
    let heard = shout_through((std::net::Ipv4Addr::LOCALHOST, port).into(), b"other").await;

    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].endpoint.port, held_port);
    assert_eq!(refused[0].reason, Reason::InUse);
    assert_eq!(heard.unwrap(), b"OTHER");
}

#[tokio::test]
async fn an_endpoint_no_longer_listed_is_no_longer_listened_on() {
    use atlas_session::mirror::Family::Ipv4;
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let server = shouting((std::net::Ipv4Addr::LOCALHOST, 0).into()).await;
    let port = free_port(Ipv4);
    let station = relaying(controlling, desktop, [(port, server)].into());
    station.mirror(1, vec![endpoint(Ipv4, port)]).await;

    station.mirror(2, Vec::new()).await;

    let refused = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await;
    assert!(refused.is_err(), "still listened on");
}

#[tokio::test]
async fn a_list_with_port_zero_or_a_repeat_is_refused_whole() {
    use atlas_session::mirror::Family::Ipv4;
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let port = free_port(Ipv4);
    let station = relaying(controlling, desktop, std::collections::HashMap::new());

    let refused = station
        .mirror(1, vec![endpoint(Ipv4, port), endpoint(Ipv4, port)])
        .await;

    assert_eq!(refused.len(), 2, "{refused:?}");
    let listened = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await;
    assert!(listened.is_err());
}

#[tokio::test]
async fn a_mirror_lane_naming_no_waiting_connection_is_refused() {
    use atlas_session::mirror::Family::Ipv4;
    use tokio::io::AsyncReadExt;
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;

    let opened = desktop
        .open(LaneKind::Mirror {
            connection: 99,
            endpoint: endpoint(Ipv4, 4000),
        })
        .await
        .unwrap();
    let mut stream = opened.stream;
    let mut heard = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(10), stream.read_to_end(&mut heard)).await;

    assert!(read.is_ok(), "the lane stayed open");
    assert!(heard.is_empty());
}

#[tokio::test]
async fn a_new_generation_binds_the_ports_its_retired_one_listened_on() {
    use atlas_session::mirror::Family::Ipv4;
    let served = Served::start().await;
    let (first, desktop) = served.control().await;
    let server = shouting((std::net::Ipv4Addr::LOCALHOST, 0).into()).await;
    let port = free_port(Ipv4);
    let first = relaying(first, desktop, [(port, server)].into());
    first.mirror(1, vec![endpoint(Ipv4, port)]).await;

    let (second, desktop) = served.control().await;
    let second = relaying(second, desktop, [(port, server)].into());
    let refused = second.mirror(1, vec![endpoint(Ipv4, port)]).await;
    let heard = shout_through((std::net::Ipv4Addr::LOCALHOST, port).into(), b"again").await;

    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(heard.unwrap(), b"AGAIN");
}

#[tokio::test]
async fn a_mirrored_transfer_larger_than_the_bulk_credit_goes_whole_both_ways() {
    use atlas_session::mirror::Family::Ipv4;
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let server = shouting((std::net::Ipv4Addr::LOCALHOST, 0).into()).await;
    let port = free_port(Ipv4);
    let station = relaying(controlling, desktop, [(port, server)].into());
    station.mirror(1, vec![endpoint(Ipv4, port)]).await;
    let big: Vec<u8> = (0..3 << 20).map(|at: u32| b'a' + (at % 26) as u8).collect();

    let heard = shout_through((std::net::Ipv4Addr::LOCALHOST, port).into(), &big).await;

    assert_eq!(heard.unwrap(), big.to_ascii_uppercase());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        station.controlling.credit.left(),
        atlas_session::credit::BULK as usize
    );
}

#[tokio::test]
async fn a_mirrored_connection_carries_on_through_a_stop() {
    use atlas_session::mirror::Family::Ipv4;
    use tokio::io::AsyncReadExt;
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    // A server that sends back each read at once.
    let echoing = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let server = echoing.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((stream, _)) = echoing.accept().await {
            tokio::spawn(async move {
                let (mut reading, mut writing) = stream.into_split();
                let _ = tokio::io::copy(&mut reading, &mut writing).await;
            });
        }
    });
    let port = free_port(Ipv4);
    let station = relaying(controlling, desktop, [(port, server)].into());
    station.mirror(1, vec![endpoint(Ipv4, port)]).await;
    let mut client = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    let mut heard = [0_u8; 6];
    client.write_all(b"before").await.unwrap();
    tokio::time::timeout(Duration::from_secs(10), client.read_exact(&mut heard))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&heard, b"before");

    station
        .controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    // Only once the guest has taken the Stop in.
    for _ in 0..100 {
        if served.machine.said.stops.load(SeqCst) > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        served.machine.said.stops.load(SeqCst) > 0,
        "the Stop never came"
    );
    let mut after = [0_u8; 5];
    client.write_all(b"after").await.unwrap();
    let read = tokio::time::timeout(Duration::from_secs(10), client.read_exact(&mut after)).await;

    assert!(matches!(read, Ok(Ok(_))), "{read:?}");
    assert_eq!(&after, b"after");
}

#[tokio::test]
async fn an_endpoint_listed_again_closes_the_connections_of_its_old_incarnation() {
    use atlas_session::mirror::{Endpoint, Family::Ipv4};
    use tokio::io::AsyncReadExt;
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let port = free_port(Ipv4);
    // No server: the station never opens a lane, so the connection waits.
    let station = relaying(controlling, desktop, std::collections::HashMap::new());
    station.mirror(1, vec![endpoint(Ipv4, port)]).await;
    let mut waiting = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;

    let again = Endpoint {
        incarnation: 2,
        ..endpoint(Ipv4, port)
    };
    station.mirror(2, vec![again]).await;
    let mut heard = Vec::new();
    let closed =
        tokio::time::timeout(Duration::from_secs(5), waiting.read_to_end(&mut heard)).await;

    // Closed well before its own wait would have ended it.
    assert!(
        closed.is_ok(),
        "the old incarnation's connection stayed open"
    );
}

#[tokio::test]
async fn a_guest_with_mirrors_declares_them() {
    let served = Served::start().await;

    let (controlling, _desktop) = served.control().await;

    assert!(
        controlling
            .declared
            .capabilities
            .iter()
            .any(|has| has == atlas_session::compatibility::MIRRORS)
    );
}

#[tokio::test]
async fn one_mirrored_port_calls_another_through_the_guest() {
    use atlas_session::mirror::Family::Ipv4;
    use tokio::io::AsyncReadExt;
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let inner = shouting((std::net::Ipv4Addr::LOCALHOST, 0).into()).await;
    let (outer_port, inner_port) = (free_port(Ipv4), free_port(Ipv4));
    // The outer server answers by asking the inner one, through its mirror.
    let outer = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let outer_address = outer.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = outer.accept().await {
            tokio::spawn(async move {
                let mut heard = Vec::new();
                let _ = stream.read_to_end(&mut heard).await;
                let through = (std::net::Ipv4Addr::LOCALHOST, inner_port).into();
                let answer = shout_through(through, &heard).await.unwrap_or_default();
                let _ = stream.write_all(&answer).await;
            });
        }
    });
    let targets = [(outer_port, outer_address), (inner_port, inner)].into();
    let station = relaying(controlling, desktop, targets);
    station
        .mirror(
            1,
            vec![endpoint(Ipv4, outer_port), endpoint(Ipv4, inner_port)],
        )
        .await;

    let heard = shout_through(
        (std::net::Ipv4Addr::LOCALHOST, outer_port).into(),
        b"nested",
    )
    .await;

    assert_eq!(heard.unwrap(), b"NESTED");
}

#[tokio::test]
async fn a_port_freed_in_the_guest_is_listened_on_at_the_next_retry() {
    use atlas_session::mirror::Family::Ipv4;
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let held = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = held.local_addr().unwrap().port();
    let station = relaying(controlling, desktop, std::collections::HashMap::new());
    let refused = station.mirror(1, vec![endpoint(Ipv4, port)]).await;
    assert_eq!(refused.len(), 1);

    drop(held);

    let mut bound = false;
    for _ in 0..30 {
        let answers = station.controlling.heard.taken.lock().unwrap().clone();
        if answers
            .last()
            .is_some_and(|(_, refused)| refused.is_empty())
        {
            bound = true;
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    assert!(bound, "never said it listened once the port was free");
}

#[tokio::test]
async fn a_link_full_of_stalled_mirrors_still_carries_a_stage_and_a_stop_and_release_at_once() {
    use atlas_session::mirror::Family::Ipv4;
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    // A server that sends without end; its clients never read.
    let flooding = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let server = flooding.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = flooding.accept().await {
            tokio::spawn(async move {
                let flood = vec![b'x'; 1 << 16];
                while stream.write_all(&flood).await.is_ok() {}
            });
        }
    });
    let port = free_port(Ipv4);
    let station = relaying(controlling, desktop, [(port, server)].into());
    station.mirror(1, vec![endpoint(Ipv4, port)]).await;
    let mut stalled = Vec::new();
    for _ in 0..atlas_session::mirror::LANES {
        stalled.push(
            tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
                .await
                .unwrap(),
        );
    }
    // Every mirror lane live and stalled, each holding the one chunk it may:
    // what is left of the bulk credit says so.
    let credit = &station.controlling.credit;
    let held = atlas_session::mirror::LANES * atlas_session::mirror::CHUNK;
    let stalled_all = atlas_session::credit::BULK as usize - held;
    let mut saturated = false;
    for _ in 0..250 {
        if credit.left() == stalled_all {
            saturated = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        saturated,
        "the mirrors never all stalled: {} left",
        credit.left()
    );
    let (_source, tree) = tree_to_stage();
    let big: Vec<u8> = (0..4 << 20).map(|at: u32| (at % 251) as u8).collect();
    std::fs::write(tree.join("Contents/big.bin"), &big).unwrap();
    let staged = tokio::time::timeout(
        Duration::from_secs(60),
        stage(
            &station.desktop,
            credit,
            &Token::new(),
            &tree,
            Sending::Whole,
        ),
    )
    .await
    .expect("the stage never got through beside the stalled mirrors");
    assert_eq!(staged.last().unwrap()["ok"], true, "{staged:?}");
    assert_eq!(
        credit.left(),
        stalled_all,
        "the mirrors let go while the stage ran"
    );
    // Now a narrow link, with a stage filling what credit is left of it.
    let rate: u64 = 1 << 20;
    served.link.set(Conditions {
        bytes_per_second: Some(rate),
        ..Conditions::default()
    });
    let again = {
        let (desktop, credit, tree) = (station.desktop.clone(), credit.clone(), tree.clone());
        tokio::spawn(
            async move { stage(&desktop, &credit, &Token::new(), &tree, Sending::Whole).await },
        )
    };
    for _ in 0..250 {
        if credit.left() < stalled_all {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(credit.left() < stalled_all, "the stage never began sending");
    let said = |what: atlas_session::control::Said| station.controlling.outbox.say(what).unwrap();
    let begun = std::time::Instant::now();
    said(atlas_session::control::Said::Stop);
    said(atlas_session::control::Said::Release);
    // At worst behind every byte the credit lets be on its way, at the
    // link's rate, with room for the rest.
    let bound = Duration::from_secs_f64(f64::from(atlas_session::credit::BULK) / rate as f64 + 1.0);
    let mut heard = false;
    while begun.elapsed() < bound {
        let machine = &served.machine.said;
        if machine.stops.load(SeqCst) > 0 && machine.releases.load(SeqCst) > 0 {
            heard = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    assert!(
        heard,
        "Stop and release waited past {bound:?} behind bulk traffic"
    );
    again.abort();
    drop(stalled);
}

/// Start a background job running `argv` for `lifetime_ms` as `change`:
/// the guest's last reply.
async fn job_start(desktop: &Desktop, change: &Token, argv: &[&str], lifetime_ms: u64) -> Value {
    let request = json!({
        "op": "job", "action": "start", "argv": argv, "lifetimeMs": lifetime_ms,
        "uid": nix::unistd::getuid().as_raw(), "change": change,
    });
    let said = ask(
        desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &request,
    )
    .await;
    said.last().cloned().unwrap_or(Value::Null)
}

/// What the guest shows of job `id`.
async fn job_shown(desktop: &Desktop, id: &str) -> Value {
    let said = ask(
        desktop,
        LaneKind::Read,
        &json!({"op": "job", "action": "show", "id": id}),
    )
    .await;
    said.last().unwrap()["job"].clone()
}

/// Whether the group `pgid` leads ends within `within`.
async fn group_ends(pgid: i32, within: Duration) -> bool {
    let group = nix::unistd::Pid::from_raw(pgid);
    tokio::time::timeout(within, async {
        while nix::sys::signal::killpg(group, None).is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .is_ok()
}

/// Job `id`'s state once it says it has ended, within `within`.
async fn job_ended(desktop: &Desktop, id: &str, within: Duration) -> Value {
    let started = std::time::Instant::now();
    loop {
        let shown = job_shown(desktop, id).await;
        if shown["state"] == "ended" || started.elapsed() > within {
            return shown;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
async fn a_job_runs_past_its_lane_and_its_log_holds_what_it_said() {
    use base64::Engine;
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;

    let started = job_start(
        &desktop,
        &Token::new(),
        &["/bin/sh", "-c", "echo said; exec sleep 30"],
        60_000,
    )
    .await;

    let job = &started["job"];
    assert_eq!(job["state"], "running", "{started}");
    assert_eq!(job["pid"], job["pgid"]);
    let id = job["id"].as_str().unwrap();
    let mut logged = String::new();
    for _ in 0..50 {
        let said = ask(
            &desktop,
            LaneKind::Read,
            &json!({"op": "job", "action": "log", "id": id, "bytes": 4096}),
        )
        .await;
        logged = String::from_utf8(
            base64::engine::general_purpose::STANDARD
                .decode(said.last().unwrap()["data"].as_str().unwrap_or_default())
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        if logged.contains("said") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(logged.contains("said"), "{logged:?}");
    assert_eq!(job_shown(&desktop, id).await["state"], "running");
    assert!(
        nix::sys::signal::killpg(
            nix::unistd::Pid::from_raw(job["pgid"].as_i64().unwrap() as i32),
            None
        )
        .is_ok()
    );
}

#[tokio::test]
async fn a_job_stopped_by_its_identity_ends_and_one_stopped_by_another_runs_on() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let started = job_start(&desktop, &Token::new(), &["/bin/sleep", "30"], 60_000).await;
    let job = started["job"].clone();
    let id = job["id"].as_str().unwrap();
    let expect =
        json!({"boot": job["boot"], "pid": job["pid"], "start": job["start"], "pgid": job["pgid"]});
    let mut wrong = expect.clone();
    wrong["pid"] = json!(1);
    let stop = |expect: &Value| {
        let change = Token::new();
        let request = json!({"op": "job", "action": "stop", "id": id, "expect": expect, "graceMs": 2000, "change": change});
        (change, request)
    };

    let (change, request) = stop(&wrong);
    let refused = ask(&desktop, LaneKind::Change { change }, &request).await;
    let (change, request) = stop(&expect);
    let stopped = ask(&desktop, LaneKind::Change { change }, &request).await;

    assert_eq!(refused.last().unwrap()["reason"], "identity", "{refused:?}");
    assert_eq!(
        stopped.last().unwrap()["signalled"],
        "SIGTERM",
        "{stopped:?}"
    );
    let ended = job_ended(&desktop, id, Duration::from_secs(10)).await;
    assert_eq!(ended["state"], "ended", "{ended}");
    assert_eq!(ended["how"], "stopped", "{ended}");
}

#[tokio::test]
async fn a_job_s_lifetime_ends_it() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let started = job_start(&desktop, &Token::new(), &["/bin/sleep", "30"], 1_500).await;
    let pgid = started["job"]["pgid"].as_i64().unwrap() as i32;

    assert!(group_ends(pgid, Duration::from_secs(10)).await, "{started}");
    let ended = job_ended(
        &desktop,
        started["job"]["id"].as_str().unwrap(),
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(ended["how"], "timeout", "{ended}");
}

#[tokio::test]
async fn a_job_that_exits_by_itself_is_shown_with_its_code() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let started = job_start(
        &desktop,
        &Token::new(),
        &["/bin/sh", "-c", "sleep 1; exit 7"],
        60_000,
    )
    .await;

    let ended = job_ended(
        &desktop,
        started["job"]["id"].as_str().unwrap(),
        Duration::from_secs(10),
    )
    .await;

    assert_eq!(ended["how"], "exited", "{ended}");
    assert_eq!(ended["exitCode"], 7, "{ended}");
}

/// A job pinned to the session Atlas verified starts only in that session:
/// one pinned elsewhere is refused before its program runs.
#[tokio::test]
async fn a_job_pinned_to_another_session_is_refused_before_it_runs() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let pinned = |session: Value| {
        let change = Token::new();
        let request = json!({
            "op": "job", "action": "start", "argv": ["/bin/sleep", "30"], "lifetimeMs": 60_000,
            "uid": nix::unistd::getuid().as_raw(), "change": change, "session": session,
        });
        (change, request)
    };

    let (change, elsewhere) = pinned(json!({"securitySessionId": 43, "displayId": 7}));
    let said = ask(&desktop, LaneKind::Change { change }, &elsewhere).await;
    assert_eq!(said.last().unwrap()["code"], "session-changed", "{said:?}");
    let shown = ask(
        &desktop,
        LaneKind::Read,
        &json!({"op": "job", "action": "show"}),
    )
    .await;
    assert_eq!(
        shown.last().unwrap()["jobs"],
        json!([]),
        "nothing ran: {shown:?}"
    );

    let (change, here) = pinned(json!({"securitySessionId": 42, "displayId": 7}));
    let said = ask(&desktop, LaneKind::Change { change }, &here).await;
    assert_eq!(said.last().unwrap()["ok"], true, "{said:?}");
}

#[tokio::test]
async fn a_stop_ends_every_job() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let started = job_start(&desktop, &Token::new(), &["/bin/sleep", "30"], 60_000).await;
    let pgid = started["job"]["pgid"].as_i64().unwrap() as i32;

    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();

    assert!(group_ends(pgid, Duration::from_secs(10)).await);
    let id = started["job"]["id"].as_str().unwrap();
    let ended = job_ended(&desktop, id, Duration::from_secs(10)).await;
    assert_eq!(ended["how"], "person", "a person's Stop: {ended}");
}

#[tokio::test]
async fn a_new_generation_ends_the_jobs_of_the_one_before() {
    let served = Served::start().await;
    let (_first, desktop) = served.control().await;
    let started = job_start(&desktop, &Token::new(), &["/bin/sleep", "30"], 60_000).await;
    let pgid = started["job"]["pgid"].as_i64().unwrap() as i32;

    let (_second, second) = served.control().await;

    assert!(group_ends(pgid, Duration::from_secs(10)).await);
    let id = started["job"]["id"].as_str().unwrap();
    let ended = job_ended(&second, id, Duration::from_secs(10)).await;
    assert_eq!(
        ended["how"], "gone",
        "its generation went, no one stopped it: {ended}"
    );
}

#[tokio::test]
async fn a_job_running_through_a_silent_partition_ends_once_its_lease_lapses_and_its_stop_is_saved()
{
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let started = job_start(&desktop, &Token::new(), &["/bin/sleep", "30"], 60_000).await;
    let pgid = started["job"]["pgid"].as_i64().unwrap() as i32;
    served.link.set(Conditions {
        partitioned: true,
        ..Conditions::default()
    });

    // No request, heartbeat or check: only time passes.
    served.clock.advance(atlas_session::authority::LEASE * 2);

    assert!(
        group_ends(pgid, Duration::from_secs(10)).await,
        "the job ran on"
    );
    assert!(matches!(
        served.machine.paired.stop.kept().unwrap(),
        crate::machine::stop::Kept::Stopped { .. }
    ));
}

#[tokio::test]
async fn a_job_start_asked_again_is_answered_from_its_record_and_starts_nothing() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    let first = job_start(&desktop, &change, &["/bin/sleep", "30"], 60_000).await;

    let again = job_start(&desktop, &change, &["/bin/sleep", "30"], 60_000).await;

    assert_eq!(again, first);
    let every = ask(
        &desktop,
        LaneKind::Read,
        &json!({"op": "job", "action": "show"}),
    )
    .await;
    let jobs = every.last().unwrap()["jobs"].as_array().unwrap().len();
    assert_eq!(jobs, 1, "{every:?}");
}

#[tokio::test]
async fn stopping_every_job_at_once_is_refused_on_a_machine() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();

    let said = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &json!({"op": "job", "action": "stop-all", "reason": "person", "change": change}),
    )
    .await;

    assert_eq!(said.last().unwrap()["code"], "platform", "{said:?}");
}

#[tokio::test]
async fn a_guest_that_keeps_jobs_declares_them() {
    let served = Served::start().await;

    let (controlling, _desktop) = served.control().await;

    assert!(
        controlling
            .declared
            .capabilities
            .iter()
            .any(|has| has == atlas_session::compatibility::JOBS)
    );
}

#[tokio::test]
async fn a_job_whose_supervisor_is_killed_from_outside_is_unknown_never_ended() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let started = job_start(&desktop, &Token::new(), &["/bin/sleep", "30"], 60_000).await;
    let supervisor = started["job"]["pid"].as_i64().unwrap() as i32;
    let id = started["job"]["id"].as_str().unwrap().to_owned();

    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(supervisor),
        nix::sys::signal::Signal::SIGKILL,
    )
    .unwrap();

    let mut shown = Value::Null;
    for _ in 0..100 {
        shown = job_shown(&desktop, &id).await;
        if shown["state"] != "running" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(shown["state"], "unknown", "{shown}");
    // What it left is not proved gone: the program, outside its supervisor.
    let _ = nix::sys::signal::killpg(
        nix::unistd::Pid::from_raw(supervisor),
        nix::sys::signal::Signal::SIGKILL,
    );
}

#[tokio::test]
async fn more_than_eight_jobs_run_at_once() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;

    let mut started = Vec::new();
    for _ in 0..10 {
        started.push(job_start(&desktop, &Token::new(), &["/bin/sleep", "30"], 60_000).await);
    }

    for (at, job) in started.iter().enumerate() {
        assert_eq!(job["job"]["state"], "running", "job {at}: {job}");
    }
}

/// A station's pairing record, in memory.
struct StationKept(std::sync::Mutex<Option<atlas_session::pairing::Enrolment>>);

impl atlas_session::pairing::StationRecords for StationKept {
    fn read(&self) -> Result<Option<atlas_session::pairing::Enrolment>> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn replace(
        &self,
        _expected: Option<&atlas_session::pairing::Enrolment>,
        record: &atlas_session::pairing::Enrolment,
    ) -> Result<()> {
        *self.0.lock().unwrap() = Some(record.clone());
        Ok(())
    }
}

/// The station finishing enrolment `change`, pending with `served`'s guest,
/// on a pairing connection.
async fn finishing(
    served: &Served,
    change: &Token,
) -> (
    Result<atlas_core::session::paired::Paired>,
    Arc<dyn atlas_session::pairing::StationRecords>,
) {
    let pending = atlas_session::pairing::Enrolment::Pending {
        change: change.clone(),
        guest: served.guest_key,
    };
    let records: Arc<dyn atlas_session::pairing::StationRecords> =
        Arc::new(StationKept(std::sync::Mutex::new(Some(pending))));
    let (station_end, guest_end, _cut) = served.link.connect();
    served
        .connections
        .send(framed(Purpose::Pairing, Box::new(guest_end)))
        .unwrap();
    let finished = atlas_session::pairing::station_completes(
        station_end,
        &served.station,
        &served.desktop,
        change,
        &records,
    )
    .await;
    (finished, records)
}

#[tokio::test]
async fn a_station_whose_pairing_ack_was_lost_finishes_the_committed_pairing_and_no_other() {
    let served = Served::start().await;
    let enrolment = served.machine.paired.enrolment.clone();
    served
        .machine
        .paired
        .pairing
        .commit(served.station.public(), &enrolment)
        .unwrap();

    let (finished, records) = finishing(&served, &enrolment).await;
    assert!(finished.is_ok(), "{finished:?}");
    assert!(matches!(
        records.read().unwrap(),
        Some(atlas_session::pairing::Enrolment::Paired(_))
    ));

    let (other, _) = finishing(&served, &Token::new()).await;
    assert!(other.is_err(), "another enrolment finished: {other:?}");
}

#[tokio::test]
async fn a_guest_not_yet_seen_closed_answers_the_stations_reads_and_refuses_the_rest() {
    let served = Served::start().await;
    served
        .machine
        .seen_as(crate::daemon::facts::Posture::default());
    let (_controlling, desktop) = served.control().await;

    let read = ask(&desktop, LaneKind::Read, &QUICK_READ).await;
    assert_eq!(read.last().unwrap()["ok"], true, "{read:?}");
    let change = Token::new();
    let refused = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &json!({"op": "run", "argv": ["/usr/bin/true"], "change": change}),
    )
    .await;
    assert!(refused.is_empty(), "a change ran: {refused:?}");
}

#[tokio::test]
async fn a_machine_says_hello_as_itself_never_as_the_hidden_login() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;

    let said = ask(&desktop, LaneKind::Read, &json!({"op": "hello"})).await;

    let hello = said.last().unwrap();
    assert_eq!(hello["ok"], true, "{hello}");
    assert_eq!(hello["daemon"]["pid"], std::process::id(), "{hello}");
    let capabilities = hello["daemon"]["capabilities"].as_array().unwrap();
    assert!(
        capabilities.contains(&json!(atlas_session::compatibility::CHANGES)),
        "{hello}"
    );
    for helper_only in ["read", "rgb-stream", "helper-sound"] {
        assert!(!capabilities.contains(&json!(helper_only)), "{hello}");
    }
    for helper_only in ["captureStats", "pictureStats", "jobs"] {
        assert!(hello["daemon"].get(helper_only).is_none(), "{hello}");
    }
    assert_eq!(hello["machine"]["mode"], "machine", "{hello}");
    assert_eq!(
        hello["daemon"]["build"].as_str(),
        atlas_native::native::service::own_build().as_deref(),
        "{hello}"
    );
}

#[tokio::test]
async fn a_connection_that_never_says_what_it_is_for_holds_up_no_other_and_one_that_fails_ends_nothing()
 {
    let served = Served::start().await;
    served
        .connections
        .send(Box::pin(std::future::pending()))
        .unwrap();
    served
        .connections
        .send(Box::pin(std::future::ready(Err(
            io::ErrorKind::InvalidData.into(),
        ))))
        .unwrap();

    let (_controlling, desktop) = served.control().await;

    let read = ask(&desktop, LaneKind::Read, &QUICK_READ).await;
    assert_eq!(read.last().unwrap()["ok"], true, "{read:?}");
}

/// A station key kept in a file, for the live check below to reconnect with.
struct KeyFile(std::path::PathBuf);

impl atlas_session::keys::KeyStore for KeyFile {
    fn load(&self) -> Result<Option<atlas_session::keys::SecretKey>> {
        match std::fs::read(&self.0) {
            Ok(bytes) => Ok(<[u8; 32]>::try_from(bytes.as_slice())
                .ok()
                .map(atlas_session::keys::SecretKey::from_bytes)),
            Err(_) => Ok(None),
        }
    }

    fn save(&self, secret: &atlas_session::keys::SecretKey) -> Result<()> {
        atlas_core::files::write_private(&self.0, secret.as_bytes())
    }
}

/// The live guest named by `ATLAS_LIVE_*`, paired once and controlled:
/// its control session and its lanes.
async fn live() -> (Controlling, Desktop) {
    let variable = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
    let socket = std::path::PathBuf::from(variable("ATLAS_LIVE_STATION"));
    let desktop = DesktopId::parse(&variable("ATLAS_LIVE_DESKTOP")).unwrap();
    let enrolment = Token::parse(&variable("ATLAS_LIVE_ENROLMENT")).unwrap();
    let state = std::path::PathBuf::from(variable("ATLAS_LIVE_STATE"));
    std::fs::create_dir_all(&state).unwrap();
    let keys = Arc::new(atlas_session::keys::own_key(&KeyFile(state.join("station.key"))).unwrap());
    let guest_file = state.join("guest.key");
    let guest = match std::fs::read_to_string(&guest_file) {
        Ok(hex) => PeerKey::from_hex(hex.trim()).unwrap(),
        Err(_) => {
            let secret = PeerKey::from_hex(&variable("ATLAS_LIVE_SECRET")).unwrap();
            let secret = atlas_session::keys::PairingSecret::from_bytes(*secret.as_bytes());
            let records: Arc<dyn atlas_session::pairing::StationRecords> =
                Arc::new(StationKept(std::sync::Mutex::new(None)));
            let paired = atlas_session::pairing::station_pairs(
                reach(&socket, Purpose::Pairing).await,
                &keys,
                &secret,
                &desktop,
                &enrolment,
                &records,
            )
            .await
            .unwrap();
            std::fs::write(&guest_file, hex(paired.guest.as_bytes())).unwrap();
            println!("paired: guest uid {}, boot {}", paired.uid, paired.boot);
            paired.guest
        }
    };
    let controlling = station_control(
        reach(&socket, Purpose::Control).await,
        &keys,
        guest,
        &desktop,
    )
    .await
    .unwrap();
    let peers = Peers {
        desktop: desktop.clone(),
        own: keys.clone(),
        key: guest,
    };
    let lanes = Desktop::new(
        peers,
        controlling.generation,
        controlling.outbox.clone(),
        Box::new(SocketLanes(socket)),
    );

    (controlling, lanes)
}

/// Live, against a real guest through Atlas VM: pair over its station
/// socket with the secret its install handed over, unless paired already,
/// then go live and hear the guest's own hello over an authenticated lane.
/// Run by hand, `--ignored --nocapture`, with `ATLAS_LIVE_STATION` (the
/// station socket), `ATLAS_LIVE_SECRET` (hex), `ATLAS_LIVE_DESKTOP`,
/// `ATLAS_LIVE_ENROLMENT` and `ATLAS_LIVE_STATE` (a folder for the station's
/// key and the guest's, kept between runs); `ATLAS_LIVE_RUN` to run an
/// agent's change there too.
#[tokio::test]
#[ignore = "live: needs a real guest through Atlas VM"]
async fn live_a_station_pairs_with_a_real_guest_and_hears_its_own_hello() {
    let (controlling, lanes) = live().await;

    let said = ask(&lanes, LaneKind::Read, &json!({"op": "hello"})).await;

    let hello = said.last().unwrap();
    println!("hello: {hello}");
    assert_eq!(hello["ok"], true, "{hello}");
    // With `ATLAS_LIVE_RUN` set, once admitted and resumed (a Resume waits
    // for the guest's input service to be ready), an agent's change runs in
    // the guest as its account.
    if std::env::var_os("ATLAS_LIVE_RUN").is_some() {
        assert_eq!(hello["agents"]["admitted"], true, "{hello}");
        assert!(resumed(&controlling, &lanes).await, "agents stayed stopped");
        let change = Token::new();
        let ran = ask(
            &lanes,
            LaneKind::Change {
                change: change.clone(),
            },
            &json!({"op": "run", "argv": ["/usr/bin/id", "-un"], "change": change}),
        )
        .await;
        println!("ran: {ran:?}");
        assert_eq!(ran.last().unwrap()["ok"], true, "{ran:?}");
    }
}

#[tokio::test]
async fn an_update_asked_while_agents_may_act_is_refused_and_kept_refused() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    let request = json!({"op": "update", "staged": "/tmp/Atlas.app", "expect": "ab".repeat(32),
        "change": change});

    let first = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &request,
    )
    .await;
    let again = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &request,
    )
    .await;

    assert_eq!(first.last().unwrap()["ok"], false, "{first:?}");
    assert!(
        first.last().unwrap()["error"]
            .as_str()
            .unwrap()
            .contains("Stop agents first"),
        "{first:?}"
    );
    assert_eq!(again.last(), first.last(), "answered from what it came to");
}

/// A served guest with agents stopped, a tree staged for an update and then
/// swapped for another where it was placed, as code an agent started in the
/// guest could; the station's own tree set aside, to be put back.
struct Swapped {
    served: Served,
    _controlling: Controlling,
    desktop: Desktop,
    change: Token,
    /// The update of the station's stage, by the digest it was staged with.
    request: Value,
    placed: std::path::PathBuf,
    aside: (tempfile::TempDir, std::path::PathBuf),
}

impl Swapped {
    async fn new() -> Self {
        use crate::machine::stop::{Kept, Why};
        let served = Served::start().await;
        let (controlling, desktop) = served.control().await;
        controlling
            .outbox
            .say(atlas_session::control::Said::Stop)
            .unwrap();
        kept_as(&served, Kept::Stopped { why: Why::Person }).await;
        let (_source, tree) = tree_to_stage();
        let staged = stage_for(
            &desktop,
            &controlling.credit,
            &Token::new(),
            &tree,
            Sending::Whole,
            Some("update"),
        )
        .await;
        let staged = staged.last().unwrap().clone();
        assert_eq!(staged["ok"], true, "{staged}");
        let placed = std::path::PathBuf::from(staged["path"].as_str().unwrap());
        let folder = tempfile::tempdir().unwrap();
        let aside = folder.path().join("Tool.app");
        std::fs::rename(&placed, &aside).unwrap();
        let (_other, other) = tree_to_stage();
        std::fs::write(
            other.join("Contents/MacOS/tool"),
            b"#!/bin/sh\necho another build\n",
        )
        .unwrap();
        std::fs::rename(&other, &placed).unwrap();
        let change = Token::new();
        let request = json!({"op": "update", "staged": placed, "expect": staged["digest"],
            "change": change});
        Self {
            served,
            _controlling: controlling,
            desktop,
            change,
            request,
            placed,
            aside: (folder, aside),
        }
    }

    /// Ask the update on its change's lane: every line the guest said.
    async fn asked(&self) -> Vec<Value> {
        ask(
            &self.desktop,
            LaneKind::Change {
                change: self.change.clone(),
            },
            &self.request,
        )
        .await
    }

    /// Put the station's own tree back where it was placed.
    fn put_back(&self) {
        std::fs::remove_dir_all(&self.placed).unwrap();
        std::fs::rename(&self.aside.1, &self.placed).unwrap();
    }

    /// Whether nothing was kept for the installer, and what the change came
    /// to is kept as `reply`.
    fn never_installed_and_kept_as(&self, reply: &Value) {
        assert!(
            self.served.machine.paired.updates.all().unwrap().is_empty(),
            "nothing was kept for the installer"
        );
        assert!(
            matches!(
                self.served.changes.of(&self.change).unwrap(),
                Some(State::Done { reply: ref kept }) if kept == reply
            ),
            "{reply}"
        );
    }
}

/// Whether `reply` is the certain refusal of an update whose staged bundle
/// changed.
fn refused_changed(reply: &Value) -> bool {
    reply["ok"] == false && reply["update"] == "changed" && reply["uncertain"] != true
}

#[tokio::test]
async fn an_update_whose_staged_bundle_was_swapped_is_refused_changed_with_nothing_installed() {
    let swapped = Swapped::new().await;

    let first = swapped.asked().await;
    let again = swapped.asked().await;

    let refused = first.last().unwrap();
    assert!(refused_changed(refused), "{first:?}");
    assert_eq!(again.last(), first.last(), "answered from what it came to");
    swapped.never_installed_and_kept_as(refused);
}

#[tokio::test]
async fn an_asking_that_overlapped_a_changed_update_never_installs_the_bundle_put_back_after() {
    let swapped = Swapped::new().await;
    let pause = super::update::pauses::hold(&swapped.change);
    let first_answered = tokio::sync::Notify::new();
    let second_may_ask = tokio::sync::Notify::new();

    let (first, second, ()) = tokio::join!(
        async {
            let first = swapped.asked().await;
            first_answered.notify_one();
            first
        },
        async {
            second_may_ask.notified().await;
            swapped.asked().await
        },
        async {
            // The first has kept the change as asked and waits before the
            // admission; the second reads it only asked, and waits there too.
            pause.arrived.acquire().await.unwrap().forget();
            second_may_ask.notify_one();
            pause.arrived.acquire().await.unwrap().forget();
            pause.going.add_permits(1);
            first_answered.notified().await;
            // The station's own bundle back in place before the second goes.
            swapped.put_back();
            pause.going.add_permits(1);
        },
    );

    let refused = first.last().unwrap();
    assert!(refused_changed(refused), "{first:?}");
    assert_eq!(
        second.last(),
        first.last(),
        "the overlapping asking: {second:?}"
    );
    swapped.never_installed_and_kept_as(refused);
}

#[tokio::test]
async fn a_changed_refusal_that_could_not_be_kept_is_said_uncertain_and_a_retry_never_installs() {
    use std::os::unix::fs::PermissionsExt;
    let swapped = Swapped::new().await;
    let records = swapped.served.records.path().to_owned();
    let pause = super::update::pauses::hold(&swapped.change);

    let (first, ()) = tokio::join!(swapped.asked(), async {
        // Kept as asked; from here nothing more is written to the records.
        pause.arrived.acquire().await.unwrap().forget();
        std::fs::set_permissions(&records, std::fs::Permissions::from_mode(0o500)).unwrap();
        pause.going.add_permits(1);
    });
    std::fs::set_permissions(&records, std::fs::Permissions::from_mode(0o700)).unwrap();
    swapped.put_back();
    pause.going.add_permits(2);
    let retried = swapped.asked().await;
    let again = swapped.asked().await;

    let unkept = first.last().unwrap();
    assert_eq!(unkept["ok"], false, "{first:?}");
    assert_eq!(unkept["uncertain"], true, "{first:?}");
    let refused = retried.last().unwrap();
    assert!(refused_changed(refused), "{retried:?}");
    assert_eq!(
        again.last(),
        retried.last(),
        "answered from what it came to"
    );
    swapped.never_installed_and_kept_as(refused);
}

/// Void the change `change` on its own lane: every line the guest said.
async fn voided(desktop: &Desktop, change: &Token) -> Vec<Value> {
    ask(
        desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &json!({"op": "void", "change": change}),
    )
    .await
}

#[tokio::test]
async fn a_change_never_asked_is_voided_for_good_and_no_stage_or_update_under_its_name_is_taken() {
    use crate::machine::stop::{Kept, Why};
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    kept_as(&served, Kept::Stopped { why: Why::Person }).await;
    let (_source, tree) = tree_to_stage();
    let (stage, update) = (Token::new(), Token::new());

    let stage_voided = voided(&desktop, &stage).await;
    let update_voided = voided(&desktop, &update).await;
    let again = voided(&desktop, &stage).await;
    let staged = stage_for(
        &desktop,
        &controlling.credit,
        &stage,
        &tree,
        Sending::Whole,
        Some("update"),
    )
    .await;
    let asked = ask(
        &desktop,
        LaneKind::Change {
            change: update.clone(),
        },
        &json!({"op": "update", "staged": "/tmp/Atlas.app", "expect": "ab".repeat(32),
            "change": update}),
    )
    .await;

    for said in [&stage_voided, &update_voided, &again] {
        assert_eq!(
            said.last().unwrap(),
            &json!({"ok": true, "op": "void", "voided": true}),
            "{said:?}"
        );
    }
    assert_eq!(staged.last().unwrap()["code"], "bad-request", "{staged:?}");
    assert_eq!(staged.len(), 1, "never told to send its bytes");
    assert!(!copies(&served).join(stage.as_str()).exists());
    assert_eq!(asked.last().unwrap()["code"], "bad-request", "{asked:?}");
    assert!(served.machine.paired.updates.all().unwrap().is_empty());
}

#[tokio::test]
async fn a_voided_change_stays_retired_after_its_settlement_and_a_restart() {
    use crate::machine::stop::{Kept, Why};
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let change = Token::new();
    voided(&desktop, &change).await;

    controlling
        .outbox
        .say(atlas_session::control::Said::Settled {
            changes: vec![change.clone()],
        })
        .unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(
        matches!(
            served.changes.of(&change).unwrap(),
            Some(State::Done { .. })
        ),
        "kept once settled"
    );
    let Served { records, vault, .. } = served;
    let changes = Arc::new(Changes::new(records.path(), vault.clone()));
    let restarted = Served::on((records, vault, changes)).await;
    let (controlling, desktop) = restarted.control().await;
    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    kept_as(&restarted, Kept::Stopped { why: Why::Person }).await;
    let (_source, tree) = tree_to_stage();
    let staged = stage_for(
        &desktop,
        &controlling.credit,
        &change,
        &tree,
        Sending::Whole,
        Some("update"),
    )
    .await;
    let updated = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &json!({"op": "update", "staged": "/tmp/Atlas.app", "expect": "ab".repeat(32),
            "change": change}),
    )
    .await;

    assert!(
        !controlling.unsettled.contains(&change),
        "never named to settle again"
    );
    assert_eq!(staged.last().unwrap()["code"], "bad-request", "{staged:?}");
    assert_eq!(
        updated.last().unwrap()["code"],
        "bad-request",
        "{updated:?}"
    );
    assert!(restarted.machine.paired.updates.all().unwrap().is_empty());
}

#[tokio::test]
async fn past_its_bound_a_guest_refuses_another_void_in_words_and_forgets_none() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let kept = json!({"ok": true, "op": "void", "voided": true});
    for _ in 0..crate::machine::changes::VOIDS {
        let change = Token::new();
        served
            .changes
            .ask(&change, "void", &json!({"op": "void", "change": change}))
            .unwrap();
        served.changes.done(&change, &kept).unwrap();
    }

    let refused = voided(&desktop, &Token::new()).await;

    let refused = refused.last().unwrap();
    assert_eq!(refused["code"], "busy", "{refused}");
    assert_eq!(
        refused["error"],
        "This desktop keeps as many voided changes as it can, so this one is not voided."
    );
    assert_eq!(
        served.changes.voided().unwrap(),
        crate::machine::changes::VOIDS
    );
}

#[tokio::test]
async fn a_change_asked_before_is_never_voided_and_keeps_what_it_came_to() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    let request = json!({"op": "update", "staged": "/tmp/Atlas.app", "expect": "ab".repeat(32),
        "change": change});
    let first = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &request,
    )
    .await;

    let void = voided(&desktop, &change).await;

    let refused = void.last().unwrap();
    assert_eq!(refused["ok"], false, "{void:?}");
    assert_eq!(refused["code"], "bad-request", "{void:?}");
    assert_ne!(refused["uncertain"], true, "{void:?}");
    assert!(
        matches!(served.changes.of(&change).unwrap(), Some(State::Done { reply }) if Some(&reply) == first.last())
    );
}

#[tokio::test]
async fn an_update_left_unresolved_holds_every_resume() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    for _ in 0..50 {
        if refused_as_stopped(&desktop).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let update = crate::machine::update::Update {
        change: Token::new(),
        source: "/tmp/Atlas.app".into(),
        manifest: None,
        transaction: Token::new(),
        install: Token::new(),
        release: Token::new(),
        input: crate::machine::update::Health::Ready,
        capture: crate::machine::update::Health::Ready,
        phase: crate::machine::update::Phase::Asked,
        why: None,
        published: false,
    };
    served
        .machine
        .paired
        .updates
        .keep(|_| Some(vec![update]))
        .unwrap();
    // As a daemon started on this record would take it.
    served.machine.gate.end_admission(true);

    assert!(
        !resumed(&controlling, &desktop).await,
        "a Resume passed an unresolved update"
    );
}

/// Live, against a real guest through Atlas VM, paired as the test above
/// leaves it: agents stopped, the Atlas.app at `ATLAS_LIVE_BUNDLE` staged
/// into the guest, and its update asked, then followed across the guest
/// daemon's own restart until it settles. Run by hand, `--ignored
/// --nocapture`, with the variables above and `ATLAS_LIVE_BUNDLE`.
#[tokio::test]
#[ignore = "live: needs a real guest through Atlas VM"]
async fn live_a_real_guest_updates_its_atlas_and_settles_the_change() {
    let bundle = std::path::PathBuf::from(std::env::var("ATLAS_LIVE_BUNDLE").unwrap());
    let (controlling, lanes) = live().await;
    controlling
        .outbox
        .say(atlas_session::control::Said::Stop)
        .unwrap();
    for _ in 0..100 {
        if refused_as_stopped(&lanes).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    // Staged for the update, which a Stop never holds.
    let staged = stage_for(
        &lanes,
        &controlling.credit,
        &Token::new(),
        &bundle,
        Sending::Whole,
        Some("update"),
    )
    .await;
    let staged = staged.last().unwrap().clone();
    println!("staged: {staged}");
    assert_eq!(staged["ok"], true, "{staged}");
    let change = Token::new();
    let asked = ask(
        &lanes,
        LaneKind::Change {
            change: change.clone(),
        },
        &json!({"op": "update", "staged": staged["path"], "expect": staged["digest"],
            "change": change}),
    )
    .await;
    println!("change: {change}");
    println!("asked: {asked:?}");
    assert_eq!(asked.last().unwrap()["ok"], true, "{asked:?}");
    drop((controlling, lanes));
    // Followed across the daemon's restart, a new session each time.
    for _ in 0..90 {
        tokio::time::sleep(Duration::from_secs(10)).await;
        // Its own task, so a guest still starting fails only this try.
        let Ok(Ok((_controlling, lanes))) =
            tokio::time::timeout(Duration::from_secs(20), tokio::spawn(live())).await
        else {
            println!("no session yet");
            continue;
        };
        let outcome = ask(
            &lanes,
            LaneKind::Read,
            &json!({"op": "outcome", "change": change}),
        )
        .await;
        let hello = ask(&lanes, LaneKind::Read, &json!({"op": "hello"})).await;
        let (outcome, hello) = (outcome.last().cloned(), hello.last().cloned());
        println!(
            "outcome: {outcome:?}; daemon: {}",
            hello.map_or(Value::Null, |hello| hello["daemon"].clone())
        );
        if outcome.is_some_and(|outcome| {
            outcome
                .get("reply")
                .is_some_and(|reply| reply.get("update").is_some())
        }) {
            return;
        }
    }
    panic!("the update never settled");
}

/// The guest's own hello, on a read lane of `desktop`.
async fn hello_of(desktop: &Desktop) -> Value {
    let replies = ask(desktop, LaneKind::Read, &json!({"op": "hello"})).await;
    replies.last().cloned().expect("a hello")
}

/// Say `said` on `controlling`, and what the Stop or Resume numbered `seq`
/// came to, once answered.
async fn answered(
    controlling: &Controlling,
    said: atlas_session::control::Said,
    seq: u64,
) -> atlas_session::control::Outcome {
    controlling.outbox.say(said).unwrap();
    tokio::time::timeout(Duration::from_secs(20), controlling.heard.applied(seq))
        .await
        .expect("an answer")
}

/// Wait until no update holds a Resume back: the guest has read its
/// updates' record.
async fn updates_read(served: &Served) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while served.machine.gate.resume().is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the updates read");
}

#[tokio::test]
async fn a_numbered_stop_is_answered_stopped_once_the_work_it_ended_has_ended() {
    use atlas_session::control::{Outcome, Said};
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let (_lines, group) = sleeping(&desktop).await;

    let outcome = answered(&controlling, Said::Halt { seq: 1 }, 1).await;

    assert_eq!(outcome, Outcome::Stopped);
    assert!(nix::sys::signal::killpg(group, None).is_err(), "still runs");
    assert!(!served.machine.daemon.keepers.keeping());
    assert_eq!(
        served.machine.paired.stop.kept().unwrap(),
        crate::machine::stop::Kept::Stopped {
            why: crate::machine::stop::Why::Person
        }
    );
}

#[tokio::test]
async fn a_numbered_resume_is_answered_resumed_once_agents_are_admitted() {
    use atlas_session::control::{Outcome, Said};
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    updates_read(&served).await;
    assert_eq!(
        answered(&controlling, Said::Halt { seq: 1 }, 1).await,
        Outcome::Stopped
    );
    assert!(refused_as_stopped(&desktop).await);

    let outcome = answered(
        &controlling,
        Said::Lift {
            seq: 2,
            change: None,
            only: None,
        },
        2,
    )
    .await;

    assert_eq!(outcome, Outcome::Resumed);
    assert!(!served.machine.daemon.halted.borrow().halted);
    assert_eq!(
        served.machine.paired.stop.kept().unwrap(),
        crate::machine::stop::Kept::Clear
    );
    assert!(!refused_as_stopped(&desktop).await);
}

#[tokio::test]
async fn a_numbered_resume_while_input_is_not_ready_is_refused_for_input() {
    use atlas_session::control::{Outcome, Refusal, Said};
    // An input service that never starts.
    let folder = tempfile::tempdir().unwrap();
    let input = crate::machine::input::Input::start(
        crate::machine::input::Starter::new("/nonexistent/atlas".into(), Vec::new()),
        folder.path().to_owned(),
    );
    let served = Served::with_input(records(), Some(input)).await;
    let (controlling, desktop) = served.control().await;
    updates_read(&served).await;
    assert_eq!(
        answered(&controlling, Said::Halt { seq: 1 }, 1).await,
        Outcome::Stopped
    );

    let outcome = answered(
        &controlling,
        Said::Lift {
            seq: 2,
            change: None,
            only: None,
        },
        2,
    )
    .await;

    assert_eq!(
        outcome,
        Outcome::Refused {
            why: Refusal::Input
        }
    );
    assert!(refused_as_stopped(&desktop).await);
}

#[tokio::test]
async fn a_numbered_resume_whose_last_checks_put_the_stop_back_is_never_answered_resumed() {
    use crate::machine::stop::{Kept, Why};
    use atlas_session::control::{Outcome, Refusal, Said};
    let served = Served::start().await;
    let (controlling, _desktop) = served.control().await;
    updates_read(&served).await;
    assert_eq!(
        answered(&controlling, Said::Halt { seq: 1 }, 1).await,
        Outcome::Stopped
    );
    served.machine.halting.reopening.send_replace(false);
    controlling
        .outbox
        .say(Said::Lift {
            seq: 2,
            change: None,
            only: None,
        })
        .unwrap();
    kept_as(&served, Kept::Clear).await;

    // Work not known to have ended turns up between the disk and reopening.
    served.machine.daemon.keepers.orphans(true);
    served.machine.halting.reopening.send_replace(true);

    let outcome = tokio::time::timeout(Duration::from_secs(20), controlling.heard.applied(2))
        .await
        .expect("an answer");
    assert_eq!(outcome, Outcome::Refused { why: Refusal::Work });
    assert!(served.machine.daemon.halted.borrow().halted);
    assert_eq!(
        served.machine.paired.stop.kept().unwrap(),
        Kept::Stopped {
            why: Why::ControlLost
        }
    );
}

#[tokio::test]
async fn a_stop_that_comes_while_a_numbered_resume_reopens_is_answered_after_it_and_holds() {
    use crate::machine::stop::Kept;
    use atlas_session::control::{Outcome, Refusal, Said};
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    updates_read(&served).await;
    assert_eq!(
        answered(&controlling, Said::Halt { seq: 1 }, 1).await,
        Outcome::Stopped
    );
    served.machine.halting.reopening.send_replace(false);
    controlling
        .outbox
        .say(Said::Lift {
            seq: 2,
            change: None,
            only: None,
        })
        .unwrap();
    kept_as(&served, Kept::Clear).await;

    controlling.outbox.say(Said::Halt { seq: 3 }).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while served.machine.said.stops.load(SeqCst) < 2 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the Stop came");
    served.machine.halting.reopening.send_replace(true);

    assert_eq!(
        tokio::time::timeout(Duration::from_secs(20), controlling.heard.applied(3))
            .await
            .expect("an answer"),
        Outcome::Stopped
    );
    let answers = controlling.heard.applied.lock().unwrap().clone();
    assert_eq!(
        answers,
        [
            (1, Outcome::Stopped),
            (
                2,
                Outcome::Refused {
                    why: Refusal::LaterStop
                }
            ),
            (3, Outcome::Stopped),
        ]
    );
    assert!(matches!(
        served.machine.paired.stop.kept().unwrap(),
        Kept::Stopped { .. }
    ));
    assert!(refused_as_stopped(&desktop).await);
}

#[tokio::test]
async fn a_resume_and_a_stop_said_back_to_back_are_answered_in_order_and_leave_agents_stopped() {
    use atlas_session::control::{Outcome, Refusal, Said};
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    updates_read(&served).await;
    assert_eq!(
        answered(&controlling, Said::Halt { seq: 1 }, 1).await,
        Outcome::Stopped
    );

    controlling
        .outbox
        .say(Said::Lift {
            seq: 2,
            change: None,
            only: None,
        })
        .unwrap();
    let last = answered(&controlling, Said::Halt { seq: 3 }, 3).await;

    assert_eq!(last, Outcome::Stopped);
    let answers = controlling.heard.applied.lock().unwrap().clone();
    let seqs: Vec<u64> = answers.iter().map(|(seq, _)| *seq).collect();
    assert_eq!(seqs, [1, 2, 3], "{answers:?}");
    assert!(
        matches!(
            answers[1].1,
            Outcome::Resumed
                | Outcome::Refused {
                    why: Refusal::LaterStop
                }
        ),
        "{answers:?}"
    );
    assert!(served.machine.daemon.halted.borrow().halted);
    assert!(matches!(
        served.machine.paired.stop.kept().unwrap(),
        crate::machine::stop::Kept::Stopped { .. }
    ));
    assert!(refused_as_stopped(&desktop).await);
}

#[tokio::test]
async fn a_generation_lost_during_a_numbered_resume_leaves_it_unanswered_and_agents_as_kept() {
    use crate::machine::stop::Kept;
    use atlas_session::control::{Outcome, Said};
    let served = Served::start().await;
    let (controlling, _desktop) = served.control().await;
    updates_read(&served).await;
    assert_eq!(
        answered(&controlling, Said::Halt { seq: 1 }, 1).await,
        Outcome::Stopped
    );
    served.machine.halting.reopening.send_replace(false);
    controlling
        .outbox
        .say(Said::Lift {
            seq: 2,
            change: None,
            only: None,
        })
        .unwrap();
    kept_as(&served, Kept::Clear).await;

    served.link.set(Conditions {
        partitioned: true,
        ..Conditions::default()
    });
    served.clock.advance(atlas_session::authority::LEASE * 2);
    tokio::time::timeout(Duration::from_secs(5), async {
        while served.retired().is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the generation lapsed");
    served.machine.halting.reopening.send_replace(true);
    served.link.set(Conditions::default());

    kept_as(
        &served,
        Kept::Stopped {
            why: crate::machine::stop::Why::ControlLost,
        },
    )
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let answers = controlling.heard.applied.lock().unwrap().clone();
    assert_eq!(
        answers,
        [(1, Outcome::Stopped)],
        "answered over a lost generation"
    );
    let (_controlling, desktop) = served.control().await;
    assert_eq!(hello_of(&desktop).await["stop"]["state"], "stopped");
    assert!(refused_as_stopped(&desktop).await);
}

#[tokio::test]
async fn the_hello_says_the_guests_stop_is_clear_kept_with_why_or_unknown() {
    use atlas_session::control::{Outcome, Said};
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;

    let clear = hello_of(&desktop).await;
    assert_eq!(
        answered(&controlling, Said::Halt { seq: 1 }, 1).await,
        Outcome::Stopped
    );
    let stopped = hello_of(&desktop).await;
    std::fs::write(served.records.path().join("stop"), b"{}").unwrap();
    let unknown = hello_of(&desktop).await;

    assert_eq!(clear["stop"]["state"], "clear");
    assert_eq!(clear["stop"]["epoch"]["stops"], 0);
    assert_eq!(clear["agents"]["stopped"], false);
    assert_eq!(stopped["stop"]["state"], "stopped");
    assert_eq!(stopped["stop"]["why"], "person");
    assert_eq!(
        stopped["stop"]["epoch"]["stops"], 1,
        "the person's Stop taken in"
    );
    assert_eq!(
        stopped["stop"]["epoch"]["run"],
        clear["stop"]["epoch"]["run"]
    );
    assert_eq!(stopped["agents"]["stopped"], true);
    assert_eq!(
        unknown["stop"],
        json!({"state": "unknown"}),
        "no epoch for a Stop not known"
    );
}

#[tokio::test]
async fn the_hello_says_work_runs_while_a_command_runs_and_none_once_it_ended() {
    use atlas_session::control::{Outcome, Said};
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    let idle = hello_of(&desktop).await;
    let (_lines, _group) = sleeping(&desktop).await;

    let running = hello_of(&desktop).await;
    assert_eq!(
        answered(&controlling, Said::Halt { seq: 1 }, 1).await,
        Outcome::Stopped
    );
    let ended = hello_of(&desktop).await;

    assert_eq!(
        idle["work"],
        json!({"state": "none", "jobs": 0, "changes": 0, "supervisors": 0})
    );
    assert_eq!(running["work"]["state"], "running", "{running}");
    assert_eq!(running["work"]["changes"], 1, "{running}");
    assert_eq!(ended["work"]["state"], "none", "{ended}");
}

#[tokio::test]
async fn the_hello_says_work_left_behind_not_known_to_have_ended_runs() {
    let (records, _left) = left_behind(None);
    let served = Served::on(records).await;
    let (_controlling, desktop) = served.control().await;

    let hello = hello_of(&desktop).await;

    assert_eq!(hello["work"]["state"], "running", "{hello}");
    assert_eq!(hello["work"]["supervisors"], 1, "{hello}");
}

#[tokio::test]
async fn the_hello_says_work_is_unknown_when_its_supervisors_cannot_be_told() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    std::fs::write(
        served
            .records
            .path()
            .join("supervisors")
            .join("processes.json"),
        b"{}",
    )
    .unwrap();

    let hello = hello_of(&desktop).await;

    assert_eq!(hello["work"]["state"], "unknown", "{hello}");
    assert_eq!(hello["work"]["supervisors"], "unknown", "{hello}");
}

/// Against a real guest, as [`live_a_station_pairs_with_a_real_guest_and_hears_its_own_hello`]
/// reaches one: a numbered Stop and a numbered Resume, each answered by the
/// guest once applied, and its hello's Stop and work report around them.
/// Run with `cargo test -p atlas-daemon --lib live_a_real_guest_answers -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "live: needs a real guest through Atlas VM"]
async fn live_a_real_guest_answers_a_numbered_stop_and_resume_once_applied() {
    let (controlling, lanes) = live().await;
    assert!(
        controlling
            .declared
            .capabilities
            .iter()
            .any(|has| has == atlas_session::compatibility::ACKNOWLEDGED),
        "{:?}",
        controlling.declared
    );
    let report = |said: Vec<Value>| {
        let hello = said.last().cloned().unwrap_or(Value::Null);
        json!({"stop": hello["stop"], "work": hello["work"], "agents": hello["agents"]})
    };
    println!(
        "before: {}",
        report(ask(&lanes, LaneKind::Read, &json!({"op": "hello"})).await)
    );

    controlling
        .outbox
        .say(atlas_session::control::Said::Halt { seq: 1 })
        .unwrap();
    let stopped = tokio::time::timeout(Duration::from_secs(30), controlling.heard.applied(1))
        .await
        .unwrap();
    println!("halt 1: {stopped:?}");
    println!(
        "stopped: {}",
        report(ask(&lanes, LaneKind::Read, &json!({"op": "hello"})).await)
    );

    controlling
        .outbox
        .say(atlas_session::control::Said::Lift {
            seq: 2,
            change: None,
            only: None,
        })
        .unwrap();
    let lifted = tokio::time::timeout(Duration::from_secs(60), controlling.heard.applied(2))
        .await
        .unwrap();
    println!("lift 2: {lifted:?}");
    println!(
        "after: {}",
        report(ask(&lanes, LaneKind::Read, &json!({"op": "hello"})).await)
    );
}

#[tokio::test]
async fn work_handed_to_recovery_while_the_hello_reads_it_is_never_said_to_be_none() {
    use crate::{daemon::facts::Work, machine::processes::Supervised};
    let served = Served::start().await;
    let (_controlling, _desktop) = served.control().await;
    let daemon = served.machine.daemon.clone();
    let supervisor = atlas_core::process::Instance::new(100_501, [1, 0]);
    daemon
        .supervising
        .as_ref()
        .unwrap()
        .kept
        .add(Supervised {
            boot: atlas_core::process::boot().unwrap(),
            generation: atlas_session::generation::Generation(1),
            supervisor,
            change: None,
            job: None,
        })
        .unwrap();
    daemon.keepers.hold(supervisor);
    let held = work_scanned_then(&daemon, None, || {});
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let handing = {
        let (keepers, barrier) = (daemon.keepers.clone(), barrier.clone());
        std::thread::spawn(move || {
            barrier.wait();
            keepers.leave_to_recovery(&supervisor);
            barrier.wait();
        })
    };

    // Handed over after the record was read, before the keepers are.
    let handed = work_scanned_then(&daemon, None, || {
        barrier.wait();
        barrier.wait();
    });

    handing.join().unwrap();
    assert_eq!(
        held,
        Work {
            jobs: Some(0),
            changes: Some(1),
            supervisors: Some(0),
        }
    );
    assert_eq!(
        handed,
        Work {
            jobs: Some(0),
            changes: Some(0),
            supervisors: None,
        }
    );
}

#[tokio::test]
async fn a_numbered_resume_while_the_guest_is_open_or_unknown_is_refused_and_keeps_the_stop() {
    use crate::{
        daemon::facts::Posture,
        machine::stop::{Kept, Why},
    };
    use atlas_session::control::{Outcome, Refusal, Said};
    let remote_login = Posture {
        remote_login: Some(true),
        admin: Some(false),
    };
    let admin = Posture {
        remote_login: Some(false),
        admin: Some(true),
    };
    let unknown = Posture::default();
    for posture in [remote_login, admin, unknown] {
        let served = Served::start().await;
        let (controlling, _desktop) = served.control().await;
        updates_read(&served).await;
        assert_eq!(
            answered(&controlling, Said::Halt { seq: 1 }, 1).await,
            Outcome::Stopped
        );
        served.machine.seen_as(posture);

        let outcome = answered(
            &controlling,
            Said::Lift {
                seq: 2,
                change: None,
                only: None,
            },
            2,
        )
        .await;

        assert_eq!(
            outcome,
            Outcome::Refused {
                why: Refusal::Posture
            },
            "{posture:?}"
        );
        assert!(served.machine.daemon.halted.borrow().halted, "{posture:?}");
        assert_eq!(
            served.machine.paired.stop.kept().unwrap(),
            Kept::Stopped { why: Why::Person },
            "{posture:?}"
        );
    }
}

#[tokio::test]
async fn an_unnumbered_resume_lifts_the_stop_whatever_the_guests_posture_as_before() {
    use crate::machine::stop::{Kept, Why};
    use atlas_session::control::Said;
    let served = Served::start().await;
    let (controlling, _desktop) = served.control().await;
    updates_read(&served).await;
    served.machine.seen_as(crate::daemon::facts::Posture {
        remote_login: Some(true),
        admin: Some(false),
    });
    controlling.outbox.say(Said::Stop).unwrap();
    kept_as(&served, Kept::Stopped { why: Why::Person }).await;

    controlling.outbox.say(Said::Resume).unwrap();

    kept_as(&served, Kept::Clear).await;
}

#[tokio::test]
async fn a_numbered_resume_whose_guest_opens_before_it_reopens_puts_the_stop_back_for_posture() {
    use crate::{
        daemon::facts::Posture,
        machine::stop::{Kept, Why},
    };
    use atlas_session::control::{Outcome, Refusal, Said};
    let open = Posture {
        remote_login: Some(true),
        admin: Some(false),
    };
    for posture in [open, Posture::default()] {
        let served = Served::start().await;
        let (controlling, _desktop) = served.control().await;
        updates_read(&served).await;
        assert_eq!(
            answered(&controlling, Said::Halt { seq: 1 }, 1).await,
            Outcome::Stopped
        );
        served.machine.halting.reopening.send_replace(false);
        controlling
            .outbox
            .say(Said::Lift {
                seq: 2,
                change: None,
                only: None,
            })
            .unwrap();
        kept_as(&served, Kept::Clear).await;

        // Seen open, or not to be told, after the Stop was lifted on disk.
        served.machine.seen_as(posture);
        served.machine.halting.reopening.send_replace(true);

        let outcome = tokio::time::timeout(Duration::from_secs(20), controlling.heard.applied(2))
            .await
            .expect("an answer");
        assert_eq!(
            outcome,
            Outcome::Refused {
                why: Refusal::Posture
            },
            "{posture:?}"
        );
        assert!(served.machine.daemon.halted.borrow().halted, "{posture:?}");
        assert_eq!(
            served.machine.paired.stop.kept().unwrap(),
            Kept::Stopped {
                why: Why::ControlLost
            },
            "{posture:?}"
        );
    }
}

/// A guest's records with `change`, a command, kept as intended by a
/// daemon that died, and the supervisor it started for it if `supervised`,
/// its PID one no process can have.
fn left_intended(
    change: &Token,
    supervised: bool,
) -> (Records, Option<crate::machine::processes::Supervised>) {
    let records = records();
    let request = json!({"op": "run", "argv": ["/usr/bin/true"], "change": change});
    records.2.ask(change, "run", &request).unwrap();
    let supervising = supervising(&records.0, &records.1);
    let supervisor = supervised.then(|| crate::machine::processes::Supervised {
        boot: atlas_core::process::boot().unwrap(),
        generation: atlas_session::generation::Generation(1),
        supervisor: atlas_core::process::Instance::new(100_501, [1, 0]),
        change: Some(change.clone()),
        job: None,
    });
    if let Some(supervisor) = &supervisor {
        supervising.kept.add(supervisor.clone()).unwrap();
    }
    (records, supervisor)
}

/// What the guest answers of `change` when asked what it came to.
async fn outcome_of(desktop: &Desktop, change: &Token) -> Value {
    let asked = ask(
        desktop,
        LaneKind::Read,
        &json!({"op": "outcome", "change": change}),
    )
    .await;
    asked[0].clone()
}

#[tokio::test]
async fn a_command_cut_before_its_supervisor_is_named_ended_at_the_hello_and_when_asked() {
    let change = Token::new();
    let (records, _) = left_intended(&change, false);

    let served = Served::on(records).await;
    let (controlling, desktop) = served.control().await;
    let answered = outcome_of(&desktop, &change).await;

    assert!(
        controlling
            .declared
            .capabilities
            .iter()
            .any(|declared| declared == atlas_session::compatibility::ENDED),
        "{:?}",
        controlling.declared
    );
    assert_eq!(controlling.unsettled, std::slice::from_ref(&change));
    assert_eq!(answered["outcome"], "done", "{answered}");
    assert_eq!(answered["reply"]["ended"], true, "{answered}");
    assert_eq!(answered["reply"]["uncertain"], true);
}

#[tokio::test]
async fn a_command_whose_supervisor_left_no_proof_stays_unknown_until_its_work_is_proven_ended() {
    let change = Token::new();
    let (records, supervisor) = left_intended(&change, true);
    let supervisor = supervisor.unwrap();
    let proofs = records.0.path().join("supervisors/proofs");

    let served = Served::on(records).await;
    let (controlling, desktop) = served.control().await;
    let before = outcome_of(&desktop, &change).await;
    crate::machine::supervise::proof::leave(
        &proofs,
        &supervisor.supervisor,
        crate::machine::supervise::ENDED,
    )
    .unwrap();
    let after = outcome_of(&desktop, &change).await;

    assert!(
        controlling.unsettled.is_empty(),
        "never named while unknown"
    );
    assert_eq!(before["outcome"], "unknown", "{before}");
    assert_eq!(after["outcome"], "done", "{after}");
    assert_eq!(after["reply"]["ended"], true, "{after}");
}

#[tokio::test]
async fn a_command_still_running_is_never_answered_as_ended() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    let opened = desktop
        .open(LaneKind::Change {
            change: change.clone(),
        })
        .await
        .unwrap();
    let mut stream = opened.stream;
    let mut line =
        serde_json::to_vec(&json!({"op": "run", "argv": ["/bin/sleep", "2"], "change": change}))
            .unwrap();
    line.push(b'\n');
    stream.write_all(&line).await.unwrap();
    stream.flush().await.unwrap();
    let running = tokio::spawn(async move {
        let mut lines = BufReader::new(stream).lines();
        let mut replies: Vec<Value> = Vec::new();
        while let Ok(Some(line)) = lines.next_line().await {
            replies.push(serde_json::from_str(&line).unwrap());
        }
        replies
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        while served.changes.of(&change).unwrap().is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("kept as intended");

    let asked = outcome_of(&desktop, &change).await;
    let replies = running.await.unwrap();

    assert_eq!(asked["outcome"], "unknown", "{asked}");
    assert_eq!(replies.last().unwrap()["exitCode"], 0, "{replies:?}");
    let Some(crate::machine::changes::State::Done { reply }) = served.changes.of(&change).unwrap()
    else {
        panic!("kept as done");
    };
    assert!(reply.get("ended").is_none(), "{reply}");
}

/// A guest's records with a job its daemon started, its supervisor's PID
/// one no process can have and no proof of its end left yet, and a stop of
/// it, `stop`, kept as intended by that daemon before it died: its request
/// kept beside it unless `older`, as a guest from before keeps none.
fn left_stopping(stop: &Token, older: bool) -> (Records, crate::machine::processes::Supervised) {
    let records = records();
    let (started, id) = (Token::new(), atlas_core::protocol::JobId::new());
    let supervising = supervising(&records.0, &records.1);
    let target = crate::machine::processes::Supervised {
        boot: atlas_core::process::boot().unwrap(),
        generation: atlas_session::generation::Generation(1),
        supervisor: atlas_core::process::Instance::new(100_502, [1, 0]),
        change: Some(started.clone()),
        job: Some(crate::machine::processes::JobRecord {
            id: id.clone(),
            name: "loop".into(),
            task: None,
            session: None,
            started_at: 0,
            ends_at: u64::MAX,
            change: started,
        }),
    };
    supervising.kept.add(target.clone()).unwrap();
    let request = json!({"op": "job", "action": "stop", "id": id,
        "expect": {"boot": target.boot, "pid": 100_502, "start": [1, 0], "pgid": 100_502},
        "graceMs": 2000, "change": stop});
    records.2.ask(stop, "job", &request).unwrap();
    if older {
        std::fs::remove_file(records.0.path().join(format!("{stop}.asked"))).unwrap();
    }
    (records, target)
}

#[tokio::test]
async fn a_job_stop_a_daemon_left_unresolved_is_ended_only_once_its_targets_work_is_proven_ended() {
    let stop = Token::new();
    let (records, target) = left_stopping(&stop, false);
    let proofs = records.0.path().join("supervisors/proofs");

    let served = Served::on(records).await;
    let (controlling, desktop) = served.control().await;
    let before = outcome_of(&desktop, &stop).await;
    crate::machine::supervise::proof::leave(
        &proofs,
        &target.supervisor,
        crate::machine::supervise::ENDED,
    )
    .unwrap();
    let after = outcome_of(&desktop, &stop).await;

    assert!(
        controlling.unsettled.is_empty(),
        "no supervisor names the stop, and that proves nothing"
    );
    assert_eq!(before["outcome"], "unknown", "{before}");
    assert_eq!(after["outcome"], "done", "{after}");
    assert_eq!(after["reply"]["ended"], true, "{after}");
}

#[tokio::test]
async fn a_job_change_a_guest_from_before_kept_without_its_request_stays_unknown() {
    let stop = Token::new();
    let (records, target) = left_stopping(&stop, true);
    let proofs = records.0.path().join("supervisors/proofs");
    crate::machine::supervise::proof::leave(
        &proofs,
        &target.supervisor,
        crate::machine::supervise::ENDED,
    )
    .unwrap();

    let served = Served::on(records).await;
    let (controlling, desktop) = served.control().await;
    let answered = outcome_of(&desktop, &stop).await;

    assert!(controlling.unsettled.is_empty());
    assert_eq!(answered["outcome"], "unknown", "{answered}");
}

#[tokio::test]
async fn a_job_start_cut_before_its_supervisor_is_named_is_ended_as_a_command_is() {
    let records = records();
    let start = Token::new();
    let request = json!({"op": "job", "action": "start", "argv": ["/bin/sleep", "30"],
        "lifetimeMs": 60_000, "uid": nix::unistd::getuid().as_raw(), "change": start});
    records.2.ask(&start, "job", &request).unwrap();

    let served = Served::on(records).await;
    let (controlling, desktop) = served.control().await;
    let answered = outcome_of(&desktop, &start).await;

    assert_eq!(controlling.unsettled, std::slice::from_ref(&start));
    assert_eq!(answered["reply"]["ended"], true, "{answered}");
}

#[tokio::test]
async fn a_job_change_keeps_its_request_beside_its_record() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();

    let started = job_start(&desktop, &change, &["/bin/sleep", "30"], 60_000).await;

    assert_eq!(started["job"]["state"], "running", "{started}");
    let kept = served.records.path().join(format!("{change}.asked"));
    let asked: Value = serde_json::from_slice(&std::fs::read(&kept).unwrap()).unwrap();
    assert_eq!(asked["action"], "start");
    assert_eq!(asked["change"], json!(change));
}

#[tokio::test]
async fn a_job_stop_whose_target_said_its_stop_began_stays_unknown_until_its_target_is_proven_done()
{
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let started = job_start(
        &desktop,
        &Token::new(),
        &["/bin/sh", "-c", "trap '' TERM; sleep 30"],
        60_000,
    )
    .await;
    let job = started["job"].clone();
    let id = job["id"].as_str().unwrap();
    let expect =
        json!({"boot": job["boot"], "pid": job["pid"], "start": job["start"], "pgid": job["pgid"]});
    let stop = |change: &Token| {
        json!({"op": "job", "action": "stop", "id": id, "expect": expect,
            "graceMs": 3000, "change": change})
    };
    // A stop whose daemon kept its intent and no more, beside one carried
    // out that the job's supervisor said began: the job ignores its TERM,
    // so it runs on until its KILL.
    let (unresolved, said) = (Token::new(), Token::new());
    served
        .changes
        .ask(&unresolved, "job", &stop(&unresolved))
        .unwrap();
    let begun = ask(
        &desktop,
        LaneKind::Change {
            change: said.clone(),
        },
        &stop(&said),
    )
    .await;

    let before = outcome_of(&desktop, &unresolved).await;
    let ended = job_ended(&desktop, id, Duration::from_secs(20)).await;
    let after = outcome_of(&desktop, &unresolved).await;

    assert_eq!(begun.last().unwrap()["signalled"], "SIGTERM", "{begun:?}");
    assert_eq!(before["outcome"], "unknown", "its stop began: {before}");
    assert_eq!(ended["state"], "ended", "{ended}");
    assert_eq!(after["outcome"], "done", "{after}");
    assert_eq!(after["reply"]["ended"], true, "{after}");
}

#[test]
fn a_machine_guest_serving_everything_declares_every_name_the_station_reads_in_order() {
    let everything = Serving {
        supervising: true,
        stages: true,
        input: true,
        mirrors: true,
        jobs: true,
        pictures: true,
    };

    assert_eq!(everything.declared(), atlas_session::compatibility::MACHINE);
    assert_eq!(
        Serving::default().declared(),
        [
            &atlas_session::compatibility::MACHINE[..5],
            &[
                atlas_session::compatibility::INSTALLED,
                atlas_session::compatibility::NATIVE_CHECK,
                atlas_session::compatibility::SETUP_SETTLED
            ]
        ]
        .concat()
    );
    assert!(
        !everything.serves(atlas_core::protocol::JOBS),
        "a helper's name"
    );
}

#[test]
fn a_machine_guest_declares_installed_v1_in_machines_order() {
    use atlas_session::compatibility::{INSTALLED, MACHINE, NATIVE_CHECK, PICTURES};
    let serving = Serving {
        pictures: true,
        ..Serving::default()
    };

    let declared = serving.declared();

    assert_eq!(MACHINE[MACHINE.len() - 3], INSTALLED);
    assert_eq!(
        declared[declared.len() - 4..declared.len() - 1],
        [PICTURES, INSTALLED, NATIVE_CHECK]
    );
    assert!(
        Serving::default().serves(INSTALLED),
        "whatever else it serves"
    );
}

#[test]
fn a_machine_guest_declares_native_check_v1_in_machines_order() {
    use atlas_session::compatibility::{INSTALLED, MACHINE, NATIVE_CHECK};

    let declared = Serving::default().declared();

    assert_eq!(MACHINE[MACHINE.len() - 2], NATIVE_CHECK);
    assert_eq!(
        declared[declared.len() - 3..declared.len() - 1],
        [INSTALLED, NATIVE_CHECK]
    );
    assert!(
        Serving::default().serves(NATIVE_CHECK),
        "whatever else it serves"
    );
}

#[test]
fn a_machine_guest_declares_setup_settled_v1_last_in_machines_order() {
    use atlas_session::compatibility::{MACHINE, NATIVE_CHECK, SETUP_SETTLED};

    let declared = Serving::default().declared();

    assert_eq!(MACHINE.last(), Some(&SETUP_SETTLED));
    assert_eq!(
        declared[declared.len() - 2..],
        [NATIVE_CHECK, SETUP_SETTLED]
    );
    assert!(
        Serving::default().serves(SETUP_SETTLED),
        "whatever else it serves"
    );
}

#[tokio::test]
async fn an_installed_read_says_which_named_apps_are_in_the_guests_applications_folder() {
    let (applications, home, elsewhere) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let own = home.path().join("Applications");
    std::fs::create_dir_all(applications.path().join("Firefox.app/Contents")).unwrap();
    // Where the guest's own Atlas installs an app.
    std::fs::create_dir_all(own.join("Probe.app/Contents")).unwrap();
    std::fs::create_dir(elsewhere.path().join("Safari.app")).unwrap();
    for linked in [applications.path().join("Fake.app"), own.join("Other.app")] {
        std::os::unix::fs::symlink(elsewhere.path().join("Safari.app"), linked).unwrap();
    }
    std::fs::write(applications.path().join("Notes.app"), b"a file").unwrap();
    let served = Served::looking_in(&[applications.path(), &own]).await;
    let (_controlling, desktop) = served.control().await;

    let replies = ask(
        &desktop,
        LaneKind::Read,
        &json!({"op": "installed",
            "names": ["Google Chrome", "Firefox", "Probe", "Fake", "Other", "Notes"]}),
    )
    .await;

    assert_eq!(
        replies.last().unwrap(),
        &json!({"ok": true, "op": "installed", "installed":
            {"Google Chrome": false, "Firefox": true, "Probe": true, "Fake": false,
                "Other": false, "Notes": false}}),
        "{replies:?}"
    );
}

#[tokio::test]
async fn a_native_read_of_a_canary_folder_is_answered_in_the_session_it_was_pinned_to() {
    use base64::Engine;
    let canary = std::path::PathBuf::from(format!(
        "/private/tmp/atlas-canary.{}",
        &atlas_core::files::token()[..12]
    ));
    std::fs::create_dir(&canary).unwrap();
    std::fs::set_permissions(&canary, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    std::fs::write(canary.join("state.json"), b"{\"pid\":7}").unwrap();
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let read = |session: Value| json!({"op": "native", "action": "files", "directory": canary, "session": session});

    let here = ask(
        &desktop,
        LaneKind::Read,
        &read(json!({"securitySessionId": 42, "displayId": 7})),
    )
    .await;
    let elsewhere = ask(
        &desktop,
        LaneKind::Read,
        &read(json!({"securitySessionId": 43, "displayId": 7})),
    )
    .await;
    let _ = std::fs::remove_dir_all(&canary);

    let files = &here.last().unwrap()["files"];
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(files["state.json"].as_str().unwrap())
            .unwrap(),
        b"{\"pid\":7}",
        "{here:?}"
    );
    assert_eq!(
        elsewhere.last().unwrap()["code"],
        "session-changed",
        "{elsewhere:?}"
    );
    assert!(elsewhere.last().unwrap().get("files").is_none());
}

#[test]
fn a_guest_looks_for_apps_in_this_macs_applications_folder_and_its_accounts_own() {
    let daemon = Daemon::new("Aqua".into(), synthetic, || true, own_session);

    assert_eq!(
        daemon.applications,
        atlas_core::apps::folders(atlas_core::config::home().ok().as_deref())
    );
    assert_eq!(daemon.applications.len(), 2, "{:?}", daemon.applications);
}

#[tokio::test]
async fn installed_names_with_a_slash_dot_dot_nul_or_too_many_are_refused_by_the_guest_before_anything_is_looked_at()
 {
    // A folder that is there but cannot be read: any look at it would say so.
    let unreadable = tempfile::tempdir().unwrap();
    std::fs::set_permissions(
        unreadable.path(),
        std::os::unix::fs::PermissionsExt::from_mode(0o000),
    )
    .unwrap();
    let served = Served::looking_in(&[unreadable.path()]).await;
    let (_controlling, desktop) = served.control().await;
    let seventeen: Vec<String> = (0..17).map(|app| format!("App {app}")).collect();

    for names in [
        json!(["../Users"]),
        json!([".."]),
        json!(["Fire\u{0}fox"]),
        json!(seventeen),
    ] {
        let replies = ask(
            &desktop,
            LaneKind::Read,
            &json!({"op": "installed", "names": names}),
        )
        .await;

        let refused = replies.last().unwrap();
        assert_eq!(refused["code"], "bad-request", "{names}: {refused}");
        assert!(
            refused["error"]
                .as_str()
                .unwrap()
                .starts_with("installed names apps as Applications lists them"),
            "{refused}"
        );
    }
    let looked = ask(
        &desktop,
        LaneKind::Read,
        &json!({"op": "installed", "names": ["Firefox"]}),
    )
    .await;
    std::fs::set_permissions(
        unreadable.path(),
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .unwrap();
    assert_eq!(looked.last().unwrap()["code"], "apps", "{looked:?}");
}

#[tokio::test]
async fn a_guests_read_hello_declares_what_its_control_hello_does() {
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;

    let hello = ask(&desktop, LaneKind::Read, &json!({"op": "hello"})).await;

    assert_eq!(
        hello.last().unwrap()["daemon"]["capabilities"],
        json!(controlling.declared.capabilities)
    );
    assert!(
        controlling
            .declared
            .capabilities
            .iter()
            .all(|declared| atlas_session::compatibility::MACHINE.contains(&declared.as_str())),
        "{:?}",
        controlling.declared
    );
}

/// The start of a stand-in worker's script that reads, as the real worker
/// does, the name its packet gave its refusal into `$name`.
const NAMED: &str =
    "name=$(/usr/bin/sed -E 's/.*\"refusal\":\"([0-9a-f]+)\".*/\\1/' \"$here/handed\")\n";

/// Have the guest's stand-in environment worker do `script`, as a shell
/// would, the next time it runs.
fn worker_does(served: &Served, script: &str) {
    std::fs::write(served.records.path().join("does"), script).unwrap();
}

/// A packet for a request of `operation`, as the station hands it.
fn packet(operation: &str) -> Value {
    json!({"version": 1,
        "expected": {"uid": 501, "capturePid": 321, "securitySessionId": 456, "displayId": 1,
            "width": 1920.0, "height": 1200.0},
        "request": {"operation": operation, "plan": {"id": "a1"}}})
}

/// The environment change `change` of `operation`, applying.
fn environment(change: &Token, operation: &str) -> Value {
    json!({"op": "environment", "apply": true, "packet": packet(operation), "change": change})
}

/// What `change` came to on the guest's disk.
fn kept_reply(served: &Served, change: &Token) -> Value {
    match served.changes.of(change).unwrap() {
        Some(crate::machine::changes::State::Done { reply }) => reply,
        other => panic!("{other:?}"),
    }
}

/// The PID the stand-in worker wrote to `pid` in the records' folder.
async fn worker_pid(served: &Served) -> i32 {
    let file = served.records.path().join("pid");
    for _ in 0..500 {
        if let Some(pid) = std::fs::read_to_string(&file)
            .ok()
            .and_then(|said| said.trim().parse().ok())
        {
            return pid;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the worker never started");
}

#[tokio::test]
async fn a_guest_runs_its_own_atlas_as_the_environment_worker_handed_the_packet_and_keeps_its_answer()
 {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    let answer = json!({"ok": true, "applied": true, "planId": "a1"});
    worker_does(&served, &format!("printf '%s\\n' '{answer}'\n"));
    let lane = || LaneKind::Change {
        change: change.clone(),
    };

    let replies = ask(&desktop, lane(), &environment(&change, "apply")).await;

    let reply = replies.last().unwrap();
    assert_eq!(
        *reply,
        json!({"ok": true, "op": "environment", "exitCode": 0, "result": answer}),
        "{replies:?}"
    );
    assert!(
        replies.iter().all(|said| said["event"] != "output"),
        "its answer goes only as what the change came to: {replies:?}"
    );
    let folder = served.records.path();
    let mut handed: Value =
        serde_json::from_slice(&std::fs::read(folder.join("handed")).unwrap()).unwrap();
    let refusal = handed.as_object_mut().unwrap().remove("refusal").unwrap();
    assert_eq!(
        handed,
        packet("apply"),
        "the packet whole, and a name added"
    );
    assert!(
        refusal.as_str().is_some_and(|name| name.len() >= 32),
        "{refusal}"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("words")).unwrap(),
        "environment-worker --machine --apply\n"
    );
    assert_eq!(kept_reply(&served, &change), *reply);
    let again = ask(&desktop, lane(), &environment(&change, "apply")).await;
    assert_eq!(again, std::slice::from_ref(reply));
}

#[tokio::test]
async fn a_read_of_the_environment_runs_its_worker_without_apply() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    worker_does(&served, "printf '{\"ok\":true,\"transactions\":[]}'\n");
    let mut request = environment(&change, "transactions");
    request["apply"] = json!(false);

    let replies = ask(&desktop, LaneKind::Change { change }, &request).await;

    assert_eq!(replies.last().unwrap()["result"]["ok"], true, "{replies:?}");
    assert_eq!(
        std::fs::read_to_string(served.records.path().join("words")).unwrap(),
        "environment-worker --machine\n"
    );
}

#[tokio::test]
async fn an_environment_worker_killed_once_it_started_leaves_its_change_unknown_until_its_work_is_proven_ended()
 {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    worker_does(&served, "echo $$ > \"$here/pid\"\nexec /bin/sleep 30\n");
    let request = environment(&change, "apply");

    let asking = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &request,
    );
    let killing = async {
        let pid = worker_pid(&served).await;
        nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), nix::sys::signal::SIGKILL).unwrap();
    };
    let (replies, ()) = tokio::join!(asking, killing);

    let reply = replies.last().unwrap();
    assert_eq!(reply["ok"], false, "{replies:?}");
    assert_eq!(reply["uncertain"], true, "{replies:?}");
    assert_eq!(kept_reply(&served, &change)["uncertain"], true);
    let outcome = ended_outcome(&desktop, &change).await;
    assert_eq!(outcome["outcome"], "done", "{outcome}");
    assert_eq!(outcome["reply"]["uncertain"], true, "{outcome}");
    assert_eq!(
        outcome["reply"]["ended"], true,
        "its supervisor is done: {outcome}"
    );
}

/// What `change` came to once it is answered as ended, or after 5 s.
async fn ended_outcome(desktop: &Desktop, change: &Token) -> Value {
    let mut outcome = outcome_of(desktop, change).await;
    for _ in 0..100 {
        if outcome["reply"]["ended"] == true {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        outcome = outcome_of(desktop, change).await;
    }
    outcome
}

#[tokio::test]
async fn an_environment_change_whose_station_went_with_its_worker_killed_is_never_answered_as_done()
{
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    worker_does(&served, "echo $$ > \"$here/pid\"\nexec /bin/sleep 30\n");
    let opened = desktop
        .open(LaneKind::Change {
            change: change.clone(),
        })
        .await
        .unwrap();
    let mut stream = opened.stream;
    let mut line = serde_json::to_vec(&environment(&change, "apply")).unwrap();
    line.push(b'\n');
    stream.write_all(&line).await.unwrap();
    stream.flush().await.unwrap();

    let pid = worker_pid(&served).await;
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), nix::sys::signal::SIGKILL).unwrap();
    // The command that asked is gone: its reply is never read.
    drop(stream);
    let outcome = ended_outcome(&desktop, &change).await;

    assert_ne!(outcome["reply"]["ok"], true, "{outcome}");
    assert_eq!(outcome["reply"]["uncertain"], true, "{outcome}");
    assert_eq!(outcome["reply"]["ended"], true, "{outcome}");
}

#[tokio::test]
async fn an_environment_worker_with_no_whole_answer_leaves_its_change_unknown() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let past_bound = crate::worker::ANSWER + 1;
    for script in [
        String::from(":\n"),
        String::from("echo applied\n"),
        String::from("printf '{\"ok\":true'\n"),
        String::from("printf '{\"ok\":true}'\nexit 1\n"),
        format!(
            "printf '{{\"ok\":true,\"pad\":\"'\n/usr/bin/head -c {past_bound} /dev/zero | /usr/bin/tr '\\000' a\nprintf '\"}}'\n"
        ),
    ] {
        worker_does(&served, &script);
        let change = Token::new();

        let replies = ask(
            &desktop,
            LaneKind::Change {
                change: change.clone(),
            },
            &environment(&change, "preview"),
        )
        .await;

        let reply = replies.last().unwrap();
        assert_eq!(reply["ok"], false, "{script}: {reply}");
        assert_eq!(reply["uncertain"], true, "{script}: {reply}");
        assert_eq!(kept_reply(&served, &change)["uncertain"], true, "{script}");
    }
}

#[tokio::test]
async fn an_environment_answer_is_kept_whole_when_what_commands_printed_has_no_room_left() {
    let (folder, vault, _) = records();
    let changes = Arc::new(Changes::printing_at_most(folder.path(), vault.clone(), 0));
    let served = Served::on((folder, vault, changes)).await;
    let (_controlling, desktop) = served.control().await;
    let (ran, changed) = (Token::new(), Token::new());
    let answer = json!({"ok": true, "applied": false, "planId": "a1", "files": ["x".repeat(4000)]});
    worker_does(&served, &format!("printf '%s' '{answer}'\n"));

    ask(
        &desktop,
        LaneKind::Change {
            change: ran.clone(),
        },
        &json!({"op": "run", "argv": ["/usr/bin/printf", "hi"], "change": ran}),
    )
    .await;
    ask(
        &desktop,
        LaneKind::Change {
            change: changed.clone(),
        },
        &environment(&changed, "preview"),
    )
    .await;

    assert!(
        kept_reply(&served, &ran).get("events").is_none(),
        "a command's output finds no room"
    );
    assert_eq!(kept_reply(&served, &changed)["result"], answer);
}

#[tokio::test]
async fn a_command_the_environment_worker_runs_ends_as_any_command_whatever_it_prints() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    for (script, code, said) in [
        (":\n", 0, ""),
        ("echo made the build\nexit 3\n", 3, "made the build\n"),
        (
            "printf '{\"ok\":true,\"applied\":true}'\n",
            0,
            "{\"ok\":true,\"applied\":true}",
        ),
    ] {
        worker_does(&served, script);
        let change = Token::new();

        let replies = ask(
            &desktop,
            LaneKind::Change {
                change: change.clone(),
            },
            &environment(&change, "run"),
        )
        .await;

        let reply = replies.last().unwrap();
        assert_eq!(reply["ok"], true, "{script}: {replies:?}");
        assert_eq!(reply["exitCode"], code, "{script}");
        assert!(reply.get("result").is_none(), "{script}: {reply}");
        let mut streamed = json!({"ok": true});
        streamed["events"] = json!(replies[..replies.len() - 1]);
        assert_eq!(printed(&streamed), said.as_bytes(), "{script}");
        let kept = kept_reply(&served, &change);
        assert_eq!(printed(&kept), said.as_bytes(), "{script}");
        assert!(kept.get("uncertain").is_none(), "{script}: {kept}");
    }
}

#[tokio::test]
async fn a_command_the_environment_worker_runs_times_out_and_is_recovered_as_any_command() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let (timed, lost) = (Token::new(), Token::new());
    worker_does(&served, "echo started\nexec /bin/sleep 30\n");
    let mut request = environment(&timed, "run");
    request["timeoutMs"] = json!(300);

    let replies = ask(
        &desktop,
        LaneKind::Change {
            change: timed.clone(),
        },
        &request,
    )
    .await;

    let reply = replies.last().unwrap();
    assert_eq!(reply["ok"], true, "{replies:?}");
    assert_eq!(reply["timedOut"], true, "{replies:?}");
    assert_eq!(printed(&kept_reply(&served, &timed)), b"started\n");

    // A reply lost on its way is read back as it was kept.
    worker_does(&served, "echo said\n");
    let opened = desktop
        .open(LaneKind::Change {
            change: lost.clone(),
        })
        .await
        .unwrap();
    let mut stream = opened.stream;
    let mut line = serde_json::to_vec(&environment(&lost, "run")).unwrap();
    line.push(b'\n');
    stream.write_all(&line).await.unwrap();
    stream.flush().await.unwrap();
    let mut outcome = outcome_of(&desktop, &lost).await;
    for _ in 0..100 {
        if outcome["outcome"] == "done" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        outcome = outcome_of(&desktop, &lost).await;
    }
    drop(stream);

    assert_eq!(outcome["reply"]["exitCode"], 0, "{outcome}");
    assert_eq!(printed(&outcome["reply"]), b"said\n", "{outcome}");
}

#[tokio::test]
async fn a_command_the_environment_worker_refused_to_run_is_refused_for_certain_in_its_words() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    worker_does(
        &served,
        &format!(
            "{NAMED}printf '{{\"ok\":false,\"code\":\"session-changed\",\"error\":\"The desktop changed\",\"refusal\":\"%s\"}}\\n' \"$name\" >&2\nexit 125\n"
        ),
    );

    let replies = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &environment(&change, "run"),
    )
    .await;

    let reply = replies.last().unwrap();
    assert_eq!(reply["ok"], false, "{replies:?}");
    assert_eq!(reply["uncertain"], false, "{replies:?}");
    assert_eq!(reply["code"], "session-changed");
    assert_eq!(reply["error"], "The desktop changed");
}

#[tokio::test]
async fn only_a_machine_desktop_that_supervises_its_commands_runs_the_environment_worker() {
    let served = Served::start().await;
    let helper = Asker {
        controller: true,
        host: None,
        gate: None,
    };

    let refused =
        super::super::environment(&served.machine.daemon, &helper, &packet("apply"), true)
            .err()
            .unwrap();

    assert_eq!(refused["code"], "platform", "{refused}");
    assert_eq!(refused["uncertain"], false, "{refused}");
}

#[tokio::test]
async fn a_command_that_prints_the_workers_refusal_and_exits_as_it_would_is_still_the_commands_end()
{
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    let said = r#"{"ok":false,"code":"denied","error":"example","refusal":"machine"}"#;
    worker_does(&served, &format!("printf '%s' '{said}'\nexit 125\n"));

    let replies = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &environment(&change, "run"),
    )
    .await;

    let reply = replies.last().unwrap();
    assert_eq!(reply["ok"], true, "{replies:?}");
    assert_eq!(reply["exitCode"], 125, "{replies:?}");
    let kept = kept_reply(&served, &change);
    assert_eq!(printed(&kept), said.as_bytes());
    assert!(kept.get("uncertain").is_none(), "{kept}");
}

#[tokio::test]
async fn a_change_whose_worker_could_not_say_what_it_did_stays_unknown_until_its_work_is_proven_ended()
 {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    // A rollback whose answer is too long to keep: the worker refuses it,
    // uncertain, as `keepable` does for a change that may have been made.
    worker_does(
        &served,
        &format!(
            "{NAMED}printf '{{\"ok\":false,\"code\":\"environment\",\"error\":\"The desktop\\x27s answer is too long to keep; select fewer files and try again\",\"uncertain\":true,\"refusal\":\"%s\"}}\\n' \"$name\" >&2\nexit 125\n"
        ),
    );
    let replies = ask(
        &desktop,
        LaneKind::Change {
            change: change.clone(),
        },
        &environment(&change, "rollback"),
    )
    .await;

    let reply = replies.last().unwrap();
    assert_eq!(reply["ok"], false, "{replies:?}");
    assert_eq!(
        reply["uncertain"], true,
        "never ok with its doubt under result: {reply}"
    );
    assert_eq!(reply["result"]["uncertain"], true, "{reply}");
    assert!(
        reply["error"]
            .as_str()
            .is_some_and(|error| error.contains("too long to keep")),
        "{reply}"
    );
    // What it came to, read again from what the guest kept, as recovery
    // reads it: settled only once its supervisor is proven done.
    let outcome = ended_outcome(&desktop, &change).await;
    assert_eq!(outcome["outcome"], "done", "{outcome}");
    assert_eq!(outcome["reply"]["uncertain"], true, "{outcome}");
    assert_eq!(outcome["reply"]["ended"], true, "{outcome}");
}

#[path = "machine/pictures_tests.rs"]
mod pictures;

#[tokio::test]
async fn a_resume_naming_its_change_is_kept_before_it_is_carried_out_and_its_outcome_before_it_is_answered()
 {
    use crate::machine::stop::Kept;
    use atlas_session::control::{Outcome, Said};
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    updates_read(&served).await;
    assert_eq!(
        answered(&controlling, Said::Halt { seq: 1 }, 1).await,
        Outcome::Stopped
    );
    let change = Token::new();
    // Held between the Stop lifted on disk and agents let go on.
    served.machine.halting.reopening.send_replace(false);

    controlling
        .outbox
        .say(Said::Lift {
            seq: 2,
            change: Some(change.clone()),
            only: None,
        })
        .unwrap();
    kept_as(&served, Kept::Clear).await;

    assert_eq!(
        served.machine.paired.changes.of(&change).unwrap(),
        Some(State::Intended),
        "kept as intended before it is carried out"
    );
    assert!(
        !controlling
            .heard
            .applied
            .lock()
            .unwrap()
            .iter()
            .any(|(seq, _)| *seq == 2),
        "not answered while it is carried out"
    );
    served.machine.halting.reopening.send_replace(true);
    let outcome = tokio::time::timeout(Duration::from_secs(20), controlling.heard.applied(2))
        .await
        .expect("an answer");
    // Read as the answer came: what it came to was kept before it.
    let kept = served.machine.paired.changes.of(&change).unwrap();
    assert_eq!(outcome, Outcome::Resumed);
    let Some(State::Done { reply }) = kept else {
        panic!("not kept done: {kept:?}");
    };
    assert_eq!(Outcome::of_kept(&reply), Some(Outcome::Resumed));
    let served_on_outcome = answered_by(
        &desktop,
        LaneKind::Read,
        &json!({"op": "outcome", "change": change}),
        |reply| reply["outcome"] == "done",
    )
    .await;
    assert_eq!(
        Outcome::of_kept(&served_on_outcome["reply"]),
        Some(Outcome::Resumed)
    );
    assert!(
        served
            .machine
            .paired
            .changes
            .unsettled()
            .unwrap()
            .contains(&change),
        "kept until the station settles it"
    );
}

#[tokio::test]
async fn a_resume_kept_done_is_answered_as_it_came_to_and_never_carried_out_again() {
    use atlas_session::control::{Outcome, Said};
    let served = Served::start().await;
    let (controlling, desktop) = served.control().await;
    updates_read(&served).await;
    assert_eq!(
        answered(&controlling, Said::Halt { seq: 1 }, 1).await,
        Outcome::Stopped
    );
    let change = Token::new();
    let lift = |seq| Said::Lift {
        seq,
        change: Some(change.clone()),
        only: None,
    };
    assert_eq!(answered(&controlling, lift(2), 2).await, Outcome::Resumed);
    assert_eq!(
        answered(&controlling, Said::Halt { seq: 3 }, 3).await,
        Outcome::Stopped
    );

    let again = answered(&controlling, lift(4), 4).await;

    assert_eq!(again, Outcome::Resumed, "what it came to, as kept");
    assert!(
        served.machine.daemon.halted.borrow().halted,
        "the Stop since still holds agents"
    );
    assert!(refused_as_stopped(&desktop).await);
}

#[tokio::test]
async fn a_resume_kept_intended_by_a_daemon_gone_since_is_proven_ended_when_its_outcome_is_asked() {
    let served = Served::start().await;
    let (_controlling, desktop) = served.control().await;
    let change = Token::new();
    served
        .machine
        .paired
        .changes
        .ask(
            &change,
            atlas_session::control::RESUME,
            &json!({"op": atlas_session::control::RESUME}),
        )
        .unwrap();

    let asked = answered_by(
        &desktop,
        LaneKind::Read,
        &json!({"op": "outcome", "change": change}),
        |reply| reply["outcome"] == "done",
    )
    .await;

    assert_eq!(asked["reply"]["uncertain"], true, "{asked}");
    assert_eq!(asked["reply"]["ended"], true, "{asked}");
    assert_eq!(
        atlas_session::control::Outcome::of_kept(&asked["reply"]),
        None
    );
}

/// The guest's own Stop as its read hello says it now.
async fn own_stop(desktop: &Desktop) -> atlas_session::control::GuestStop {
    let hello = answered_by(desktop, LaneKind::Read, &json!({"op": "hello"}), |hello| {
        hello["stop"]["epoch"].is_object()
    })
    .await;
    atlas_session::control::GuestStop::of_hello(&hello).expect("its own Stop")
}

#[tokio::test]
async fn a_resume_for_the_guests_own_stop_lifts_it_and_never_a_stop_the_person_gave_since() {
    use crate::machine::stop::{Kept, Why};
    use atlas_session::control::{Outcome, Refusal, Said};
    let lifted = Served::start().await;
    let held = Served::start().await;
    let mut answers = Vec::new();
    for (served, person_stops) in [(&lifted, false), (&held, true)] {
        let (controlling, desktop) = served.control().await;
        updates_read(served).await;
        assert!(served.machine.stop_for_recording().await);
        let seen = own_stop(&desktop).await;
        assert_eq!(seen.why.as_deref(), Some("recording"), "{seen:?}");
        if person_stops {
            // Taken in after the look, its first reason kept on disk.
            assert_eq!(
                answered(&controlling, Said::Halt { seq: 1 }, 1).await,
                Outcome::Stopped
            );
            kept_as(
                served,
                Kept::Stopped {
                    why: Why::Recording,
                },
            )
            .await;
        }
        let change = Token::new();
        let lift = Said::Lift {
            seq: 2,
            change: Some(change.clone()),
            only: Some(seen),
        };
        controlling.outbox.say(lift).unwrap();
        let outcome = tokio::time::timeout(Duration::from_secs(20), controlling.heard.applied(2))
            .await
            .expect("an answer");
        let kept = served.machine.paired.changes.of(&change).unwrap();
        answers.push((outcome, kept, served.machine.daemon.halted.borrow().halted));
    }

    let (outcome, kept, halted) = &answers[0];
    assert_eq!(*outcome, Outcome::Resumed);
    assert!(!halted);
    assert!(
        matches!(kept, Some(State::Done { reply }) if Outcome::of_kept(reply) == Some(Outcome::Resumed))
    );
    let (outcome, kept, halted) = &answers[1];
    let refused = Outcome::Refused {
        why: Refusal::LaterStop,
    };
    assert_eq!(*outcome, refused, "certain, nothing lifted");
    assert!(*halted, "the person's Stop holds");
    assert!(
        matches!(kept, Some(State::Done { reply }) if Outcome::of_kept(reply) == Some(refused)),
        "kept so under its change: {kept:?}"
    );
    assert_eq!(
        held.machine.paired.stop.kept().unwrap(),
        Kept::Stopped {
            why: Why::Recording
        }
    );
}
