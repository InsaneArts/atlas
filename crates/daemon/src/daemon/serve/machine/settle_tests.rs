use super::*;
use atlas_core::screen::windows::Bounds;
use std::sync::{
    Mutex,
    atomic::{AtomicI64, AtomicUsize},
};

/// A guest as a test makes it: what it did, in order, and what it reads.
#[derive(Default)]
struct Fake {
    did: Mutex<Vec<&'static str>>,
    allowed: AtomicBool,
    /// It can take no picture.
    blind: AtomicBool,
    /// How many of its pictures macOS still answers with an alert, taken
    /// or not.
    raises: AtomicUsize,
    /// The alert windows open now, by number, and the last number given.
    open: Mutex<BTreeSet<i64>>,
    last: AtomicI64,
    /// Its window list cannot be read now.
    unreadable: AtomicBool,
}

impl Fake {
    /// A guest with both permissions allowed, whose next `raises` pictures
    /// each bring an alert.
    fn allowed(raises: usize) -> Self {
        let fake = Self::default();
        fake.allowed.store(true, SeqCst);
        fake.raises.store(raises, SeqCst);
        fake
    }

    fn did(&self) -> Vec<&'static str> {
        self.did.lock().unwrap().clone()
    }

    fn note(&self, done: &'static str) {
        self.did.lock().unwrap().push(done);
    }

    /// macOS opens an alert in a window of its own.
    fn alert(&self) {
        let number = self.last.fetch_add(1, SeqCst) + 1;
        self.open.lock().unwrap().insert(number);
    }

    /// The person answers every alert that is open, which closes each.
    fn answer(&self) {
        let mut open = self.open.lock().unwrap();
        assert!(!open.is_empty(), "an alert was open");
        open.clear();
    }
}

impl Setup for Fake {
    fn allowed(&self) -> bool {
        self.allowed.load(SeqCst)
    }

    fn look(&self) -> impl Future<Output = bool> + Send {
        self.note("look");
        let raised = self
            .raises
            .fetch_update(SeqCst, SeqCst, |left| left.checked_sub(1))
            .is_ok();
        if raised {
            self.alert();
        }
        std::future::ready(!self.blind.load(SeqCst))
    }

    fn alerts(&self) -> impl Future<Output = Option<BTreeSet<i64>>> + Send {
        let read = (!self.unreadable.load(SeqCst)).then(|| self.open.lock().unwrap().clone());
        std::future::ready(read)
    }

    fn quit_settings(&self) -> impl Future<Output = ()> + Send {
        self.note("quit settings");
        std::future::ready(())
    }

    fn close_first_prompts(&self) -> impl Future<Output = ()> + Send {
        self.note("close first prompts");
        std::future::ready(())
    }
}

/// A record in a folder of a test's own, kept begun as a first setup
/// keeps it when `begun`.
fn record(begun: bool) -> (tempfile::TempDir, Record) {
    let folder = tempfile::tempdir().unwrap();
    let record = Record::at(folder.path().join("setup.json"));
    if begun {
        assert!(record.keep(Kept {
            begun: true,
            ..Kept::default()
        }));
    }
    (folder, record)
}

/// The end of a first setup, in order.
const TIDIED: [&str; 2] = ["quit settings", "close first prompts"];

/// Whether `standing` says the setup is settled, and whether it says macOS
/// asks in the guest's own alert.
fn said(standing: &Standing) -> (bool, bool) {
    (standing.settled.load(SeqCst), standing.asking.load(SeqCst))
}

#[tokio::test(start_paused = true)]
async fn a_guest_set_up_before_is_settled_as_it_is_with_no_picture_and_no_app_quit() {
    let (_folder, record) = record(false);
    let guest = Fake::allowed(1);
    let standing = Standing::default();

    watch(&guest, &record, &standing).await;

    assert_eq!(said(&standing), (true, false));
    assert!(guest.did().is_empty(), "{:?}", guest.did());
    assert_eq!(record.read().map(|kept| kept.settled), Some(true));
}

#[tokio::test(start_paused = true)]
async fn a_first_setup_waits_for_both_permissions_then_takes_one_picture_and_tidies_once() {
    let (_folder, record) = record(false);
    let guest = Fake::default();
    let standing = Standing::default();
    let watching = watch(&guest, &record, &standing);
    tokio::pin!(watching);

    let waited = tokio::time::timeout(Duration::from_secs(600), &mut watching).await;

    assert!(waited.is_err(), "it waits for both permissions");
    assert!(guest.did().is_empty(), "{:?}", guest.did());
    assert_eq!(said(&standing), (false, false));
    assert_eq!(record.read().map(|kept| kept.begun), Some(true));

    // Both allowed, and macOS shows no alert: settled within the bound.
    guest.allowed.store(true, SeqCst);
    let began = Instant::now();
    watching.await;

    assert_eq!(guest.did(), ["look", TIDIED[0], TIDIED[1]]);
    assert_eq!(said(&standing), (true, false));
    assert!(
        began.elapsed() <= LOOK + APPEARING,
        "no alert is waited for past its bound: {:?}",
        began.elapsed()
    );
    assert_eq!(record.read().map(|kept| kept.settled), Some(true));

    // A daemon that starts later does none of it again.
    let later = Fake::allowed(1);
    watch(&later, &record, &Standing::default()).await;
    assert!(later.did().is_empty(), "{:?}", later.did());
}

#[tokio::test(start_paused = true)]
async fn the_alert_its_picture_raised_is_said_and_holds_the_setup_until_the_person_answers() {
    let (_folder, record) = record(true);
    let guest = Fake::allowed(1);
    let standing = Standing::default();
    let watching = watch(&guest, &record, &standing);
    tokio::pin!(watching);

    let held = tokio::time::timeout(Duration::from_secs(20 * 60), &mut watching).await;

    assert!(held.is_err(), "it waits for the person");
    assert_eq!(guest.did(), ["look"], "nothing is quit under an open alert");
    assert_eq!(said(&standing), (false, true), "its own alert, said so");

    guest.answer();
    watching.await;

    assert_eq!(guest.did(), ["look", "look", TIDIED[0], TIDIED[1]]);
    assert_eq!(said(&standing), (true, false));
}

#[tokio::test(start_paused = true)]
async fn an_alert_closed_without_allow_comes_back_once_and_the_second_is_the_last_waited_for() {
    let (_folder, record) = record(true);
    // macOS asks at every picture, as it does until the person allows it.
    let guest = Fake::allowed(usize::MAX);
    let standing = Standing::default();
    let watching = watch(&guest, &record, &standing);
    tokio::pin!(watching);

    for _ in 0..2 {
        let held = tokio::time::timeout(Duration::from_secs(60), &mut watching).await;
        assert!(held.is_err(), "it waits for the person");
        assert_eq!(said(&standing), (false, true));
        guest.answer();
    }
    watching.await;

    assert_eq!(
        guest.did(),
        ["look", "look", TIDIED[0], TIDIED[1]],
        "no third picture asks the person again"
    );
    assert_eq!(said(&standing), (true, false));
}

#[tokio::test(start_paused = true)]
async fn a_guest_that_can_take_no_picture_and_sees_no_alert_tries_a_few_times_then_settles() {
    let (_folder, record) = record(true);
    let guest = Fake::allowed(0);
    guest.blind.store(true, SeqCst);
    let standing = Standing::default();
    let began = Instant::now();

    watch(&guest, &record, &standing).await;

    assert_eq!(guest.did(), ["look", "look", "look", TIDIED[0], TIDIED[1]]);
    assert_eq!(
        began.elapsed(),
        APPEARING * PICTURES,
        "each try looked for an alert after it"
    );
    assert_eq!(said(&standing), (true, false));
}

#[tokio::test(start_paused = true)]
async fn a_picture_that_fails_over_the_alert_it_raised_is_still_waited_for() {
    let (_folder, record) = record(true);
    // The capture fails, as it may with macOS's alert up, and the alert
    // shows all the same.
    let guest = Fake::allowed(1);
    guest.blind.store(true, SeqCst);
    let standing = Standing::default();
    let watching = watch(&guest, &record, &standing);
    tokio::pin!(watching);

    let held = tokio::time::timeout(Duration::from_secs(20 * 60), &mut watching).await;

    assert!(held.is_err(), "it waits for the person");
    assert_eq!(guest.did(), ["look"], "no second try, and nothing quit");
    assert_eq!(said(&standing), (false, true));

    guest.answer();
    guest.blind.store(false, SeqCst);
    watching.await;

    assert_eq!(guest.did(), ["look", "look", TIDIED[0], TIDIED[1]]);
    assert_eq!(said(&standing), (true, false));
}

#[tokio::test(start_paused = true)]
async fn a_window_list_that_cannot_be_read_never_ends_the_wait_for_an_alert() {
    let (_folder, record) = record(true);
    let guest = Fake::allowed(1);
    let standing = Standing::default();
    let watching = watch(&guest, &record, &standing);
    tokio::pin!(watching);
    let _ = tokio::time::timeout(Duration::from_secs(60), &mut watching).await;
    assert_eq!(said(&standing), (false, true));

    // The list goes unreadable, and the alert is answered unseen.
    guest.unreadable.store(true, SeqCst);
    guest.answer();
    let blind = tokio::time::timeout(Duration::from_secs(20 * 60), &mut watching).await;

    assert!(blind.is_err(), "unreadable is no word that it is gone");
    assert_eq!(said(&standing), (false, true));
    assert_eq!(guest.did(), ["look"], "nothing pictured or quit meanwhile");

    guest.unreadable.store(false, SeqCst);
    watching.await;

    assert_eq!(guest.did(), ["look", "look", TIDIED[0], TIDIED[1]]);
    assert_eq!(said(&standing), (true, false));
}

#[tokio::test(start_paused = true)]
async fn nothing_is_pictured_while_the_window_list_cannot_be_read() {
    let (_folder, record) = record(true);
    let guest = Fake::allowed(0);
    guest.unreadable.store(true, SeqCst);
    let standing = Standing::default();
    let watching = watch(&guest, &record, &standing);
    tokio::pin!(watching);

    let unread = tokio::time::timeout(Duration::from_secs(10 * 60), &mut watching).await;

    assert!(unread.is_err());
    assert!(guest.did().is_empty(), "{:?}", guest.did());
    assert_eq!(said(&standing), (false, false));

    guest.unreadable.store(false, SeqCst);
    watching.await;

    assert_eq!(guest.did(), ["look", TIDIED[0], TIDIED[1]]);
}

#[tokio::test(start_paused = true)]
async fn an_alert_open_before_its_picture_is_not_its_own_and_nothing_is_pictured_or_settled_over_it()
 {
    let (_folder, record) = record(true);
    let guest = Fake::allowed(0);
    // Open already, raised by something else.
    guest.alert();
    let standing = Standing::default();
    let watching = watch(&guest, &record, &standing);
    tokio::pin!(watching);

    let held = tokio::time::timeout(Duration::from_secs(20 * 60), &mut watching).await;

    assert!(held.is_err(), "nothing is settled over an open alert");
    assert_eq!(said(&standing), (false, false), "never said as its own");
    assert!(
        guest.did().is_empty(),
        "no picture over it: {:?}",
        guest.did()
    );

    // The person answers it: the picture is taken on a clear screen.
    guest.answer();
    watching.await;

    assert_eq!(guest.did(), ["look", TIDIED[0], TIDIED[1]]);
    assert_eq!(said(&standing), (true, false));
}

#[tokio::test(start_paused = true)]
async fn another_alert_that_opens_while_its_own_is_answered_is_not_waited_for_as_its_own() {
    let (_folder, record) = record(true);
    let guest = Fake::allowed(1);
    let standing = Standing::default();
    let watching = watch(&guest, &record, &standing);
    tokio::pin!(watching);
    let _ = tokio::time::timeout(Duration::from_secs(60), &mut watching).await;
    assert_eq!(said(&standing), (false, true));

    // Its own is answered as another opens.
    guest.answer();
    guest.alert();
    let held = tokio::time::timeout(Duration::from_secs(10 * 60), &mut watching).await;

    assert!(held.is_err(), "the next picture waits for a clear screen");
    assert_eq!(said(&standing), (false, false), "the other is not its own");
    assert_eq!(guest.did(), ["look"]);

    guest.answer();
    watching.await;

    assert_eq!(guest.did(), ["look", "look", TIDIED[0], TIDIED[1]]);
}

#[tokio::test(start_paused = true)]
async fn a_permission_turned_off_before_the_tidy_quits_nothing_until_both_are_back() {
    let (_folder, record) = record(true);
    let guest = Fake::allowed(1);
    let standing = Standing::default();
    let watching = watch(&guest, &record, &standing);
    tokio::pin!(watching);
    let _ = tokio::time::timeout(Duration::from_secs(60), &mut watching).await;
    assert_eq!(guest.did(), ["look"]);

    // A switch goes off while the person is at the alert, then they answer.
    guest.allowed.store(false, SeqCst);
    guest.answer();
    let off = tokio::time::timeout(Duration::from_secs(20 * 60), &mut watching).await;

    assert!(off.is_err(), "it waits for both again");
    assert_eq!(
        guest.did(),
        ["look", "look"],
        "no quit and no close while a switch is off"
    );
    assert_eq!(said(&standing), (false, false));

    // Both back: macOS is asked again before anything is quit.
    guest.allowed.store(true, SeqCst);
    watching.await;

    assert_eq!(guest.did(), ["look", "look", "look", TIDIED[0], TIDIED[1]]);
    assert_eq!(said(&standing), (true, false));
}

#[tokio::test(start_paused = true)]
async fn a_daemon_that_starts_again_once_both_are_allowed_goes_on_with_the_setup_it_kept_begun() {
    let (_folder, record) = record(false);
    // The first daemon finds Accessibility missing, and is gone before it
    // is allowed.
    let first = Fake::default();
    let gone = tokio::time::timeout(LOOK, watch(&first, &record, &Standing::default())).await;
    assert!(gone.is_err());

    let next = Fake::allowed(0);
    let standing = Standing::default();
    watch(&next, &record, &standing).await;

    assert_eq!(next.did(), ["look", TIDIED[0], TIDIED[1]]);
    assert_eq!(said(&standing), (true, false));
}

#[tokio::test(start_paused = true)]
async fn a_record_that_cannot_be_read_settles_the_guest_as_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("setup.json");
    std::fs::write(&path, b"not a record").unwrap();
    let guest = Fake::default();
    let standing = Standing::default();

    watch(&guest, &Record::at(&path), &standing).await;

    assert_eq!(said(&standing), (true, false));
    assert!(guest.did().is_empty(), "{:?}", guest.did());
    assert_eq!(std::fs::read(&path).unwrap(), b"not a record");
}

/// A window numbered `number` of `owner`'s process `pid`, on the layer
/// alerts are drawn on.
fn window(owner: &str, pid: i64, number: i64) -> Window {
    Window {
        number,
        pid,
        owner: Some(owner.to_owned()),
        title: None,
        layer: 8,
        alpha: 1.0,
        bounds: Bounds {
            x: 830.0,
            y: 220.0,
            width: 260.0,
            height: 356.0,
        },
        system: None,
    }
}

/// The bundles of the processes a test's windows belong to.
fn bundle_of(pid: i64) -> Option<String> {
    match pid {
        1 => Some(ALERTS.to_owned()),
        2 => Some(FIRST_PROMPTS.to_owned()),
        3 => Some(SETTINGS.to_owned()),
        4 => Some("com.example.Lookalike".to_owned()),
        _ => None,
    }
}

#[test]
fn the_alerts_open_are_the_windows_of_macos_own_alert_app_by_number() {
    let open = [
        window("System Settings", 3, 40),
        window("UserNotificationCenter", 1, 41),
        window("UserNotificationCenter", 1, 44),
    ];

    assert_eq!(alerts(&open, bundle_of), BTreeSet::from([41, 44]));
    assert!(alerts(&open[..1], bundle_of).is_empty());
    assert!(alerts(&[], bundle_of).is_empty());
}

#[test]
fn a_first_prompt_left_open_behind_system_settings_is_no_alert() {
    let stale = [
        window("System Settings", 3, 40),
        window("universalAccessAuthWarn", 2, 31),
    ];

    assert!(alerts(&stale, bundle_of).is_empty());
}

#[test]
fn an_alert_is_known_by_its_app_and_by_its_name_alone_only_when_its_app_cannot_be_read() {
    assert!(
        alerts(&[window("UserNotificationCenter", 4, 50)], bundle_of).is_empty(),
        "another app under its name"
    );
    assert_eq!(
        alerts(&[window("UserNotificationCenter", 9, 51)], bundle_of),
        BTreeSet::from([51])
    );
}
