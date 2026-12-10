use super::*;
use std::sync::{
    Mutex,
    atomic::{AtomicU8, Ordering},
};

#[test]
fn only_a_screencapturekit_stream_the_helper_could_not_capture_gives_way_to_coregraphics() {
    assert!(falls_back(
        CaptureBackend::ScreenCaptureKit,
        Some(Code::Capture)
    ));
    for code in [
        Code::SessionChanged,
        Code::OnConsole,
        Code::Identity,
        Code::Permission,
        Code::Busy,
        Code::Transport,
    ] {
        assert!(
            !falls_back(CaptureBackend::ScreenCaptureKit, Some(code)),
            "{code:?} gave way"
        );
    }
    assert!(!falls_back(CaptureBackend::ScreenCaptureKit, None));
    assert!(!falls_back(
        CaptureBackend::CoreGraphics,
        Some(Code::Capture)
    ));
}

/// What a scripted source did, in order.
#[derive(Default)]
struct Log(Mutex<Vec<&'static str>>);

impl Log {
    fn take(&self) -> Vec<&'static str> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

/// A source that makes 2 × 1 pictures of one shade, or fails when told to.
struct Scripted {
    log: Arc<Log>,
    fail: Arc<Mutex<Option<Reason>>>,
    shade: Arc<AtomicU8>,
    sequence: u64,
}

impl Acquire for Scripted {
    async fn acquire(&mut self, budget: &Budget) -> Result<Picture, Reason> {
        self.log.0.lock().unwrap().push("acquire");
        if let Some(reason) = *self.fail.lock().unwrap() {
            return Err(reason);
        }
        self.sequence += 1;
        let mut pixels = FramePixels::reserve(budget, 2, 1)?;
        pixels
            .as_mut_slice()
            .fill(self.shade.load(Ordering::SeqCst));
        Ok(Picture {
            pixels,
            sequence: Positive::new(self.sequence).unwrap(),
            at: Instant::now(),
            display: [
                Measure::new(2.0).unwrap(),
                Measure::new(1.0).unwrap(),
                Measure::new(1.0).unwrap(),
            ],
            backend: Source::Cg,
            epoch: atlas_core::session::Epoch {
                uid: 501,
                capture_pid: 1,
                display: atlas_core::session::Display {
                    width: 2.0,
                    height: 1.0,
                    scale: 1.0,
                },
                security_session_id: 1,
                display_id: 1,
                input_pid: 1,
            },
            visible: None,
        })
    }

    async fn stop(&mut self) -> Result<(), Reason> {
        self.log.0.lock().unwrap().push("stop");
        Ok(())
    }

    async fn resize(&mut self, _longest: u32) -> Result<(), Reason> {
        self.log.0.lock().unwrap().push("resize");
        Ok(())
    }
}

fn scripted() -> (Scripted, Arc<Log>, Arc<Mutex<Option<Reason>>>) {
    let log = Arc::new(Log::default());
    let fail = Arc::new(Mutex::new(None));
    let source = Scripted {
        log: log.clone(),
        fail: fail.clone(),
        shade: Arc::default(),
        sequence: 0,
    };
    (source, log, fail)
}

/// A notice no input ever gives.
fn quiet() -> Arc<Notify> {
    Arc::new(Notify::new())
}

/// The privacy of a screen these tests never look at.
fn unseen() -> Visibility {
    Arc::new(|| None)
}

/// The next picture, asked for now, and when it was answered.
async fn next(handle: &mut Handle) -> (Arc<Picture>, tokio::time::Instant) {
    let demand = handle.want();
    let Latest::Picture(picture) = answer(handle, demand).await.latest else {
        panic!("no picture");
    };
    (picture, tokio::time::Instant::now())
}

/// The time between each of `count` pictures asked for one after another.
async fn gaps(handle: &mut Handle, count: usize) -> Vec<Duration> {
    let (_, mut previous) = next(handle).await;
    let mut gaps = Vec::new();
    for _ in 0..count {
        let (_, at) = next(handle).await;
        gaps.push(at - previous);
        previous = at;
    }
    gaps
}

/// The next answer to demand `demand` or a later one.
async fn answer(handle: &mut Handle, demand: u64) -> Answer {
    handle
        .answers
        .wait_for(|answer| answer.demand >= demand)
        .await
        .unwrap()
        .clone()
}

#[tokio::test(start_paused = true)]
async fn each_demand_gets_an_acquisition_begun_after_it() {
    let (source, log, _) = scripted();
    let budget = Budget::new(1024);
    let mut handle = spawn(source, budget.clone(), quiet(), unseen());
    let first = handle.want();
    let Latest::Picture(picture) = answer(&mut handle, first).await.latest else {
        panic!("no picture");
    };
    assert_eq!(picture.sequence.get(), 1);
    assert_eq!(budget.reserved(), 6, "the picture holds its charge");

    // Demands made together share the next acquisition.
    let (second, third) = (handle.want(), handle.want());
    let Latest::Picture(picture) = answer(&mut handle, third).await.latest else {
        panic!("no picture");
    };
    assert!(second < third);
    assert_eq!(picture.sequence.get(), 2);
    assert_eq!(log.take(), ["acquire", "acquire"]);
}

#[tokio::test(start_paused = true)]
async fn acquisitions_keep_their_cadence() {
    let (source, _, _) = scripted();
    let mut handle = spawn(source, Budget::new(1024), quiet(), unseen());
    let began = tokio::time::Instant::now();
    for _ in 0..4 {
        let demand = handle.want();
        answer(&mut handle, demand).await;
    }
    assert!(began.elapsed() >= 3 * CADENCE, "{:?}", began.elapsed());
}

#[tokio::test(start_paused = true)]
async fn a_failure_is_the_answer_and_the_next_demand_tries_again() {
    let (source, _, fail) = scripted();
    let mut handle = spawn(source, Budget::new(1024), quiet(), unseen());
    *fail.lock().unwrap() = Some(Reason::SourceStale);
    let demand = handle.want();
    assert!(matches!(
        answer(&mut handle, demand).await.latest,
        Latest::Failed(Reason::SourceStale)
    ));
    *fail.lock().unwrap() = None;
    let demand = handle.want();
    assert!(matches!(
        answer(&mut handle, demand).await.latest,
        Latest::Picture(_)
    ));
}

#[tokio::test(start_paused = true)]
async fn a_budget_that_cannot_hold_a_picture_fails_it() {
    let (source, _, _) = scripted();
    let mut handle = spawn(source, Budget::new(5), quiet(), unseen());
    let demand = handle.want();
    assert!(matches!(
        answer(&mut handle, demand).await.latest,
        Latest::Failed(Reason::BudgetExhausted)
    ));
}

#[tokio::test(start_paused = true)]
async fn without_demand_the_stream_is_given_back_and_closing_gives_it_back_too() {
    let (source, log, _) = scripted();
    let mut handle = spawn(source, Budget::new(1024), quiet(), unseen());
    let demand = handle.want();
    answer(&mut handle, demand).await;
    tokio::time::sleep(IDLE + 2 * CADENCE).await;
    assert!(matches!(handle.answers.borrow().latest, Latest::Idle));
    assert_eq!(log.take(), ["acquire", "stop"]);
    tokio::time::sleep(IDLE * 3).await;
    assert!(log.take().is_empty(), "an idle source stays quiet");
    handle.close().await;
    assert_eq!(log.take(), ["stop"]);
}

#[tokio::test(start_paused = true)]
async fn a_still_screen_is_read_less_often_but_never_less_than_four_times_a_second() {
    let (source, log, _) = scripted();
    let mut handle = spawn(source, Budget::new(1024), quiet(), unseen());
    let still_after = STILL_AFTER as usize;
    let gaps = gaps(&mut handle, 4 * still_after).await;
    let (moving, still) = gaps.split_at(still_after);
    assert!(moving.iter().all(|gap| *gap == CADENCE), "{moving:?}");
    assert!(still.iter().all(|gap| *gap == STILL_CADENCE), "{still:?}");
    // Each picture is still read anew for the demand it answers.
    assert_eq!(log.take().len(), 4 * still_after + 1);
}

#[tokio::test(start_paused = true)]
async fn a_changed_picture_brings_the_normal_cadence_back() {
    let (source, _, _) = scripted();
    let shade = source.shade.clone();
    let mut handle = spawn(source, Budget::new(1024), quiet(), unseen());
    let slow = gaps(&mut handle, STILL_AFTER as usize + 1).await;
    assert_eq!(slow.last(), Some(&STILL_CADENCE));
    shade.store(1, Ordering::SeqCst);
    assert_eq!(gaps(&mut handle, 2).await, [CADENCE, CADENCE]);
}

#[tokio::test(start_paused = true)]
async fn input_brings_the_normal_cadence_back_at_once() {
    let (source, _, _) = scripted();
    let input = Arc::new(Notify::new());
    let mut handle = spawn(source, Budget::new(1024), input.clone(), unseen());
    let slow = gaps(&mut handle, STILL_AFTER as usize + 1).await;
    assert_eq!(slow.last(), Some(&STILL_CADENCE));
    let wanted_at = tokio::time::Instant::now();
    let demand = handle.want();
    input.notify_one();
    answer(&mut handle, demand).await;
    assert_eq!(wanted_at.elapsed(), CADENCE);
    // The same picture again is not yet a still screen.
    let after = gaps(&mut handle, 3).await;
    assert!(after.iter().all(|gap| *gap == CADENCE), "{after:?}");
}

#[tokio::test(start_paused = true)]
async fn pictures_of_a_still_screen_are_each_new_and_a_failure_lets_the_last_go() {
    let (source, _, fail) = scripted();
    let budget = Budget::new(1024);
    let mut handle = spawn(source, budget.clone(), quiet(), unseen());
    let mut sequence = 0;
    for _ in 0..2 * STILL_AFTER {
        let (picture, _) = next(&mut handle).await;
        assert_eq!(picture.sequence.get(), sequence + 1, "never offered again");
        sequence = picture.sequence.get();
    }
    *fail.lock().unwrap() = Some(Reason::SourceStale);
    let demand = handle.want();
    answer(&mut handle, demand).await;
    assert_eq!(budget.reserved(), 0, "no picture is held after a failure");
    *fail.lock().unwrap() = None;
    assert_eq!(gaps(&mut handle, 1).await, [CADENCE]);
}

/// A source whose first picture comes too late.
struct LateOnce {
    source: Scripted,
    late: bool,
}

impl Acquire for LateOnce {
    async fn acquire(&mut self, budget: &Budget) -> Result<Picture, Reason> {
        if std::mem::take(&mut self.late) {
            self.source.log.0.lock().unwrap().push("late");
            return Err(Reason::SourceStale);
        }
        self.source.acquire(budget).await
    }

    async fn stop(&mut self) -> Result<(), Reason> {
        self.source.stop().await
    }
}

#[tokio::test(start_paused = true)]
async fn a_picture_that_came_too_late_is_read_again_at_once_and_the_new_one_answers() {
    let (source, log, _) = scripted();
    let late = LateOnce { source, late: true };
    let mut handle = spawn(late, Budget::new(1024), quiet(), unseen());
    let demand = handle.want();
    assert!(matches!(
        answer(&mut handle, demand).await.latest,
        Latest::Picture(_)
    ));
    assert_eq!(log.take(), ["late", "acquire"]);
}

#[tokio::test(start_paused = true)]
async fn a_picture_too_late_twice_in_a_row_is_the_answer() {
    let (source, log, fail) = scripted();
    *fail.lock().unwrap() = Some(Reason::SourceStale);
    let mut handle = spawn(source, Budget::new(1024), quiet(), unseen());
    let demand = handle.want();
    assert!(matches!(
        answer(&mut handle, demand).await.latest,
        Latest::Failed(Reason::SourceStale)
    ));
    assert_eq!(log.take(), ["acquire", "acquire"]);
}

#[tokio::test(start_paused = true)]
async fn any_other_failure_is_the_answer_without_reading_again() {
    let (source, log, fail) = scripted();
    *fail.lock().unwrap() = Some(Reason::SourceStartFailed);
    let mut handle = spawn(source, Budget::new(1024), quiet(), unseen());
    let demand = handle.want();
    assert!(matches!(
        answer(&mut handle, demand).await.latest,
        Latest::Failed(Reason::SourceStartFailed)
    ));
    assert_eq!(log.take(), ["acquire"]);
}

#[tokio::test]
async fn a_picture_is_marked_with_the_privacy_it_was_read_under() {
    let directory = tempfile::tempdir().unwrap();
    let controller = atlas_control::Controller::at(505, directory.path());
    let seen = controller.clone();
    let (source, _, _) = scripted();
    let mut handle = spawn(
        source,
        Budget::new(1024),
        quiet(),
        Arc::new(move || seen.screen_visible().ok()),
    );
    let before = controller.screen_visible().unwrap();
    let (shown, _) = next(&mut handle).await;
    assert_eq!(shown.visible, Some(before));

    let mut lease = atlas_control::Lease::new(Duration::from_secs(10));
    let token = lease.acquire(&controller).unwrap();
    let hold = atlas_control::PrivateHold {
        site: "github.com".to_owned(),
        kind: atlas_control::HoldKind::SignIn,
        browser: None,
    };
    lease.hide_screen(&controller, &token, &hold).unwrap();
    let (hidden, _) = next(&mut handle).await;
    assert_eq!(hidden.visible, None, "read while the screen was hidden");

    controller.end_private().unwrap();
    lease.release();
    let (after, _) = next(&mut handle).await;
    assert_eq!(after.visible, Some(controller.screen_visible().unwrap()));
    assert_ne!(after.visible, Some(before));
    handle.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_withheld_lane_is_said_and_reopened_with_backoff() {
    use atlas_client::test_support::{TAKEN_OPEN, vm_through_keeper};
    let directory = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
    let (client, keeper) = vm_through_keeper(directory.path());
    let mut live = Live::new(Arc::new(client), 640, CaptureBackend::CoreGraphics);
    let budget = Budget::new(atlas_core::frame_pipe::budget::BROKER_PIXELS);
    let open = |window: (&'static str, u64)| *keeper.window.lock().unwrap() = window;

    let shown = live.acquire(&budget).await.unwrap();
    assert!(!shown.pixels.as_slice().contains(&TAKEN_OPEN));
    open(("open", 1));
    assert_eq!(
        live.acquire(&budget).await.err(),
        Some(Reason::Hidden),
        "the frame taken while the window was open is withheld, and why is said"
    );

    let proofs = keeper.asked_for("observe").len();
    let (began, mut asked) = (Instant::now(), 0);
    while began.elapsed() < Duration::from_millis(1200) {
        assert_eq!(live.acquire(&budget).await.err(), Some(Reason::Hidden));
        asked += 1;
        tokio::time::sleep(CADENCE).await;
    }
    let reopened = keeper.asked_for("observe").len() - proofs;
    assert!(asked >= 15, "asked {asked} times");
    assert!(
        (1..=3).contains(&reopened),
        "{reopened} tries to open it again in {asked} asks"
    );

    open(("closed", 1));
    let shown = loop {
        match live.acquire(&budget).await {
            Ok(shown) => break shown,
            Err(reason) => {
                assert_eq!(reason, Reason::Hidden, "withheld for its reason until then");
                assert!(began.elapsed() < Duration::from_secs(10), "never reopened");
                tokio::time::sleep(CADENCE).await;
            }
        }
    };
    assert!(!shown.pixels.as_slice().contains(&TAKEN_OPEN));
    assert_eq!(
        keeper.asked_for("picture").len(),
        2,
        "one live picture before the window opened, one after"
    );
    live.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn maintenance_kept_in_the_vms_record_is_said_paused_from_the_first_frame() {
    use atlas_client::{
        test_support::{under_maintenance, vm_through_keeper},
        vm::lifecycle::record::Phase,
    };
    let directory = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
    let (client, keeper) = vm_through_keeper(directory.path());
    let id = client.desktop().id();
    let mut live = Live::new(Arc::new(client), 640, CaptureBackend::CoreGraphics);
    let budget = Budget::new(atlas_core::frame_pipe::budget::BROKER_PIXELS);
    live.acquire(&budget).await.unwrap();

    // Maintenance opens the VM's window, and its keeper ends the picture
    // as it does for any window that took the person's input.
    under_maintenance(directory.path(), &id, Phase::Open);
    *keeper.window.lock().unwrap() = ("open", 1);

    let began = Instant::now();
    while began.elapsed() < Duration::from_millis(1200) {
        assert_eq!(
            live.acquire(&budget).await.err(),
            Some(Reason::Paused),
            "paused for maintenance from the first frame, never hidden"
        );
        tokio::time::sleep(CADENCE).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_keepers_refusal_for_maintenance_is_said_paused_rather_than_hidden_or_unconfirmed() {
    use atlas_client::test_support::vm_through_keeper;
    let directory = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
    let (client, keeper) = vm_through_keeper(directory.path());
    let mut live = Live::new(Arc::new(client), 640, CaptureBackend::CoreGraphics);
    let budget = Budget::new(atlas_core::frame_pipe::budget::BROKER_PIXELS);
    live.acquire(&budget).await.unwrap();

    // The keeper cancels the picture as the window opens, and refuses the
    // drain that follows in its maintenance words.
    *keeper.refusing_once.lock().unwrap() = Some(serde_json::json!({
        "ok": false, "code": "busy", "holder": "person", "sent": false, "uncertain": false,
        "error": "This VM is under maintenance, so agents wait until it ends."
    }));
    *keeper.window.lock().unwrap() = ("open", 1);

    assert_eq!(live.acquire(&budget).await.err(), Some(Reason::Paused));
    assert!(
        keeper.refusing_once.lock().unwrap().is_none(),
        "the drain was asked, and refused"
    );
    assert_eq!(
        live.acquire(&budget).await.err(),
        Some(Reason::Paused),
        "said so until it may be opened again"
    );
}

#[tokio::test(start_paused = true)]
async fn a_new_size_reaches_the_source_once_before_its_next_acquisition() {
    let (source, log, _) = scripted();
    let mut handle = spawn(source, Budget::new(1024), quiet(), unseen());
    next(&mut handle).await;
    handle.set_longest(3000);
    handle.set_longest(3000);
    next(&mut handle).await;
    next(&mut handle).await;
    assert_eq!(log.take(), ["acquire", "resize", "acquire", "acquire"]);
}
