use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

/// Run `asked` where it is called, as a test's stand-ins answer at once.
async fn now(asked: fn() -> bool) -> Option<bool> {
    Some(asked())
}

#[tokio::test(start_paused = true)]
async fn a_display_that_is_awake_is_neither_woken_nor_waited_for() {
    static WOKEN: AtomicUsize = AtomicUsize::new(0);
    let display = Display {
        asleep: || false,
        wake: || WOKEN.fetch_add(1, SeqCst) == 0,
        hold: || false,
        settle: || false,
        waking: WAKING,
    };
    let began = tokio::time::Instant::now();

    assert!(display.awake(now).await);

    assert_eq!(WOKEN.load(SeqCst), 0);
    assert_eq!(began.elapsed(), Duration::ZERO);
}

#[tokio::test(start_paused = true)]
async fn a_sleeping_display_is_woken_once_and_waited_for_before_a_picture() {
    static ASLEEP: AtomicBool = AtomicBool::new(true);
    static LOOKS: AtomicUsize = AtomicUsize::new(0);
    static WOKEN: AtomicUsize = AtomicUsize::new(0);
    let display = Display {
        // Awake at the fourth look after it was told to wake.
        asleep: || {
            if WOKEN.load(SeqCst) > 0 && LOOKS.fetch_add(1, SeqCst) >= 3 {
                ASLEEP.store(false, SeqCst);
            }
            ASLEEP.load(SeqCst)
        },
        wake: || WOKEN.fetch_add(1, SeqCst) == 0,
        hold: || false,
        settle: || false,
        waking: WAKING,
    };
    let began = tokio::time::Instant::now();

    assert!(display.awake(now).await);

    assert_eq!(WOKEN.load(SeqCst), 1, "told to wake once");
    assert!(
        began.elapsed() >= LOOK * 3 + DRAWING,
        "{:?}",
        began.elapsed()
    );
    assert!(began.elapsed() < WAKING);
}

#[tokio::test(start_paused = true)]
async fn a_display_that_does_not_wake_is_given_up_on_within_its_bound() {
    static WOKEN: AtomicUsize = AtomicUsize::new(0);
    let display = Display {
        asleep: || true,
        wake: || WOKEN.fetch_add(1, SeqCst) == 0,
        hold: || false,
        settle: || false,
        waking: WAKING,
    };
    let began = tokio::time::Instant::now();

    assert!(!display.awake(now).await);

    assert_eq!(WOKEN.load(SeqCst), 1);
    assert_eq!(began.elapsed(), WAKING);
}

#[test]
fn a_machines_display_is_held_awake_its_screen_saver_set_never_to_start_then_woken_as_its_daemon_starts_serving()
 {
    static DID: std::sync::Mutex<Vec<&str>> = std::sync::Mutex::new(Vec::new());
    let display = Display {
        asleep: || true,
        wake: || {
            DID.lock().unwrap().push("wake");
            true
        },
        hold: || {
            DID.lock().unwrap().push("hold");
            true
        },
        settle: || {
            DID.lock().unwrap().push("settle");
            true
        },
        waking: WAKING,
    };

    display.keep();
    assert_eq!(*DID.lock().unwrap(), ["hold", "settle", "wake"]);
    // Each start of its daemon, an update's among them, does the same again.
    display.keep();
    assert_eq!(
        *DID.lock().unwrap(),
        ["hold", "settle", "wake", "hold", "settle", "wake"]
    );
}

#[test]
fn a_setting_that_cannot_be_made_stops_no_daemon_from_waking_its_display() {
    static WOKEN: AtomicUsize = AtomicUsize::new(0);
    let display = Display {
        asleep: || true,
        wake: || WOKEN.fetch_add(1, SeqCst) == 0,
        hold: || false,
        settle: || false,
        waking: WAKING,
    };

    display.keep();

    assert_eq!(WOKEN.load(SeqCst), 1);
}

#[test]
fn the_hidden_logins_display_is_never_read_woken_or_held_and_its_settings_are_never_touched() {
    let persons = Display::PERSONS;

    assert!(!(persons.asleep)());
    assert!(!(persons.wake)());
    assert!(!(persons.hold)());
    assert!(!(persons.settle)());
}

#[test]
fn the_words_for_a_display_that_stays_asleep_say_so_and_what_to_do() {
    assert!(ASLEEP.contains("display is asleep"), "{ASLEEP}");
    assert!(ASLEEP.contains("open the VM's window"), "{ASLEEP}");
}

#[tokio::test(start_paused = true)]
async fn a_display_that_cannot_be_read_at_once_is_looked_at_again_and_awake_once_a_look_says_so() {
    static ASKED: AtomicUsize = AtomicUsize::new(0);
    static WOKEN: AtomicUsize = AtomicUsize::new(0);
    let display = Display {
        asleep: || false,
        wake: || WOKEN.fetch_add(1, SeqCst) == 0,
        hold: || false,
        settle: || false,
        waking: WAKING,
    };
    // Nothing can be run for the first three asks, as while the guest is
    // busy.
    let busy_at_first =
        |asked: fn() -> bool| async move { (ASKED.fetch_add(1, SeqCst) >= 3).then(asked) };
    let began = tokio::time::Instant::now();

    assert!(display.awake(busy_at_first).await);

    assert_eq!(WOKEN.load(SeqCst), 0, "never read asleep, never woken");
    assert_eq!(began.elapsed(), LOOK * 2, "no wait to draw: it never slept");
}

#[tokio::test(start_paused = true)]
async fn a_display_never_read_within_its_bound_is_not_taken_for_awake() {
    let display = Display {
        asleep: || false,
        wake: || false,
        hold: || false,
        settle: || false,
        waking: WAKING,
    };
    let began = tokio::time::Instant::now();

    assert!(!display.awake(|_| async { None }).await);

    assert_eq!(began.elapsed(), WAKING);
}

#[tokio::test(start_paused = true)]
async fn a_sleeping_display_that_cannot_be_told_at_once_is_told_as_soon_as_it_can() {
    static ASLEEP: AtomicBool = AtomicBool::new(true);
    static ASKED: AtomicUsize = AtomicUsize::new(0);
    static WOKEN: AtomicUsize = AtomicUsize::new(0);
    let display = Display {
        asleep: || ASLEEP.load(SeqCst),
        wake: || {
            WOKEN.fetch_add(1, SeqCst);
            ASLEEP.store(false, SeqCst);
            true
        },
        hold: || false,
        settle: || false,
        waking: WAKING,
    };
    // Its sleep is read each time, but the first two tries to wake it,
    // the third and fifth things asked, cannot run.
    let tells_late = |asked: fn() -> bool| async move {
        let nth = ASKED.fetch_add(1, SeqCst);
        (nth != 2 && nth != 4).then(asked)
    };
    let began = tokio::time::Instant::now();

    assert!(display.awake(tells_late).await);

    assert_eq!(WOKEN.load(SeqCst), 1, "told once it could be");
    assert_eq!(began.elapsed(), LOOK * 3 + DRAWING);
}
