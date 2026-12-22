//! Window lists read by the daemon in the verified helper session.
use super::{Client, Verified};
use crate::last_capture;
use atlas_core::{
    error::{Code, Error, Result},
    protocol::OFF_SCREEN_WINDOWS,
    screen::windows::{Bounds, Shown, Window, from_reply, hit_windows, same_routing},
    transport::refusal,
};
use serde_json::{Value, json};
use std::time::Duration;

/// What the window list said of a look.
#[derive(Debug)]
pub(crate) enum Seen {
    /// The windows on screen, which stayed put through it.
    Stayed(Vec<Window>),
    /// The windows moved or changed while it ran.
    Moved,
    /// No window list was read for it.
    Unread,
}

/// Bound an ordinary window observation, including both sides of a remembered look.
pub(crate) const WINDOW_LOOKUP: Duration = Duration::from_secs(5);

fn window_list(reply: Value) -> Result<Shown> {
    if reply["ok"] == false {
        if reply["code"] == "bad-request" && reply["error"] == "unknown op 'windows'" {
            return Err(Error::new(
                Code::Daemon,
                "The helper is running an older Atlas that cannot list windows in its \
                 daemon; run atlas restart, then try again",
            ));
        }
        return Err(refusal(&reply));
    }
    from_reply(&reply)
        .ok_or_else(|| Error::new(Code::Windows, "The helper window list is unavailable"))
}

impl Client {
    /// Read windows without starting a process.
    pub(crate) async fn windows_in(
        &self,
        verified: Option<&Verified>,
        dock: bool,
        limit: Duration,
    ) -> Result<Shown> {
        let read = async {
            let pin = match verified {
                Some(verified) => verified.pin()?,
                None => self.verify().await?.pin()?,
            };
            self.window_read(
                json!({"op": "windows", "dock": dock, "session": pin}),
                limit,
            )
            .await
        };
        read.await.map_err(Error::certain)
    }

    /// Every ordinary window of the helper `verified` describes, on screen
    /// or not (hidden, minimized or on another Space), read without starting
    /// a process. Refused by a daemon that cannot list them.
    pub(crate) async fn ordinary_windows_in(
        &self,
        verified: &Verified,
        limit: Duration,
    ) -> Result<Shown> {
        verified.offering(
            OFF_SCREEN_WINDOWS,
            "The helper is running an older Atlas that cannot list windows off screen; run \
             atlas restart, then try again",
        )?;
        let request = json!({"op": "windows", "offScreen": true, "session": verified.pin()?});
        let shown = self
            .window_read(request, limit)
            .await
            .map_err(Error::certain)?;
        let mut numbers = std::collections::BTreeSet::new();
        if shown.windows.iter().any(|window| {
            window.layer != 0
                || window.number <= 0
                || u32::try_from(window.number).is_err()
                || window.pid <= 0
                || i32::try_from(window.pid).is_err()
                || !numbers.insert(window.number)
        }) {
            return Err(
                Error::new(Code::Windows, "The ordinary window list is ambiguous").certain(),
            );
        }
        Ok(shown)
    }

    /// The window list the daemon gives for `request`, within `limit`.
    async fn window_read(&self, request: Value, limit: Duration) -> Result<Shown> {
        let mut transport = self.transport.clone();
        transport.timeout = limit;
        window_list(transport.call(&request).await?)
    }

    /// Carry out `look`, remembering for this host session which windows it
    /// saw when a window read on either side shows they stayed put.
    pub(crate) async fn look<T>(
        &self,
        verified: &Verified,
        look: impl std::future::Future<Output = Result<T>>,
    ) -> Result<T> {
        self.look_seeing(verified, false, look)
            .await
            .map(|(result, _)| result)
    }

    /// [`Client::look`], with what the window list says of it: the windows
    /// on screen when they stayed put through the look. A look outside a host
    /// session reads no window list unless `need`ed.
    pub(crate) async fn look_seeing<T>(
        &self,
        verified: &Verified,
        need: bool,
        look: impl std::future::Future<Output = Result<T>>,
    ) -> Result<(T, Seen)> {
        if self.host_session.is_none() && !need {
            return Ok((look.await?, Seen::Unread));
        }
        let (before, result, after) = self.bracket_look(verified, true, look).await?;
        let unchanged = same_routing(&before.windows, &after.windows);
        self.remember_look(verified, unchanged.then_some(&before))?;
        let seen = if unchanged {
            Seen::Stayed(after.windows)
        } else {
            Seen::Moved
        };
        Ok((result, seen))
    }

    /// Return both snapshots for checking a look. An internal look never
    /// replaces the hit regions for the caller's next pointer action.
    pub(crate) async fn bracket_look<T>(
        &self,
        verified: &Verified,
        dock: bool,
        look: impl std::future::Future<Output = Result<T>>,
    ) -> Result<(Shown, T, Shown)> {
        let before = self.windows_in(Some(verified), dock, WINDOW_LOOKUP).await?;
        let result = look.await?;
        let after = self
            .windows_in(Some(verified), false, WINDOW_LOOKUP)
            .await?;
        Ok((before, result, after))
    }

    /// Remember what this host session last saw: `snapshot`, or that the
    /// windows moved under it when there is none. No host session keeps none.
    pub(crate) fn remember_look(
        &self,
        verified: &Verified,
        snapshot: Option<&Shown>,
    ) -> Result<()> {
        let Some(session) = &self.host_session else {
            return Ok(());
        };
        let epoch = &verified.session().epoch;
        let display = &epoch.display;
        let windows = snapshot.map(|snapshot| {
            hit_windows(
                &snapshot.windows,
                &Bounds::display(display.width, display.height),
                &snapshot.dock,
                &snapshot.starts,
            )
        });
        last_capture::remember_windows(self.output_dir()?, session.key(), windows.as_deref(), epoch)
    }
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;
