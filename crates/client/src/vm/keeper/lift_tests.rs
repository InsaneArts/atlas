use super::*;
use crate::vm::keeper::{
    clients::tests::{Serving, serving_of},
    tests::{Fixture, fixture, until},
};
use atlas_core::outcomes::Outcome;
use std::sync::{Arc, atomic::Ordering::SeqCst};

/// A keeper serving a guest started since the boot it kept, which holds
/// agents only by the Stop it saved as its session with this Mac was lost,
/// and says no work an agent started may still run there.
async fn started_after_a_lost_session() -> Serving {
    serving_of(with_boots(Some("boot-1"), "boot-2"), true).await
}

/// A keeper's fixture that kept `kept` as its guest's last boot, its guest
/// now on `now`, holding agents by the Stop it saved as its session was
/// lost, and saying no work an agent started may still run there.
fn with_boots(kept: Option<&str>, now: &'static str) -> Fixture {
    let fixture = fixture();
    if let Some(kept) = kept {
        std::fs::write(fixture.keeper.folder.join(BOOT), kept).unwrap();
    }
    answering(&fixture, now);
    fixture
}

/// Have the guest of `fixture` answer as one on the boot `boot`.
fn answering(fixture: &Fixture, boot: &'static str) {
    answering_with(
        fixture,
        boot,
        Arc::new(|| json!({"ok": true, "leftovers": "none"})),
    );
}

/// [`answering`], its leftovers answered by `leftovers`.
fn answering_with(
    fixture: &Fixture,
    boot: &'static str,
    leftovers: Arc<dyn Fn() -> Value + Send + Sync>,
) {
    let standin = fixture.guest.standin.clone();
    *fixture.guest.answering.lock().unwrap() =
        Some(Arc::new(move |_, request| match request["op"].as_str() {
            Some("hello") => json!({"ok": true, "op": "hello",
                "machine": {"boot": boot},
                "stop": {"state": "stopped", "why": LOST,
                    "epoch": {"run": standin.run, "stops": standin.stops.load(SeqCst)}},
                "work": {"state": "none"}}),
            Some("leftovers") => leftovers(),
            Some("outcome") => {
                let change = request["change"].as_str().and_then(Token::parse);
                match change.and_then(|change| standin.outcome(&change)) {
                    Some(reply) => Outcome::Done { reply }.answer(),
                    None => json!({"ok": true, "outcome": "unknown"}),
                }
            }
            _ => json!({"ok": true, "echo": request}),
        }));
}

/// The guest's boot the keeper of `serving` keeps.
fn kept_boot(serving: &Serving) -> Option<String> {
    std::fs::read_to_string(serving.fixture.keeper.folder.join(BOOT)).ok()
}

/// Ask the keeper's lift, as a start does, and wait until it is done.
async fn lifted(serving: &Serving) {
    let keeper = serving.fixture.keeper.clone();
    keeper.lift_after_start();
    until("the lift is done", move || !keeper.lifting.asked()).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn after_a_start_the_keeper_lifts_its_guests_lost_stop_claimed_and_read_back() {
    let serving = started_after_a_lost_session().await;

    lifted(&serving).await;

    assert_eq!(serving.fixture.guest.standin.resumes.load(SeqCst), 1);
    assert!(
        serving.fixture.keeper.stop.pending().unwrap().is_empty(),
        "its claim cleared once its word was read back"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_persons_stop_noted_before_the_lift_holds_agents_and_nothing_is_resumed() {
    let serving = started_after_a_lost_session().await;
    serving.fixture.keeper.stop.note_stop(true).unwrap();

    lifted(&serving).await;

    assert_eq!(serving.fixture.guest.standin.resumes.load(SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_pending_or_maintenance_holds_agents_and_nothing_is_resumed() {
    let pending = started_after_a_lost_session().await;
    drop(pending.fixture.keeper.stop.quarantine().unwrap());
    lifted(&pending).await;
    assert_eq!(pending.fixture.guest.standin.resumes.load(SeqCst), 0);

    let maintained = started_after_a_lost_session().await;
    let keeper = &maintained.fixture.keeper;
    crate::test_support::under_maintenance(
        keeper.lifecycle.home(),
        &keeper.vm,
        crate::vm::lifecycle::record::Phase::Open,
    );
    lifted(&maintained).await;
    assert_eq!(maintained.fixture.guest.standin.resumes.load(SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_handover_under_way_holds_agents_and_nothing_is_resumed() {
    let serving = started_after_a_lost_session().await;
    serving.fixture.keeper.handing.store(true, SeqCst);

    lifted(&serving).await;

    assert_eq!(serving.fixture.guest.standin.resumes.load(SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_guest_heard_without_a_start_asking_is_never_lifted() {
    let serving = started_after_a_lost_session().await;
    // The generation's lifts look at its guest once its boot is kept.
    until("looked at", || serving.fixture.keeper.lifting.booted()).await;

    tokio::time::sleep(Duration::from_millis(300)).await;

    assert_eq!(serving.fixture.guest.standin.resumes.load(SeqCst), 0);
    assert!(!serving.fixture.keeper.lifting.asked());
}

#[test]
fn only_the_stop_a_guest_saved_as_its_session_was_lost_is_lifted() {
    let stop = |why: &str| {
        json!({"ok": true, "stop": {"state": "stopped", "why": why,
            "epoch": {"run": Token::new(), "stops": 2}}})
    };

    assert_eq!(lost(&stop(LOST)).unwrap().stops, 2);
    for why in ["person", "recording", "restarted", "lapsed", "revoked"] {
        assert!(lost(&stop(why)).is_none(), "{why}");
    }
    assert!(lost(&json!({"ok": true, "stop": {"state": "clear"}})).is_none());
}

#[test]
fn a_guest_is_counted_started_only_when_both_boots_are_known_and_differ() {
    assert!(booted(Some("boot-1"), Some("boot-2")));
    assert!(!booted(Some("boot-1"), Some("boot-1")), "the same boot");
    assert!(
        !booted(None, Some("boot-1")),
        "an unknown last boot is never a boot"
    );
    assert!(!booted(Some("boot-1"), None), "nor is one not heard now");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_guests_boot_is_kept_in_the_station_folder_as_it_is_heard() {
    let serving = started_after_a_lost_session().await;

    // Said booted since boot-1 once the boot heard now is kept.
    until("kept, and said booted", || {
        serving.fixture.keeper.lifting.booted()
    })
    .await;

    assert_eq!(kept_boot(&serving).as_deref(), Some("boot-2"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unknown_last_boot_lifts_nothing() {
    let serving = serving_of(with_boots(None, "boot-2"), true).await;

    lifted(&serving).await;

    assert_eq!(serving.fixture.guest.standin.resumes.load(SeqCst), 0);
    assert!(!serving.fixture.keeper.lifting.booted());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_keeper_restarted_with_no_guest_boot_since_lifts_nothing() {
    let first = started_after_a_lost_session().await;
    until("kept", || kept_boot(&first).as_deref() == Some("boot-2")).await;

    let fixture = first
        .end()
        .after(crate::vm::keeper::program::Program::built("b1"));
    let serving = serving_of(fixture, true).await;
    lifted(&serving).await;

    assert_eq!(serving.fixture.guest.standin.resumes.load(SeqCst), 0);
    assert!(!serving.fixture.keeper.lifting.booted());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_second_ask_in_the_same_generation_lifts_nothing_more() {
    let serving = started_after_a_lost_session().await;
    serving.fixture.keeper.stop.note_stop(true).unwrap();
    lifted(&serving).await;
    serving.fixture.keeper.stop.note_stop(false).unwrap();

    lifted(&serving).await;

    assert_eq!(serving.fixture.guest.standin.resumes.load(SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restart_during_maintenance_is_lifted_at_its_end() {
    let serving = started_after_a_lost_session().await;
    let keeper = serving.fixture.keeper.clone();
    crate::test_support::under_maintenance(
        keeper.lifecycle.home(),
        &keeper.vm,
        crate::vm::lifecycle::record::Phase::Open,
    );
    lifted(&serving).await;
    let held = serving.fixture.guest.standin.resumes.load(SeqCst);

    let mut record = keeper.lifecycle.record(&keeper.vm).unwrap().unwrap();
    record.maintenance = None;
    keeper.lifecycle.keep_record(&record).unwrap();
    lifted(&serving).await;

    assert_eq!(held, 0, "nothing lifts while the maintenance holds");
    assert_eq!(serving.fixture.guest.standin.resumes.load(SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn work_an_agent_started_that_may_still_run_holds_agents_and_nothing_is_resumed() {
    for said in ["running", "unknown"] {
        let fixture = with_boots(Some("boot-1"), "boot-2");
        let leftovers = json!({"ok": true, "leftovers": said});
        answering_with(&fixture, "boot-2", Arc::new(move || leftovers.clone()));
        let serving = serving_of(fixture, true).await;

        lifted(&serving).await;

        assert_eq!(
            serving.fixture.guest.standin.resumes.load(SeqCst),
            0,
            "{said}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_persons_stop_noted_after_the_checks_holds_agents_and_nothing_is_resumed() {
    let fixture = with_boots(Some("boot-1"), "boot-2");
    let stop = fixture.keeper.stop.clone();
    // Noted as the last check is answered, before the Resume is said.
    answering_with(
        &fixture,
        "boot-2",
        Arc::new(move || {
            stop.note_stop(true).unwrap();
            json!({"ok": true, "leftovers": "none"})
        }),
    );
    let serving = serving_of(fixture, true).await;

    lifted(&serving).await;

    assert_eq!(serving.fixture.guest.standin.resumes.load(SeqCst), 0);
    assert!(
        serving
            .fixture
            .keeper
            .stop
            .stop_revision()
            .unwrap()
            .is_some()
    );
}
