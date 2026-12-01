use super::*;

const UID: u32 = 501;

fn folder() -> Seen {
    Seen {
        there: true,
        folder: true,
        socket: false,
        uid: UID,
        mode: 0o040_700,
    }
}

fn socket() -> Seen {
    Seen {
        there: true,
        folder: false,
        socket: true,
        uid: UID,
        mode: 0o140_600,
    }
}

#[test]
fn the_keeper_launchd_runs_signed_as_atlas_in_its_private_folder_is_trusted() {
    assert_eq!(
        judge_keeper(&folder(), &socket(), Some((90, UID)), Some(90), UID),
        Ok(())
    );
}

#[test]
fn a_listener_that_is_not_the_keeper_launchd_runs_is_refused() {
    for launchd in [Some(91), None] {
        assert_eq!(
            judge_keeper(&folder(), &socket(), Some((90, UID)), launchd, UID),
            Err("it is not the keeper launchd runs"),
            "{launchd:?}"
        );
    }
}

#[test]
fn a_listener_not_signed_as_atlas_or_of_another_account_is_refused() {
    assert_eq!(
        judge_keeper(&folder(), &socket(), None, Some(90), UID),
        Err("it is not signed as Atlas")
    );
    assert_eq!(
        judge_keeper(&folder(), &socket(), Some((90, UID + 1)), Some(90), UID),
        Err("it runs as another account")
    );
}

#[test]
fn a_keeper_outside_a_private_folder_of_this_accounts_or_not_a_socket_is_refused() {
    let shared = Seen {
        mode: 0o040_755,
        ..folder()
    };
    let others = Seen {
        uid: UID + 1,
        ..folder()
    };
    for folder in [shared, others, Seen::default()] {
        assert!(
            judge_keeper(&folder, &socket(), Some((90, UID)), Some(90), UID).is_err(),
            "{folder:?}"
        );
    }
    let file = Seen {
        socket: false,
        ..socket()
    };
    assert!(judge_keeper(&folder(), &file, Some((90, UID)), Some(90), UID).is_err());
}

#[test]
fn a_keeper_hello_of_another_protocol_is_refused_with_advice() {
    let ours = json!({"ok": true, "keeper": {"protocol": crate::vm::keeper::PROTOCOL}});
    let other = json!({"ok": true, "keeper": {"protocol": crate::vm::keeper::PROTOCOL + 1}});

    assert!(spoken(&ours, "work").is_none());
    let refused = spoken(&other, "work").unwrap();
    assert_eq!(refused.code, Code::Update);
    assert!(
        refused.error.starts_with("work's session keeper"),
        "{}",
        refused.error
    );
    assert!(refused.details["next"].is_string());
    assert!(spoken(&json!({"ok": false}), "work").is_some());
}

/// A keeper's trust that refuses whoever listens.
struct Refusing;

impl Trust for Refusing {
    fn trusts(&self, _: &DesktopId, _: &Path, _: &UnixStream) -> Result<()> {
        Err(Error::new(Code::Identity, "not the keeper"))
    }
}

fn selected() -> Arc<Selected> {
    let directory = tempfile::tempdir().unwrap();
    Arc::new(crate::test_support::vm_client(directory.path(), None).selected)
}

#[test]
fn a_keeper_not_trusted_is_told_nothing() {
    let folder = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
    let path = folder.path().join("keeper.sock");
    let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let heard = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut said = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stream, &mut said);
        said
    });
    let keeper = Keeper::at(
        selected(),
        DesktopId::parse(crate::test_support::VM_ID).unwrap(),
        path,
        Duration::from_secs(5),
        Arc::new(Refusing),
    );

    let refused = keeper
        .exchange(&json!({"op": "stop"}), Duration::from_secs(5))
        .unwrap_err();
    drop(keeper);

    assert_eq!(refused.code, Code::Identity);
    assert!(heard.join().unwrap().is_empty(), "the request was sent");
}

#[test]
fn a_vm_whose_keeper_is_not_running_is_unreachable_and_says_why() {
    let vm = DesktopId::parse("fedcba9876543210fedcba98").unwrap();

    let link = probe(&selected(), &vm, Duration::from_secs(5));

    let Link::Unreachable(unreachable) = link else {
        panic!("a keeper that is not there was reached");
    };
    assert_eq!(
        unreachable.why.as_deref(),
        Some("work's session keeper is not running")
    );
}

/// How many looks [`counting`] made.
static COUNTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A look at a keeper that takes a while, counted.
fn counting(selected: &Selected, _: &DesktopId, timeout: Duration) -> Link {
    COUNTED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(300));
    Link::Unreachable(Unreachable::new(
        Arc::new(selected.clone()),
        timeout,
        Some("looked".to_owned()),
    ))
}

#[test]
fn polled_reads_at_once_make_one_look_and_reuse_it_while_it_is_fresh() {
    static LOOKED: Shared<Link, Looked> = Shared::new(FRESH);
    let selected = selected();
    let vm = DesktopId::parse("aaaabbbbccccddddeeeeffff").unwrap();

    let reads: Vec<_> = (0..8)
        .map(|_| {
            let (selected, vm) = (selected.clone(), vm.clone());
            std::thread::spawn(move || {
                shared_look(&LOOKED, &selected, &vm, Duration::from_secs(5), counting)
            })
        })
        .collect();
    for read in reads {
        assert!(matches!(read.join().unwrap(), Link::Unreachable(_)));
    }
    let again = shared_look(&LOOKED, &selected, &vm, Duration::from_secs(7), counting);

    assert_eq!(COUNTED.load(std::sync::atomic::Ordering::SeqCst), 1);
    let Link::Unreachable(again) = again else {
        panic!("a look made a keeper");
    };
    assert_eq!(again.why.as_deref(), Some("looked"));
    assert_eq!(
        again.timeout,
        Duration::from_secs(7),
        "each caller's own deadline"
    );
    LOOKED.join_workers();
}

#[test]
fn a_keeper_that_could_not_start_is_said_to_with_why() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(
        not_running("work", folder.path()),
        "work's session keeper is not running"
    );
    std::fs::write(
        folder.path().join("start-failure.json"),
        br#"{"code": "identity", "error": "The station's key was made by another program."}"#,
    )
    .unwrap();

    assert_eq!(
        not_running("work", folder.path()),
        "work's session keeper could not start: The station's key was made by another program."
    );
}

/// A keeper judged only after a long wait on the system.
struct Slow;

impl Trust for Slow {
    fn trusts(&self, _: &DesktopId, _: &Path, _: &UnixStream) -> Result<()> {
        std::thread::sleep(Duration::from_secs(3));
        Ok(())
    }
}

/// A keeper at a socket that takes connections and never accepts one,
/// judged by `trust`, each exchange within `timeout`.
fn never_accepting(
    folder: &Path,
    trust: Arc<dyn Trust>,
    timeout: Duration,
) -> (Keeper, std::os::unix::net::UnixListener) {
    let path = folder.join("keeper.sock");
    let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let keeper = Keeper::at(
        selected(),
        DesktopId::parse(crate::test_support::VM_ID).unwrap(),
        path,
        timeout,
        trust,
    );
    (keeper, listener)
}

#[tokio::test]
async fn a_keeper_that_never_accepts_or_whose_judgement_lingers_is_given_up_within_the_deadline() {
    let folder = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
    let timeout = Duration::from_millis(300);
    let (backlogged, _listener) = never_accepting(folder.path(), Arc::new(Refusing), timeout);
    // Its backlog filled by connections nobody takes.
    let mut waiting = Vec::new();
    for _ in 0..512 {
        match UnixStream::connect(folder.path().join("keeper.sock")) {
            Ok(stream) => waiting.push(stream),
            Err(_) => break,
        }
    }
    let slow_folder = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
    let (lingering, _slow) = never_accepting(slow_folder.path(), Arc::new(Slow), timeout);
    let started = std::time::Instant::now();

    let refused = [
        backlogged.ask(&json!({"op": "hello"})).await.unwrap_err(),
        lingering.ask(&json!({"op": "hello"})).await.unwrap_err(),
        lingering.connected().await.err().unwrap(),
    ];

    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    for refused in refused {
        assert_eq!(refused.code, Code::Transport, "{refused:?}");
        assert!(!refused.uncertain, "nothing was sent: {refused:?}");
    }
}

#[test]
fn a_keeper_is_said_not_running_only_when_nothing_takes_its_connection() {
    let failed = |kind: std::io::ErrorKind| {
        Error::new(Code::Transport, "work's session keeper did not answer.")
            .with_source(std::io::Error::from(kind))
    };
    let not_running = || "work's session keeper is not running".to_owned();

    for kind in [
        std::io::ErrorKind::ConnectionRefused,
        std::io::ErrorKind::NotFound,
    ] {
        assert_eq!(
            unanswered("work", not_running(), &failed(kind)),
            not_running()
        );
    }
    for kind in [std::io::ErrorKind::TimedOut, std::io::ErrorKind::WouldBlock] {
        assert_eq!(
            unanswered("work", not_running(), &failed(kind)),
            "work's session keeper is not answering yet"
        );
    }
    let untrusted = Error::new(
        Code::Identity,
        "The VM's session keeper was not trusted: it is not signed as Atlas.",
    );
    assert_eq!(
        unanswered("work", not_running(), &untrusted),
        "The VM's session keeper was not trusted: it is not signed as Atlas"
    );
}

/// How many looks [`late_then_found`] made.
static PATIENT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A look that finds no keeper the first time and the keeper after, each
/// given what is left of the person's wait.
fn late_then_found(
    selected: &Selected,
    vm: &DesktopId,
    timeout: Duration,
    hello: Duration,
) -> Link {
    assert!(hello <= HELLO_PERSON, "{hello:?}");
    if PATIENT.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
        return Link::Unreachable(Unreachable::new(
            Arc::new(selected.clone()),
            timeout,
            Some("work's session keeper is not running".to_owned()),
        ));
    }
    Link::Keeper(Keeper::at(
        Arc::new(selected.clone()),
        vm.clone(),
        PathBuf::from("/nonexistent/keeper.sock"),
        timeout,
        Arc::new(Refusing),
    ))
}

#[test]
fn the_persons_own_action_looks_for_the_keeper_once_more_when_the_first_look_finds_none() {
    let vm = DesktopId::parse(crate::test_support::VM_ID).unwrap();

    let link = patiently(&selected(), &vm, Duration::from_secs(5), late_then_found);

    assert!(matches!(link, Link::Keeper(_)), "{link:?}");
    assert_eq!(PATIENT.load(std::sync::atomic::Ordering::SeqCst), 2);
}
