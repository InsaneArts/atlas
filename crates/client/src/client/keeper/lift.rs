//! What a start this command made left agents to on its VM. Told that Atlas
//! VM started it, the VM's keeper lifts the Stop its guest saved as its
//! session with this Mac was lost, when nothing else holds agents
//! (`vm::keeper`'s own lift). The start waits a moment for that, then says
//! why agents still wait, if they do: this Mac's Stop, the person's or an
//! update's, first, then the guest's own.
use crate::client::Client;
use atlas_core::error::{Code, Error};
use serde_json::json;
use std::time::{Duration, Instant};

/// How long a start waits for its keeper's lift.
const LIFTING: Duration = Duration::from_secs(20);
/// How often the keeper is asked whether it lifts still.
const EVERY: Duration = Duration::from_millis(250);

impl Client {
    /// Tell the VM's keeper that Atlas VM says the VM runs, so it dials its
    /// session at once, and, after a start this command made (`started`),
    /// lifts its guest's lost Stop: best effort, as it dials again by itself
    /// after its wait, and an older keeper refuses it.
    pub(crate) async fn wake_keeper(&self, started: bool) {
        if let Ok(keeper) = self.keeper().await {
            let _ = keeper.one(&json!({"op": "wake", "started": started})).await;
        }
    }

    /// Why agents still wait on the VM this command started, once its
    /// keeper's lift is done or a moment passed: none once they go on. The
    /// person's own Stop is said at once, as no lift ends it; a keeper still
    /// lifting, or with no session yet, is said as the VM still starting.
    pub(crate) async fn held_after_start(&self) -> Option<Error> {
        if self.stop_marked() {
            return Some(self.stopped());
        }
        let until = Instant::now() + LIFTING;
        let mut settling = self.keeper_settling().await;
        while settling && Instant::now() < until {
            tokio::time::sleep(EVERY).await;
            settling = self.keeper_settling().await;
        }
        if self.stop_marked() {
            return Some(self.stopped());
        }
        if settling {
            return Some(Error::new(
                Code::NotReady,
                format!(
                    "{} is still starting; agents go on once it is ready.",
                    self.selected.name
                ),
            ));
        }
        self.guest_stopped().await
    }

    /// Whether the VM's keeper says it still lifts its guest's lost Stop,
    /// or holds no session with it yet. A keeper that does not answer says
    /// neither.
    async fn keeper_settling(&self) -> bool {
        let Ok(keeper) = self.keeper().await else {
            return false;
        };
        keeper
            .one(&json!({"op": "hello"}))
            .await
            .is_ok_and(|hello| {
                hello["ok"] == true && (hello["lifting"] == true || hello["live"] != true)
            })
    }
}
