//! A machine desktop's display, kept awake and woken. Its screen is its
//! own and is seen only through pictures: asleep, it draws nothing, a
//! picture of it is black, and nothing an agent does there wakes it. So
//! its daemon holds it awake for as long as it runs, sets its own
//! account's screen saver never to start by itself as it starts serving,
//! wakes it then, and wakes it before a picture, which is refused, never
//! taken black, when it stays asleep.
//!
//! Never for the hidden login: its display is the person's Mac's own, and
//! theirs to let sleep.
use std::{future::Future, time::Duration};

/// Why no picture of a machine desktop was taken, in the person's words,
/// when its display stayed asleep.
pub(super) const ASLEEP: &str = "The VM's display is asleep and did not wake, so no picture of \
     it was taken. If it stays asleep, open the VM's window and click in it.";

/// How long a machine's display told to wake is waited for.
const WAKING: Duration = Duration::from_secs(5);
/// How often it is looked at meanwhile.
const LOOK: Duration = Duration::from_millis(100);
/// How long a display just woken is given to draw before a picture.
const DRAWING: Duration = Duration::from_millis(300);

/// A desktop's display, as its daemon may keep it awake.
#[derive(Clone, Copy)]
pub(super) struct Display {
    /// Whether it is asleep now.
    pub(super) asleep: fn() -> bool,
    /// Tell macOS the person is active, which wakes it: whether macOS took
    /// that.
    pub(super) wake: fn() -> bool,
    /// Hold it awake for the rest of this process: whether it is held.
    pub(super) hold: fn() -> bool,
    /// Set this account's screen saver never to start by itself, as this
    /// process may without root: whether it was set. A guest set up before
    /// its setup did so gets it this way.
    pub(super) settle: fn() -> bool,
    /// How long it is waited for once told to wake.
    pub(super) waking: Duration,
}

impl Display {
    /// The person's Mac's own, as the hidden login has it: never read as
    /// asleep, never woken, never held awake and its settings never
    /// touched.
    pub(super) const PERSONS: Self = Self {
        asleep: || false,
        wake: || false,
        hold: || false,
        settle: || false,
        waking: Duration::ZERO,
    };

    /// A machine's own.
    pub(super) const OWN: Self = Self {
        asleep: atlas_native::native::power::display_asleep,
        wake: atlas_native::native::power::declare_user_activity,
        hold: atlas_native::native::power::keep_awake,
        settle: crate::machine::setup::own_screen_saver_never,
        waking: WAKING,
    };

    /// Hold it awake from now, set its account's screen saver never to
    /// start, and wake it: what a machine's daemon does as it starts
    /// serving, whatever the guest's own settings say. Safe to repeat.
    pub(super) fn keep(self) {
        // Best effort, each alone: a picture wakes it again, and says so
        // when it cannot.
        let _ = (self.hold)();
        let _ = (self.settle)();
        let _ = (self.wake)();
    }

    /// Whether it is awake for a picture: woken when it was asleep, waited
    /// for within its bound, and given a moment to draw. Its sleep is read
    /// and it is woken through `off`, which runs each off the runtime, as
    /// both ask the system and may wait on it, and says none when it could
    /// not run one now. A display that could not be read is not known to be
    /// awake: it is looked at again, and not taken for awake within the
    /// bound unless a look says so.
    pub(super) async fn awake<F>(self, off: impl Fn(fn() -> bool) -> F) -> bool
    where
        F: Future<Output = Option<bool>>,
    {
        if off(self.asleep).await == Some(false) {
            return true;
        }
        let mut slept = false;
        let woken = async {
            let mut told = false;
            loop {
                match off(self.asleep).await {
                    Some(false) => return,
                    // Told to wake once, by the first look that finds it
                    // asleep and can tell it.
                    Some(true) => {
                        slept = true;
                        if !told {
                            told = off(self.wake).await.is_some();
                        }
                    }
                    None => {}
                }
                tokio::time::sleep(LOOK).await;
            }
        };
        if tokio::time::timeout(self.waking, woken).await.is_err() {
            return false;
        }
        if slept {
            tokio::time::sleep(DRAWING).await;
        }
        true
    }
}

#[cfg(test)]
#[path = "awake_tests.rs"]
mod tests;
