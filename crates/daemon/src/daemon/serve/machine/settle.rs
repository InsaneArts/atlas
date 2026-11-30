//! A machine desktop's first setup, settled. macOS asks once more at an
//! app's first picture after Screen Recording is allowed: whether it may
//! record without the system's window picker, in an alert of its own with
//! Allow and Open System Settings. So once Screen Recording and
//! Accessibility are both allowed, the guest takes one picture of its own,
//! kept by no one, while the person is still at the VM's window; waits a
//! moment for the alert, and for the person to answer it; and then leaves
//! the desktop empty: the System Settings it opened asked to quit, and so
//! the app that draws macOS's first prompts, which stay open behind it
//! once their switches are on. Nothing is answered here, and nothing is
//! ended by force: the person decides, in the normal way, and what does
//! not quit when asked is theirs to close.
//!
//! The alert is drawn by the app that draws every alert a service of macOS
//! asks through, in whatever language, so its windows alone do not say
//! whose it is. Only an alert that shows after the guest's own picture, on
//! a screen that had none, is taken for the one that picture raised: the
//! guest says it asks only of that one. An alert open already is someone
//! else's to name: the picture waits until it is gone, and nothing is quit
//! or said settled over it. A window list that cannot be read says
//! nothing: never that an alert is gone.
//!
//! An alert closed with Open System Settings allowed nothing, and the next
//! picture brings it back: the guest looks once more after an alert goes,
//! and goes on after the second, however that one was closed. Both
//! permissions are read again right before anything is quit; one turned
//! off meanwhile is waited for, and the pictures taken again.
//!
//! All of it is the first setup's alone. It is kept begun the first time a
//! daemon finds a permission missing, and settled once done: a guest that
//! starts allowed with nothing kept was set up before, and is settled as it
//! is, with no picture taken and no app asked to quit.
use atlas_core::{
    files::{read_limited, try_open_plain, write_durable},
    screen::windows::Window,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    future::Future,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio::time::Instant;

/// The app that draws the alerts macOS's services ask through, by its
/// bundle and by the name its windows carry, which no language changes.
const ALERTS: &str = "com.apple.UserNotificationCenter";
const ALERTS_OWNER: &str = "UserNotificationCenter";
/// The app that draws macOS's first prompt for Screen Recording and for
/// Accessibility.
const FIRST_PROMPTS: &str = "com.apple.accessibility.universalAccessAuthWarn";
/// System Settings.
const SETTINGS: &str = "com.apple.systempreferences";

/// How often the two permissions are looked at until both are allowed.
const LOOK: Duration = Duration::from_secs(2);
/// How many pictures are tried until one is taken or an alert shows.
const PICTURES: u32 = 3;
/// The longest side of the picture taken, in pixels: it is kept by no one.
const SIDE: u32 = 64;
/// How long macOS is given to show its alert after a picture, and how
/// often it is looked for meanwhile.
const APPEARING: Duration = Duration::from_secs(4);
const APPEAR: Duration = Duration::from_millis(500);
/// How often an alert that is open is looked at while the person is likely
/// at the VM's window, for how long, and how often after that.
const EAGER: Duration = Duration::from_secs(1);
const EAGERLY: Duration = Duration::from_secs(30 * 60);
const LATER: Duration = Duration::from_secs(60);
/// How many alerts of its own are waited for: the first, and the one a
/// picture brings back when the first was closed without Allow.
const ALERTS_WAITED: u32 = 2;

/// The longest the record may be.
const LIMIT: u64 = 4096;

const VERSION: u32 = 1;

/// The windows among `windows` in which macOS asks the person something in
/// an alert of its own, by number: each a window of the app that draws
/// them, by its name, and by its bundle too where `bundle_id` can read it.
pub(super) fn alerts(windows: &[Window], bundle_id: fn(i64) -> Option<String>) -> BTreeSet<i64> {
    windows
        .iter()
        .filter(|window| window.owner.as_deref() == Some(ALERTS_OWNER))
        .filter(|window| bundle_id(window.pid).is_none_or(|bundle| bundle == ALERTS))
        .map(|window| window.number)
        .collect()
}

/// What the guest does to settle its setup, and how it reads it.
pub(super) trait Setup: Send + Sync {
    /// Whether Screen Recording and Accessibility are both allowed.
    fn allowed(&self) -> bool;
    /// Take one picture of the screen, kept by no one: whether one was
    /// taken.
    fn look(&self) -> impl Future<Output = bool> + Send;
    /// The windows of macOS's alerts open now, by number: none when the
    /// window list cannot be read.
    fn alerts(&self) -> impl Future<Output = Option<BTreeSet<i64>>> + Send;
    /// Ask the System Settings the guest opened to quit.
    fn quit_settings(&self) -> impl Future<Output = ()> + Send;
    /// Ask the app that draws macOS's first prompts, left open once their
    /// switches are on, to quit.
    fn close_first_prompts(&self) -> impl Future<Output = ()> + Send;
}

/// How the guest's first setup stands, as its hello says it.
#[derive(Debug, Default)]
pub(super) struct Standing {
    /// Settled: set once its daemon has looked, a guest set up before at
    /// once.
    pub(super) settled: AtomicBool,
    /// macOS asks in an alert the guest's own picture raised, open still.
    pub(super) asking: AtomicBool,
}

/// What the guest kept of its first setup: whether a daemon of it found a
/// permission missing, and whether it is settled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Kept {
    version: u32,
    begun: bool,
    settled: bool,
}

/// Where the guest keeps it, beside its records.
pub(super) struct Record(PathBuf);

impl Record {
    pub(super) fn at(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// As kept: nothing yet when none was, none when it cannot be read.
    fn read(&self) -> Option<Kept> {
        let Some(file) = try_open_plain(&self.0).ok()? else {
            return Some(Kept::default());
        };
        let bytes = read_limited(file, LIMIT)?;
        serde_json::from_slice::<Kept>(&bytes)
            .ok()
            .filter(|kept| kept.version == VERSION)
    }

    /// Keep `kept`: whether it was.
    fn keep(&self, kept: Kept) -> bool {
        let kept = Kept {
            version: VERSION,
            ..kept
        };
        serde_json::to_vec(&kept).is_ok_and(|bytes| write_durable(&self.0, &bytes, 0o600).is_ok())
    }
}

/// Settle the guest's first setup, once: `standing` says it is settled
/// from then, and meanwhile whether macOS asks in the alert its picture
/// raised, as its hello does. A guest set up before, or whose record
/// cannot be read, is settled as it is.
pub(super) async fn watch(guest: &impl Setup, record: &Record, standing: &Standing) {
    let first = match record.read() {
        // Unreadable: nothing is known to be this setup's to finish, and
        // every daemon that starts would quit System Settings again.
        None => false,
        Some(kept) if kept.settled => false,
        // Set up before, by an Atlas that kept none of this. Best effort:
        // one not kept is found set up before again at the next start.
        Some(kept) if !kept.begun && guest.allowed() => {
            record.keep(Kept {
                settled: true,
                ..kept
            });
            false
        }
        // Kept begun before anything else, so a daemon that starts again
        // once both are allowed still settles it. One that cannot be kept
        // is settled by this daemon alone.
        Some(kept) => {
            if !kept.begun {
                record.keep(Kept {
                    begun: true,
                    ..kept
                });
            }
            true
        }
    };
    if !first {
        standing.settled.store(true, SeqCst);
        return;
    }
    loop {
        while !guest.allowed() {
            tokio::time::sleep(LOOK).await;
        }
        asked(guest, standing).await;
        // Read again right before anything is quit: the person may have
        // been long at an alert, and nothing is tidied while a switch is
        // off. One turned off meanwhile is waited for, and macOS asked
        // again.
        if guest.allowed() {
            break;
        }
    }
    guest.quit_settings().await;
    guest.close_first_prompts().await;
    // Best effort: one not kept is settled for this daemon, and settled
    // once more by the next to start.
    record.keep(Kept {
        version: VERSION,
        begun: true,
        settled: true,
    });
    standing.settled.store(true, SeqCst);
}

/// Take a picture, so macOS asks now what it asks at one, and wait for the
/// person to answer the alert it raised, `standing` saying it asks for as
/// long as that alert is open; then once more, as an alert closed without
/// Allow comes back at the next picture.
async fn asked(guest: &impl Setup, standing: &Standing) {
    for _ in 0..ALERTS_WAITED {
        let raised = raised(guest).await;
        if raised.is_empty() {
            return;
        }
        standing.asking.store(true, SeqCst);
        gone(guest, &raised).await;
        standing.asking.store(false, SeqCst);
    }
}

/// The alert windows the guest's own picture raised: those that show after
/// it on a screen that had none. Empty once a picture was taken and none
/// showed, or no picture could be taken in a few tries and none showed
/// either. A picture is looked after whether or not it was taken: one can
/// fail over the very alert it raised.
async fn raised(guest: &impl Setup) -> BTreeSet<i64> {
    for _ in 0..PICTURES {
        cleared(guest).await;
        let taken = guest.look().await;
        let shown = appeared(guest).await;
        if taken || !shown.is_empty() {
            return shown;
        }
    }
    BTreeSet::new()
}

/// How long until the next look at an alert waited for since `began`.
fn pace(began: Instant) -> Duration {
    if began.elapsed() < EAGERLY {
        EAGER
    } else {
        LATER
    }
}

/// Wait until no alert of macOS's is open: one open before the guest's
/// picture is not that picture's, and the person answers it first. A list
/// that cannot be read is not known to be clear.
async fn cleared(guest: &impl Setup) {
    let began = Instant::now();
    while guest.alerts().await.is_none_or(|open| !open.is_empty()) {
        tokio::time::sleep(pace(began)).await;
    }
}

/// The alert windows that show within [`APPEARING`] of now: none when the
/// list was read and macOS showed none in that time, as once the person
/// has allowed it. A list that cannot be read is looked at until it can.
async fn appeared(guest: &impl Setup) -> BTreeSet<i64> {
    let began = Instant::now();
    loop {
        let late = began.elapsed() + APPEAR > APPEARING;
        match guest.alerts().await {
            Some(open) if !open.is_empty() => return open,
            Some(_) if late => return BTreeSet::new(),
            _ => {}
        }
        tokio::time::sleep(if late { pace(began) } else { APPEAR }).await;
    }
}

/// Wait until none of the alert windows `raised` is open, as the person
/// answers them. A list that cannot be read is no word that they are gone.
async fn gone(guest: &impl Setup, raised: &BTreeSet<i64>) {
    let began = Instant::now();
    while guest
        .alerts()
        .await
        .is_none_or(|open| !open.is_disjoint(raised))
    {
        tokio::time::sleep(pace(began)).await;
    }
}

/// The machine's own setup, as macOS gives it to this process.
pub(super) struct Own(pub(super) Arc<super::Machine>);

impl Setup for Own {
    fn allowed(&self) -> bool {
        (self.0.daemon.screen.recording)() && atlas_native::native::accessibility_trusted()
    }

    async fn look(&self) -> bool {
        let screen = self.0.daemon.screen;
        if !super::display_awake(&self.0.daemon, &self.0.blocking).await {
            return false;
        }
        // As an agent's own screenshot is taken, under the same checks, and
        // dropped here.
        let shot = crate::daemon::capture::screenshot(
            &screen,
            self.0.daemon.source.clone(),
            Some(SIDE),
            false,
            None,
            None,
            Box::pin(std::future::pending()),
        )
        .await;
        shot["ok"] == true
    }

    async fn alerts(&self) -> Option<BTreeSet<i64>> {
        let screen = self.0.daemon.screen;
        // It reads the window list, so it runs off the runtime.
        tokio::task::spawn_blocking(move || {
            (screen.windows)()
                .ok()
                .map(|windows| alerts(&windows, screen.bundle_id))
        })
        .await
        .ok()
        .flatten()
    }

    async fn quit_settings(&self) {
        // Best effort, as its own Quit does it: one that stays open is the
        // person's to close.
        let _ = tokio::task::spawn_blocking(|| atlas_native::native::apps::quit(SETTINGS)).await;
    }

    async fn close_first_prompts(&self) {
        // Best effort, asked as its own Quit asks and never ended: a prompt
        // that stays is the person's to close. launchd starts the app again
        // when macOS next has something to ask.
        let _ =
            tokio::task::spawn_blocking(|| atlas_native::native::apps::quit(FIRST_PROMPTS)).await;
    }
}

#[cfg(test)]
#[path = "settle_tests.rs"]
mod tests;
