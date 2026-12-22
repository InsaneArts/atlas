//! Who may act on the helper, and what is still unsettled: one controller at
//! a time ([`Controller`], a file lock per helper account), a marker of every
//! mutation whose outcome is unknown until verified recovery clears it, and
//! the short-lived [`Lease`] a viewer holds while a person has control.
//! A command an agent starts with `run` lets go of the lock once it is sent
//! and is marked as one, so other agents' actions go on beside it while
//! recovery still waits for it. An exclusive command additionally reserves
//! the turn against other agents, leaving the person free to take control.
//! Beside the lock and the marker it keeps labels for people and agents:
//! which host session holds control, which waits, and which claimed each
//! pending change. Nothing here decides anything by them.
pub mod asks;
mod busy;
mod by_generation;
mod commands;
mod executor;
#[cfg(test)]
mod faults;
pub mod interrupt;
mod lease;
mod marker;
mod notes;
mod privacy;
mod run_groups;
#[cfg(test)]
mod tests;
mod turns;
mod wait;

pub(crate) use busy::seconds;
pub use executor::{ExecutorClaims, record_executor};
pub use lease::Lease;
pub use lease::{ActionPermit, SharedLease};
pub use notes::Note;
pub use privacy::{HoldKind, PrivateHold, Visible};
#[cfg(any(test, feature = "test-support"))]
pub use wait::WaitEvent;
#[cfg(any(test, feature = "test-support"))]
use wait::WaitHook;
pub use wait::poll;

use busy::busy_command;
use by_generation::ByGeneration;
use executor::claim_executor_running;
use marker::{Unsettled, pending};

use crate::interrupt::{Hold, Interrupt};
use atlas_core::{
    config::home,
    desktop::Desktop,
    error::{Code, Error, Result},
    files::{LockFile, open_lock, probe_write},
    host::{HostSession, Key, Label},
};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// How long an agent's command that changes the helper waits for another
/// Atlas command to let go of it, unless told otherwise: long enough for the
/// usual command ahead, short enough that the wait and a default command
/// stay within an agent tool's two-minute limit.
pub const CONTROL_WAIT: Duration = Duration::from_secs(30);

/// The longest a command may be told to wait for control: as long as the
/// longest run.
pub const CONTROL_WAIT_MAX: Duration = Duration::from_secs(600);

/// The most commands agents started with `run` that may run at once, so
/// the helper keeps connections free for reads and other actions.
pub(crate) const RUNNING_COMMANDS_MAX: usize = 8;

/// The most notes of commands read at once, each read a process lookup.
pub const NOTES_READ: usize = 128;

/// What an acquisition may go on beside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beside {
    /// Nothing pending at all, running or not.
    Nothing,
    /// Commands agents started with `run` that are still running. Every
    /// other pending outcome still refuses.
    Commands,
}

/// What control is taken for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purpose {
    /// Recovery, setup and removal: refused while any pending change is
    /// still being carried out, so never beside a running command.
    Recovery,
    /// A change, going on beside what it names.
    Change(Beside),
}

/// A mutation still being carried out. For its lifetime it holds an
/// exclusive lock on a file named for its generation, so any process can tell
/// work in progress from an outcome nothing will settle. Its marker entry
/// outlives it until the outcome is acknowledged.
#[must_use = "dropping it at once reports the mutation as abandoned"]
#[derive(Debug)]
pub struct Pending {
    generation: String,
    live: PathBuf,
    /// The claim file, exclusively locked for as long as it is open.
    lock: LockFile,
    /// Keeps a signal's stop waiting until the claim file is let go.
    _hold: Hold,
}

impl std::ops::Deref for Pending {
    type Target = str;
    fn deref(&self) -> &str {
        self.generation()
    }
}

impl Pending {
    /// The generation this mutation is recorded under.
    pub fn generation(&self) -> &str {
        &self.generation
    }

    /// Whether the claim path still names the file this claim locked.
    fn names_own_file(&self) -> bool {
        let (named, held) = (fs::symlink_metadata(&self.live), self.lock.0.metadata());
        matches!((named, held), (Ok(a), Ok(b)) if (a.dev(), a.ino()) == (b.dev(), b.ino()))
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        // Only an unlocked claim file is ever removed by others, and a
        // replacement can only appear once this one is gone, so a path that
        // still names the locked file stays ours until it is removed here.
        if self.names_own_file() && !claim_executor_running(&self.lock.0, &self.live) {
            remove_claim(&self.live);
        }
    }
}

fn remove_claim(live: &Path) {
    match fs::remove_file(live) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return,
        _ => {}
    }
    #[cfg(test)]
    assert!(!faults::claim_removal_stops(), "interrupted cleanup");
    let _ = fs::remove_file(live.with_extension("executor.live"));
}

/// Exclusive control of one helper, held until dropped.
#[derive(Debug)]
pub struct Ownership {
    _lock: LockFile,
    /// The note that the person holds this ownership through a viewer, gone
    /// with it.
    person: Option<PathBuf>,
    /// The generation of the person's lease that note holds: a private hold
    /// names it, and is honoured only while the note still does.
    generation: Option<String>,
    /// The note naming the host session that holds it, gone before the lock
    /// is, so the lock is never free while a note still names its holder.
    holder: Option<PathBuf>,
}

impl Drop for Ownership {
    fn drop(&mut self) {
        for note in [&self.holder, &self.person].into_iter().flatten() {
            let _ = fs::remove_file(note);
        }
    }
}

/// One pending change, as far as people and agents are told of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cause {
    pub generation: String,
    /// Whether a live process is still carrying it out.
    pub running: bool,
    /// Whether it is a command an agent started with `run`, still running
    /// under its own claim: work under way, not an unknown outcome.
    pub command: bool,
    /// The host session that claimed it, when one is recorded.
    pub session: Option<Key>,
}

/// Controller exclusion and pending-mutation state for one desktop, keyed
/// by the desktop's own name so a changed socket path cannot admit a second
/// controller or hide a pending mutation.
#[derive(Clone)]
pub struct Controller {
    directory: PathBuf,
    lock: PathBuf,
    /// A viewer taking control skips an agent's reservation. It still needs
    /// the controller lock, a known outcome and a valid lease.
    personal: bool,
    marker: PathBuf,
    marker_lock: PathBuf,
    /// Present while the person holds control through a viewer, so whoever
    /// finds the controller busy is told to wait for them.
    person: PathBuf,
    /// Present while the person has stopped agents: kept on the person's
    /// side, so a Stop holds even while the helper's input service is down.
    stopped: PathBuf,
    /// Present while the person signs the helper in to an account, beside
    /// the person's note: the screen is hidden from agents meanwhile.
    private: PathBuf,
    /// How many times a private hold began or ended, never removed: a read
    /// of the screen is kept only when it did not change meanwhile.
    private_generation: PathBuf,
    /// The process groups of agents' finished commands that left something
    /// running, kept until nothing in them runs.
    run_groups: PathBuf,
    /// The groups of agents' finished commands that could not be recorded
    /// there, by the generation of the claim kept for each.
    unrecorded_runs: PathBuf,
    /// The desktop this controller is for.
    desktop: Desktop,
    name: String,
    /// How long [`Controller::acquire`] may keep trying, in all, while
    /// another controller has the lock, before answering busy. Zero
    /// answers at once.
    wait: Duration,
    /// When that wait runs out, shared by every acquire and every clone.
    until: Option<Instant>,
    /// Whether a Stop ends the wait and refuses control taken after one.
    heeds_stop: bool,
    /// Told when [`Controller::acquire`] starts waiting and when it stops.
    #[cfg(any(test, feature = "test-support"))]
    on_wait: Option<WaitHook>,
    /// The stop a signal asks: it refuses control from then on, and waits
    /// for the changes this controller has under way.
    interrupt: Interrupt,
    /// The host session this controller's changes are claimed for, so one
    /// of unknown outcome can be shown to the session that made it. A label
    /// only: what blocks and what recovery clears never depend on it.
    label: Option<Label>,
    /// Which host session claimed each pending generation, beside the marker.
    causes: PathBuf,
    /// Which pending generations are commands agents started with `run`,
    /// beside the marker.
    commands: PathBuf,
    /// Who started each of those commands, beside the marker.
    running: PathBuf,
    /// Which host session holds control right now, beside the lock.
    holder: PathBuf,
    /// The commands waiting for control, one note each, in the order they
    /// take it.
    waiting: PathBuf,
}

impl Controller {
    /// The person's questions about this helper's agents, and what they
    /// allowed, kept beside the Stop: a wait for an answer ends on Stop too.
    pub fn asks(&self) -> asks::Asks {
        asks::Asks::at(
            self.directory.join(format!("{}.asks", self.name)),
            self.directory.join(format!("{}.allowed.json", self.name)),
            self.stopped.clone(),
        )
    }
}

impl Controller {
    /// # Errors
    ///
    /// Returns an error when this account's home is unavailable.
    pub fn new(desktop: &Desktop) -> Result<Self> {
        Ok(Self::in_directory(
            desktop,
            &home()?.join("Library/Caches/Atlas"),
        ))
    }

    /// Hold the controller locks uninstall leaves behind while a fresh
    /// installation replaces its app. No settings remain to name a
    /// particular desktop, so any unfinished change or Stop blocks it.
    ///
    /// # Errors
    ///
    /// Refuses unreadable, busy or unresolved controller state.
    pub fn exclude_previous(directory: &Path) -> Result<Vec<LockFile>> {
        if fs::symlink_metadata(directory).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            return Ok(Vec::new());
        }
        real_directory(directory)?;
        Self::exclude_listed(directory, fs::read_dir(directory)?)
    }

    fn exclude_listed(
        directory: &Path,
        entries: impl Iterator<Item = std::io::Result<fs::DirEntry>>,
    ) -> Result<Vec<LockFile>> {
        let mut locks = Vec::new();
        let mut held = std::collections::HashMap::new();
        let blocked = || {
            Error::new(
                Code::Busy,
                "An earlier helper still has work or a Stop recorded. Run atlas init to set it up again, then update.",
            )
        };
        let retained = |name: &str| name.ends_with(".lock") && name != "update.lock";
        let identity = |info: fs::Metadata| (info.dev(), info.ino());
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            if retained(&name.to_string_lossy().to_ascii_lowercase()) {
                let file = atlas_core::files::try_open_plain(&entry.path())?.ok_or_else(blocked)?;
                fs2::FileExt::try_lock_shared(&file).map_err(|e| blocked().with_source(e))?;
                held.insert(name, identity(file.metadata()?));
                locks.push(LockFile(file));
            }
        }

        // read_dir may buffer entries before a prior controller publishes
        // its pending marker and releases its lock. Check again only after
        // holding every retained lock, including the marker writers' locks.
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let file = entry.file_name();
            let name = file.to_string_lossy().to_ascii_lowercase();
            if (retained(&name) && held.remove(&file) != Some(identity(entry.metadata()?)))
                || name.ends_with(".uncertain.json")
                || name.ends_with(".live")
                || name.ends_with(".stopped")
                || name.ends_with(".run-groups.json")
                || name.ends_with(".run-unrecorded.json")
            {
                return Err(blocked());
            }
        }
        if !held.is_empty() {
            return Err(blocked());
        }
        Ok(locks)
    }

    /// The controller of the hidden login `uid`, with its state in
    /// `directory`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn at(uid: u32, directory: &Path) -> Self {
        Self::in_directory(&Desktop::from(atlas_core::user::User { uid }), directory)
    }

    /// Locating state is read-only; the directory appears with the first lock.
    fn in_directory(desktop: &Desktop, directory: &Path) -> Self {
        let id = desktop.id();
        let name = id.as_str();
        Self {
            directory: directory.to_owned(),
            lock: directory.join(format!("{name}.lock")),
            personal: false,
            marker: directory.join(format!("{name}.uncertain.json")),
            marker_lock: directory.join(format!("{name}.state.lock")),
            person: directory.join(format!("{name}.person")),
            stopped: directory.join(format!("{name}.stopped")),
            private: directory.join(format!("{name}.signing-in")),
            private_generation: directory.join(format!("{name}.private-gen")),
            run_groups: directory.join(format!("{name}.run-groups.json")),
            unrecorded_runs: directory.join(format!("{name}.run-unrecorded.json")),
            desktop: desktop.clone(),
            name: name.to_owned(),
            wait: Duration::ZERO,
            until: None,
            heeds_stop: false,
            #[cfg(any(test, feature = "test-support"))]
            on_wait: None,
            interrupt: Interrupt::process().clone(),
            label: None,
            causes: directory.join(format!("{name}.causes.json")),
            commands: directory.join(format!("{name}.commands.json")),
            running: directory.join(format!("{name}.running.json")),
            holder: directory.join(format!("{name}.holder.json")),
            waiting: directory.join(format!("{name}.waiting")),
        }
    }

    /// This controller, trying for up to `wait` to take control. The wait
    /// is one allowance, starting now, for every acquire of this controller
    /// and its clones: each spends what it waits, and the next gets what is
    /// left. It blocks the calling thread, so only a command-line process
    /// whose command is its only work may be given one; a server (viewer,
    /// MCP, watch) never is.
    #[must_use]
    pub fn waiting(mut self, wait: Duration) -> Self {
        self.wait = wait;
        self.until = Some(Instant::now() + wait);
        self
    }

    /// A fixture whose positive configured wait allowance has already ended.
    ///
    /// # Panics
    ///
    /// Panics when `wait` is zero: the fixture retains a configured wait.
    #[cfg(any(test, feature = "test-support"))]
    pub fn waiting_with_spent_allowance(mut self, wait: Duration) -> Self {
        assert!(!wait.is_zero(), "the fixture retains a configured wait");
        self.wait = wait;
        self.until = Some(Instant::now());
        self
    }

    /// What remains of this command's shared control-wait allowance.
    pub fn remaining(&self) -> Duration {
        self.remaining_at(Instant::now())
    }

    fn remaining_at(&self, now: Instant) -> Duration {
        self.until
            .map_or(Duration::ZERO, |until| until.saturating_duration_since(now))
    }

    /// This controller, for a command the person's Stop refuses: once
    /// agents are stopped, a wait ends with `stopped`, and control the
    /// lock gives after waiting is refused too. With no wait, the Stop is
    /// the caller's to check.
    #[must_use]
    pub fn heeding_stop(mut self) -> Self {
        self.heeds_stop = true;
        self
    }

    /// This controller, telling `hook` when a wait for another controller
    /// begins and when it ends. A try that takes control at once, or is
    /// refused at once, waits for nothing and tells nothing. A process that
    /// exits while waiting (`std::process::exit`, a signal) never tells
    /// [`WaitEvent::Ended`].
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn on_wait(mut self, hook: impl Fn(WaitEvent) + Send + Sync + 'static) -> Self {
        self.on_wait = Some(std::sync::Arc::new(hook));
        self
    }

    /// This controller, claiming its changes and holding control for host
    /// `session`, as labels only.
    #[must_use]
    pub fn labelled(mut self, session: Option<&HostSession>) -> Self {
        self.label = session.map(HostSession::label);
        self
    }

    /// This controller, stopped by `interrupt` instead of this process's
    /// signals.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn interrupted_by(mut self, interrupt: Interrupt) -> Self {
        self.interrupt = interrupt;
        self
    }

    /// The stop a signal asks of this controller's command.
    pub fn interrupt(&self) -> &Interrupt {
        &self.interrupt
    }

    /// Whether this process may keep its locks and claims here at all. An
    /// agent's sandbox may forbid writing, and the error then says so.
    ///
    /// # Errors
    ///
    /// Refuses a state folder that is not a real one of this account, and one this process
    /// cannot write.
    pub fn writable(&self) -> Result<()> {
        self.refuse_linked_directory()?;
        probe_write(&self.directory)
    }

    /// Refuse a state folder that is there but not a real one of this account.
    fn refuse_linked_directory(&self) -> Result<()> {
        if fs::symlink_metadata(&self.directory).is_ok() {
            real_directory(&self.directory)?;
        }
        Ok(())
    }

    /// The state folder, made if missing, and refused when it is a link:
    /// locks and records kept through a link would be another folder's once
    /// the link is changed or removed, and a second controller could take a
    /// lock of its own.
    fn make_directory(&self) -> Result<()> {
        fs::create_dir_all(&self.directory)
            .map_err(|error| Error::writing(&self.directory, error))?;
        real_directory(&self.directory)
    }

    /// Take control. Recovery is refused while any pending change is still
    /// being carried out; anything else while any change is pending at all,
    /// a command an agent started included.
    ///
    /// # Errors
    ///
    /// Refuses invalid storage, another controller, active commands or pending recovery as
    /// required by the requested mode.
    pub fn acquire(&self, recovery: bool) -> Result<Ownership> {
        self.acquire_for(if recovery {
            Purpose::Recovery
        } else {
            Purpose::Change(Beside::Nothing)
        })
    }

    /// Take control for service replacement, refusing a stalled marker writer
    /// even when interruption of other sessions is permitted.
    ///
    /// # Errors
    ///
    /// Refuses what [`Controller::acquire`] refuses, and a marker lock still held after
    /// `marker_wait`.
    pub fn acquire_for_service_change(
        &self,
        recovery: bool,
        marker_wait: Duration,
    ) -> Result<Ownership> {
        let lock = self.take_lock()?;
        let _marker = self.lock_marker_within(marker_wait)?;
        if recovery {
            self.read_nothing_running()?;
        } else {
            Self::require_unsettled_beside(self.read_unsettled(), Beside::Nothing)?;
        }
        Ok(self.owning(lock))
    }

    /// [`Controller::acquire`] for an agent's own action, going on beside
    /// commands still running under their own claims.
    ///
    /// # Errors
    ///
    /// Refuses another input controller or unresolved non-command mutations. Existing
    /// registered commands may continue beside the acquired ownership.
    pub fn acquire_beside_commands(&self) -> Result<Ownership> {
        self.acquire_for(Purpose::Change(Beside::Commands))
    }

    /// [`Controller::acquire`] for `purpose`.
    fn acquire_for(&self, purpose: Purpose) -> Result<Ownership> {
        let lock = self.take_lock()?;
        // A command whose leftover work could not be recorded is settled
        // once it is, or once that work ended.
        self.settle_unrecorded_runs();
        match purpose {
            Purpose::Recovery => self.require_nothing_running()?,
            Purpose::Change(beside) => self.require_admission(beside, self.personal)?,
        }
        Ok(self.owning(lock))
    }

    /// [`Controller::acquire`] for a cleanup, and whether an earlier
    /// outcome is unknown. While one is, a cleanup still stops background
    /// jobs and checks collected copies, which recover nothing and change no
    /// app, and leaves every other step to after recovery; it holds control
    /// as any change does, so recovery cannot begin while it runs, and its
    /// own changes are claimed as any change's are. A command still running,
    /// the person's control and a Stop refuse it as they refuse any change.
    ///
    /// # Errors
    ///
    /// Refuses another controller and a command still running. An unknown outcome is not a
    /// refusal here; it is the returned `bool`.
    pub fn acquire_for_cleanup(&self) -> Result<(Ownership, bool)> {
        let lock = self.take_lock()?;
        self.settle_unrecorded_runs();
        let unknown = match self.require_known_beside(Beside::Nothing) {
            Ok(()) => false,
            Err(error) if error.code == Code::Uncertain => true,
            Err(error) => return Err(error),
        };
        Ok((self.owning(lock), unknown))
    }

    /// The controller lock, taken as [`Controller::take`] takes it.
    fn take_lock(&self) -> Result<LockFile> {
        // Nothing new starts once a signal asked this command to stop.
        self.interrupt.check()?;
        self.make_directory()?;

        let lock = open_lock(&self.lock)?;
        self.take(&lock)?;

        Ok(lock)
    }

    /// Ownership of `lock`, held, with the note naming its holder.
    fn owning(&self, lock: LockFile) -> Ownership {
        Ownership {
            _lock: lock,
            person: None,
            generation: None,
            holder: self.note_holder(),
        }
    }

    /// Name this controller's host session beside the lock it now holds, or
    /// clear the note an earlier holder left when it has none: a label for
    /// whoever finds the helper busy. The note's path, when one was written.
    fn note_holder(&self) -> Option<PathBuf> {
        let Some(label) = &self.label else {
            let _ = fs::remove_file(&self.holder);
            return None;
        };

        Note::now(Some(label))
            .and_then(|note| note.write(&self.holder).ok())
            .map(|()| self.holder.clone())
    }

    /// The holder note, as written, when there is one that parses. Whether
    /// its command still runs is the reader's to check.
    pub fn holder_note(&self) -> Option<Note> {
        Note::read(&self.holder)
    }

    /// Bounded display candidates; the reply's frozen batch checks liveness.
    pub fn waiting_candidates(&self) -> Vec<Note> {
        turns::candidates(&self.waiting)
    }

    /// [`Controller::waiting_candidates`] as read at `now`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn waiting_candidates_at(&self, now: std::time::SystemTime) -> Vec<Note> {
        turns::candidates_at(&self.waiting, now)
    }

    pub fn running_candidates(&self) -> Vec<Note> {
        let marked = self.commands();
        let mut notes: Vec<_> = by_generation::read::<ByGeneration<Note>>(&self.running)
            .into_iter()
            .filter(|(generation, _)| self.running_command(&marked, generation))
            .map(|(_, note)| note)
            .take(NOTES_READ)
            .collect();
        notes.sort_by_key(|note| note.since);
        notes
    }

    /// The notes of the commands waiting for control now, oldest first:
    /// for apps to show who waits, never to decide who goes next.
    pub fn waiting_notes(&self) -> Vec<Note> {
        let mut notes = turns::waiting(&self.waiting);
        notes.sort_by_key(|note| note.since);
        notes
    }

    /// Waiting notes only when the bounded read accounted for every entry.
    /// An incomplete read cannot establish that service replacement is idle.
    pub fn checked_waiting_notes(&self) -> Option<Vec<Note>> {
        turns::checked_waiting(&self.waiting)
    }

    /// The notes of the commands agents started with `run` that still run,
    /// oldest first: such a command holds no control while it runs, so
    /// only its note names a session on its first command. For apps to
    /// show who acts, never to decide who may.
    pub fn running_notes(&self) -> Vec<Note> {
        let marked = self.commands();
        let mut notes: Vec<Note> = by_generation::read::<ByGeneration<Note>>(&self.running)
            .into_iter()
            .filter(|(generation, note)| marked.contains(generation) && note.live())
            .map(|(_, note)| note)
            .collect();
        notes.sort_by_key(|note| note.since);
        notes
    }

    /// The notes of the commands agents started with `run` whose change is
    /// still pending, live or not: a command killed on its session's first
    /// command leaves no record, and only its note names that session, as
    /// its record would have. For naming whose an unknown outcome is, never
    /// to decide anything.
    pub fn pending_notes(&self) -> Vec<Note> {
        let Ok(pending) = self.pending() else {
            return Vec::new();
        };
        by_generation::read::<ByGeneration<Note>>(&self.running)
            .into_iter()
            .filter(|(generation, _)| pending.contains(generation))
            .map(|(_, note)| note)
            .collect()
    }

    /// Where the holder note is kept, for tests that stand in for another
    /// command's.
    #[cfg(any(test, feature = "test-support"))]
    pub fn holder_path(&self) -> &Path {
        &self.holder
    }

    /// Where the groups agents' finished commands left running are kept,
    /// for tests that break it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn run_groups_path(&self) -> &Path {
        &self.run_groups
    }

    /// Where the screen's privacy generation is kept, for tests that break it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn private_generation_path(&self) -> &Path {
        &self.private_generation
    }

    /// Where the marker of pending changes is kept, for tests that break it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn marker_path(&self) -> &Path {
        &self.marker
    }

    /// Where the marker's lock is kept, for tests that hold or break it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn marker_lock_path(&self) -> &Path {
        &self.marker_lock
    }

    /// Whether the person stopped agents, as noted on their side.
    pub fn stop_noted(&self) -> bool {
        self.stopped.exists()
    }

    /// Note that the person stopped agents (`on`), or let them go on.
    ///
    /// # Errors
    ///
    /// Returns failures reading or updating this controller identity's private stop marker.
    pub fn note_stop(&self, on: bool) -> Result<()> {
        self.refuse_linked_directory()?;
        if on {
            self.make_directory()?;
            fs::write(&self.stopped, b"").map_err(|error| Error::writing(&self.directory, error))
        } else {
            match fs::remove_file(&self.stopped) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    Err(Error::writing(&self.directory, error))
                }
                _ => Ok(()),
            }
        }
    }

    /// [`Controller::acquire_for_person`], for the tests of crates above.
    ///
    /// # Errors
    ///
    /// Refuses what [`Controller::acquire_for_person`] refuses.
    #[cfg(any(test, feature = "test-support"))]
    pub fn acquire_for_person_for_test(&self) -> Result<Ownership> {
        self.acquire_for_person(Beside::Commands)
    }

    /// [`Controller::acquire`] for the person's control through a viewer:
    /// while it is held, others hear that the person has control. Beside
    /// [`Beside::Commands`], a command an agent started keeps running beside
    /// it, as it does beside other agents' actions; beside
    /// [`Beside::Nothing`], one still running refuses it. The person's note
    /// holds a new lease generation, which a private hold names.
    pub(crate) fn acquire_for_person(&self, beside: Beside) -> Result<Ownership> {
        let personal = Self {
            personal: true,
            ..self.clone()
        };
        let mut ownership = personal.acquire_for(Purpose::Change(beside))?;
        // No earlier lease holds control now: a hold it left is cleared
        // before the new lease could be taken for its holder.
        self.clear_stale_private()?;
        let generation = atlas_core::files::token();
        fs::write(&self.person, generation.as_bytes())
            .map_err(|error| Error::writing(&self.directory, error))?;
        ownership.person = Some(self.person.clone());
        ownership.generation = Some(generation);
        Ok(ownership)
    }

    /// Refuse while any change is pending, a command still running
    /// included.
    ///
    /// # Errors
    ///
    /// Refuses unresolved earlier mutations or failures reading their ownership records;
    /// unknown state is never taken as settled.
    pub fn require_known(&self) -> Result<()> {
        self.require_known_beside(Beside::Nothing)
    }

    /// Refuse while an outcome is unknown. A command still running is not
    /// unknown: beside commands it is let through; otherwise it answers
    /// `busy`, held by an agent, so nobody is told to recover it.
    ///
    /// # Errors
    ///
    /// Refuses an unknown outcome, an unreadable marker, and a running command unless `beside`
    /// lets it through.
    pub fn require_known_beside(&self, beside: Beside) -> Result<()> {
        // Recheck for a caller already holding control, including a viewer's lease.
        self.require_admission(beside, true)
    }

    fn require_admission(&self, beside: Beside, can_join_reserved: bool) -> Result<()> {
        if !self.marker.try_exists()? {
            return Ok(());
        }

        // The earlier reservation probe only schedules waiters. Decide from
        // the same locked read that accounts for every pending generation.
        let state = self.unsettled();
        if !can_join_reserved && matches!(state, Ok(Unsettled::Commands { reserved: true })) {
            return Err(busy_command(Purpose::Change(Beside::Nothing)));
        }
        Self::require_unsettled_beside(state, beside)
    }

    /// Apply the acquisition rules to state read under the marker lock. A
    /// marker that cannot be read is an unknown outcome.
    fn require_unsettled_beside(unsettled: Result<Unsettled>, beside: Beside) -> Result<()> {
        let unknown = || {
            Error::new(
                Code::Uncertain,
                "The last action's outcome is unknown; Atlas waits until it is recovered.",
            )
        };
        match (unsettled, beside) {
            (Ok(Unsettled::Nothing), _) | (Ok(Unsettled::Commands { .. }), Beside::Commands) => {
                Ok(())
            }
            (Ok(Unsettled::Commands { .. }), Beside::Nothing) => {
                Err(busy_command(Purpose::Change(Beside::Nothing)))
            }
            (Ok(Unsettled::Unknown), _) => Err(unknown()),
            (Err(cause), _) => Err(unknown().with_source(cause)),
        }
    }

    /// Refuse recovery while a pending change is still being carried out:
    /// a command an agent started, or an executor that outlived its caller.
    /// Recovery never settles either.
    fn require_nothing_running(&self) -> Result<()> {
        let _lock = self.lock_marker()?;
        self.read_nothing_running()
    }

    /// Check running claims while the caller holds the marker lock.
    fn read_nothing_running(&self) -> Result<()> {
        let pending = pending(&self.marker)?;
        let marked = self.commands();
        if pending
            .iter()
            .any(|generation| self.running_command(&marked, generation))
        {
            return Err(busy_command(Purpose::Recovery));
        }
        if pending
            .iter()
            .any(|generation| self.in_progress(generation))
        {
            return Err(Error::new(
                Code::Busy,
                "An Atlas executor is still carrying out an action. Wait for it to end before recovering.",
            ));
        }

        Ok(())
    }
}

/// Refuse `directory` unless it is a real folder of this account, not a
/// link to one.
fn real_directory(directory: &Path) -> Result<()> {
    let metadata =
        fs::symlink_metadata(directory).map_err(|error| Error::writing(directory, error))?;
    if metadata.file_type().is_symlink()
        || !metadata.is_dir()
        || metadata.uid() != nix::unistd::getuid().as_raw()
    {
        return Err(Error::new(
            Code::State,
            format!(
                "{} is a link or not a folder of this account. Remove it, then try again.",
                directory.display()
            ),
        ));
    }

    Ok(())
}
