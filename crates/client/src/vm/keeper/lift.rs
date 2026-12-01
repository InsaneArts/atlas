//! The keeper's own lift of its guest's lost Stop once the VM was started.
//! A guest whose session with this Mac was lost, as it is when the VM stops
//! or restarts, saves a Stop of its own, so every start would leave agents
//! held. Told by a start that Atlas VM started it, or by the end of the
//! person's maintenance, and seeing the guest booted since the boot it last
//! heard, kept in the station folder so it lasts a keeper's restart, the
//! keeper lifts that Stop, and only that one, with the Resume the guest
//! keeps what it came to under: only while this Mac's Stop is clear (its own
//! Resume reads it again under its turn), no maintenance is kept, no update
//! hands the VM over, nothing here is pending, the guest says no work an
//! agent started may still run, and its Stop is the very one it saved as its
//! session was lost. A boot not known, then or now, is never taken for one.
//! The Resume is claimed before it is said and read back from the guest
//! before its claim is cleared, as the add's own Resume is; one whose word is
//! not known stays claimed for recovery. Anything else, a Stop noted
//! meanwhile above all, holds agents until the person resumes them. Nothing
//! here reads the person's Resume capability.
use super::{
    Keeper, Session,
    clients::{Telling, told},
    held, read, recover,
};
use crate::vm::maintenance::Kept;
use atlas_core::files::Token;
use atlas_session::{control::GuestStop, lane::LaneKind};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    time::Duration,
};

/// The guest's own Stop a lift after a start lets go of: its session with
/// this Mac lost.
const LOST: &str = "control-lost";
/// How long the guest has to answer a read the lift asks.
const ASKING: Duration = Duration::from_secs(10);
/// How long the guest has to apply the Resume.
const RESUMING: Duration = Duration::from_secs(30);
/// How long the station's pending changes are waited for.
const CLAIMING: Duration = Duration::from_secs(2);
/// The file in the station folder that keeps the guest's boot the keeper
/// last heard.
const BOOT: &str = "guest-boot";
/// The longest boot kept.
const LONGEST_BOOT: u64 = 256;

/// Whether a start, or the end of the person's maintenance, asked the
/// keeper to lift its guest's lost Stop.
#[derive(Debug, Default)]
pub(super) struct Lifting {
    asked: AtomicBool,
    waking: tokio::sync::Notify,
    booted: AtomicBool,
}

impl Lifting {
    /// Whether a lift is asked and not yet done: what a start waits on.
    pub(super) fn asked(&self) -> bool {
        self.asked.load(SeqCst)
    }

    /// Whether the live generation's guest booted since the boot heard
    /// before, so a Stop it saved as its session was lost came of a restart.
    pub(super) fn booted(&self) -> bool {
        self.booted.load(SeqCst)
    }
}

/// The guest's boot the keeper last heard, kept in the station folder
/// `folder`: none when none is kept or it cannot be read.
fn last_boot(folder: &Path) -> Option<String> {
    atlas_core::files::read_own(&folder.join(BOOT), LONGEST_BOOT)
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .filter(|boot| !boot.is_empty())
}

/// Keep `boot`, the guest's boot heard now, in the station folder `folder`:
/// best effort, as one not kept is a boot not known next time, never one
/// taken for a boot.
fn keep_boot(folder: &Path, boot: &str) {
    if boot.is_empty() || boot.len() as u64 > LONGEST_BOOT {
        return;
    }
    let _ = atlas_core::files::write_durable(&folder.join(BOOT), boot.as_bytes(), 0o600);
}

/// Whether the guest booted since `last`, the boot heard before, as `now`
/// says: never when either is not known.
fn booted(last: Option<&str>, now: Option<&str>) -> bool {
    matches!((last, now), (Some(last), Some(now)) if last != now)
}

impl Keeper {
    /// Atlas VM started the VM, as the start that asked it says, or the
    /// person's maintenance ended: its guest's lost Stop is looked at once
    /// its guest is heard.
    pub(super) fn lift_after_start(&self) {
        self.lifting.asked.store(true, SeqCst);
        self.lifting.waking.notify_one();
    }

    /// For the life of `session`: once its guest is heard, and whenever a
    /// start or a maintenance's end asks, lift the guest's lost Stop when it
    /// booted since the boot heard before and nothing else holds agents.
    /// Tried once a generation, unless the person's maintenance held it,
    /// which its end asks again.
    pub(super) async fn lifts(&self, session: &Session) {
        self.lifting.booted.store(false, SeqCst);
        // Its boot as the generation's own report read it: no lane of its own.
        let generation = session.control.generation();
        let now = self
            .shared
            .state()
            .reported(generation)
            .and_then(|report| report["boot"].as_str().map(str::to_owned));
        let folder = self.folder.clone();
        let kept = now.clone();
        let last = super::blocking(move || {
            let last = last_boot(&folder);
            if let Some(now) = kept.filter(|now| last.as_ref() != Some(now)) {
                keep_boot(&folder, &now);
            }
            Ok(last)
        })
        .await
        .ok()
        .flatten();
        self.lifting
            .booted
            .store(booted(last.as_deref(), now.as_deref()), SeqCst);
        let mut tried = false;
        loop {
            if self.lifting.asked() {
                if !tried {
                    tried = self
                        .lift_lost_stop(session, last.as_deref(), now.as_deref())
                        .await;
                }
                self.lifting.asked.store(false, SeqCst);
            }
            self.lifting.waking.notified().await;
        }
    }

    /// Lift `session`'s guest's lost Stop when it booted since `last`, as
    /// `now`, or its own hello when the generation's report did not say,
    /// says, and nothing else holds agents. Whether it was tried: not while
    /// the person's maintenance holds the VM, whose end asks again.
    async fn lift_lost_stop(
        &self,
        session: &Session,
        last: Option<&str>,
        now: Option<&str>,
    ) -> bool {
        if !matches!(held::kept(self).await.0, Kept::None) {
            return false;
        }
        self.lift_if_booted(session, last, now).await;
        true
    }

    async fn lift_if_booted(&self, session: &Session, last: Option<&str>, now: Option<&str>) {
        if self.handing.load(SeqCst) {
            return;
        }
        let stop = self.stop.clone();
        let quiet =
            super::blocking(move || Ok((stop.stop_revision()?, stop.pending_within(CLAIMING)?)))
                .await;
        if !matches!(quiet, Ok((None, pending)) if pending.is_empty()) {
            return;
        }
        let Some(hello) = heard(session, &json!({"op": "hello"})).await else {
            return;
        };
        let said = hello["machine"]["boot"].as_str();
        if now.is_none()
            && let Some(said) = said
        {
            let (folder, said) = (self.folder.clone(), said.to_owned());
            let _ = super::blocking(move || {
                keep_boot(&folder, &said);
                Ok(())
            })
            .await;
        }
        if !booted(last, now.or(said)) {
            return;
        }
        self.lifting.booted.store(true, SeqCst);
        let Some(only) = lost(&hello) else {
            return;
        };
        let left = heard(session, &json!({"op": "leftovers"})).await;
        if !left.is_some_and(|left| left["ok"] == true && left["leftovers"] == "none") {
            return;
        }
        let change = Token::new();
        let Some(_claim) = self.claim(&change).await else {
            return;
        };
        let told = told(
            self,
            Telling::Resume(None, Some((change.clone(), only))),
            RESUMING,
        )
        .await;
        // Never said: nothing of it can be carried out.
        let known = told["said"] == false
            || told["ok"] != true
            || recover::outcome(session, &change)
                .await
                .is_some_and(|read| {
                    atlas_session::control::Outcome::of_kept(&read["reply"]).is_some()
                });
        if known && self.clear_claim(&change).await {
            super::change::settled(self, &json!({"op": "settle", "changes": [change]})).await;
        }
    }
}

/// The guest's own Stop its `hello` says it saved as its session with this
/// Mac was lost; none for any other, a clear one included.
fn lost(hello: &Value) -> Option<GuestStop> {
    if hello["ok"] != true {
        return None;
    }
    GuestStop::of_hello(hello).filter(|stop| stop.why.as_deref() == Some(LOST))
}

/// The guest's last answer to the read `request` in `session`; none when it
/// did not answer whole in time.
async fn heard(session: &Session, request: &Value) -> Option<Value> {
    let mut last = None;
    read(session, LaneKind::Read, request, ASKING, |line| {
        last = Some(line);
        true
    })
    .await
    .ok()?;
    serde_json::from_str(&last?).ok()
}

#[cfg(test)]
#[path = "lift_tests.rs"]
mod tests;
