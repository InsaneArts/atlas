//! A task record and the window's live identity must agree before cleanup.
//! This bounded list can only veto a close. Another task's first possible
//! use revokes the permission before dispatch, even if logging then fails.
//! Loss, eviction and legacy records all leave the window alone.
use super::{Client, Key, Owned, State, record::Claim};
use atlas_core::{
    error::{Code, Error, Result},
    files::{self, Lock},
};
use std::{path::Path, time::Duration};

const FILE: &str = "window-claims-v1.json";
const LIMIT: usize = 256;

pub(super) struct Grants(Vec<(Key, Claim)>);

impl Grants {
    pub(super) fn read(output: &Path) -> Result<Option<Self>> {
        let Some(file) = files::try_open_plain(&output.join(FILE))? else {
            return Ok(Some(Self(Vec::new())));
        };
        // A broken v1 list proves no window is exclusive. Drop all its
        // permissions on the next write. I/O failures still block dispatch.
        const BYTES: u64 = 256 * 1024;
        let bytes = files::read_up_to(file, BYTES + 1)?;
        let Ok(entries) = serde_json::from_slice::<Vec<(Key, Claim)>>(&bytes) else {
            return Ok(None);
        };
        if bytes.len() as u64 > BYTES
            || entries.len() > LIMIT
            || entries
                .iter()
                .any(|(_, claim)| !matches!(claim.owned(), Some(Owned::Window { .. })))
        {
            return Ok(None);
        }
        Ok(Some(Self(entries)))
    }

    pub(super) fn allows(&self, task: &Key, owned: &Owned, at: u64) -> bool {
        let expected = Claim::new(owned, State::Made, at);
        self.0
            .iter()
            .any(|(key, claim)| key == task && *claim == expected)
    }

    fn update(output: &Path, change: impl FnOnce(&mut Vec<(Key, Claim)>)) -> Result<()> {
        // A cancelled blocking task can outlive the controller. Serialize
        // its update with the next command and never write a stale snapshot.
        let lock = files::open_lock(&output.join("window-claims.lock"))?;
        files::lock_within(&lock, Lock::Exclusive, Duration::from_millis(250))
            .map_err(|cause| unreadable().with_source(cause.0))?;
        let before = Self::read(output)?;
        let mut entries = before
            .as_ref()
            .map(|known| known.0.clone())
            .unwrap_or_default();
        change(&mut entries);
        if before.is_none_or(|known| entries != known.0) {
            let bytes = serde_json::to_vec(&entries)?;
            files::write_atomic(&output.join(FILE), &bytes, 0o600)?;
            std::fs::File::open(output)?.sync_all()?;
        }
        Ok(())
    }
}

fn unreadable() -> Error {
    Error::new(
        Code::State,
        "Could not verify the browser windows reserved for cleanup",
    )
}

pub(super) fn grant(output: &Path, key: &Key, owned: &[Owned], at: u64) -> Result<()> {
    Grants::update(output, |entries| {
        for item in owned
            .iter()
            .filter(|item| matches!(item, Owned::Window { .. }))
        {
            entries.push((key.clone(), Claim::new(item, State::Made, at)));
        }
        entries.drain(..entries.len().saturating_sub(LIMIT));
    })
}

/// Actions that can reuse a window already open in the helper. An
/// unknown target (including personal input) may use any such window.
pub(crate) enum WindowUse {
    Input(Option<atlas_core::actions::Expect>),
    Open(Option<String>),
}

impl WindowUse {
    /// A drag can end in another application. Later keys in a sequence
    /// remain constrained to the app but may reach a different window.
    pub(crate) fn input(
        expect: Option<&atlas_core::actions::Expect>,
        actions: &[atlas_core::actions::Action],
    ) -> Self {
        use atlas_core::actions::{Action, Expect};
        if actions
            .iter()
            .any(|action| matches!(action, Action::Drag { .. }))
        {
            return Self::Input(None);
        }
        if actions.len() > 1 {
            return Self::Input(expect.and_then(|target| Expect::new(target.pid()).ok()));
        }
        Self::Input(expect.cloned())
    }

    fn selects(&self, owned: &Owned) -> bool {
        let Owned::Window {
            app,
            pid,
            start,
            number,
        } = owned
        else {
            return false;
        };
        match self {
            Self::Input(Some(expect)) => {
                expect.pid() == *pid
                    && expect
                        .instance()
                        .is_none_or(|process| process.start == *start)
                    && expect.window().is_none_or(|target| target == *number)
            }
            Self::Open(Some(name)) => crate::agent::same_browser(name, app),
            Self::Input(None) | Self::Open(None) => true,
        }
    }

    /// The caller still holds control. No disk wait on the runtime
    /// thread and no event dispatched if protection could not be saved.
    pub(crate) async fn protect(self, client: &Client) -> Result<()> {
        let output = client.output_dir()?.to_owned();
        let actor = client
            .task
            .as_ref()
            .filter(|_| client.actor == crate::client::Actor::Agent)
            .map(|task| task.key().clone());
        tokio::task::spawn_blocking(move || {
            if std::fs::symlink_metadata(output.join(FILE))
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
            {
                return Ok(());
            }
            Grants::update(&output, |entries| {
                entries.retain(|(key, claim)| {
                    Some(key) == actor.as_ref()
                        || claim.owned().is_some_and(|owned| !self.selects(&owned))
                });
            })
        })
        .await
        .map_err(|cause| {
            Error::new(Code::State, "Browser window protection did not finish").with_source(cause)
        })?
    }
}
