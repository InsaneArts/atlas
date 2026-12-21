//! What a task's record says it made in the helper. A record keeps Atlas's
//! own names only (tokens, plan IDs, app names), never a file's name or
//! path. What a newer build writes that this one does not know is kept as
//! it was on every rewrite, so a record never loses a claim to an older
//! build.
use super::{Name, Task};
use crate::collect::ReceiptId;
use atlas_core::{
    error::{Code, Error, Result},
    files::Token,
    host::Key,
    lenient::Lenient,
    process::Start,
    protocol::{Expected, How, JobId, JobState},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The record format this build writes. A record of a later version is
/// read, never rewritten.
pub(crate) const VERSION: u32 = 1;
/// The most entries `owned` keeps.
pub(crate) const OWNED: usize = 256;
/// The most cleanups a record keeps note of, unfinished ones aside.
const CLEANUPS: usize = 16;
/// The most background jobs a record keeps note of.
const JOBS: usize = 64;
/// The most collections a record keeps note of.
const OUTPUTS: usize = 64;

/// What a task's record says of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub(crate) version: u32,
    pub key: Key,
    pub session: Key,
    /// The ATLAS_TASK name; none for a session's default task.
    pub(crate) name: Option<Name>,
    /// When the task's first claim was written, in milliseconds since 1970.
    pub started: u64,
    pub(crate) updated: u64,
    /// What the task made, oldest first.
    #[serde(default)]
    pub(crate) owned: Vec<Entry>,
    /// The cleanups that covered this task's work, oldest first. Written
    /// only when there is one, so a record without stays as earlier builds
    /// wrote it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) cleanups: Vec<CleanupNote>,
    /// Who took over this task's work after its session ended, when
    /// someone did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) adopted_by: Option<Adoption>,
    /// The background jobs the task started, oldest first: the person's
    /// side's copy of each one's identity, which a stop must agree with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) jobs: Vec<JobEntry>,
    /// The collections of files the task made, oldest first, by their
    /// receipts; the files' names and paths are kept in the receipts only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) outputs: Vec<OutputEntry>,
    /// Fields a later build keeps here, as it wrote them.
    #[serde(flatten)]
    pub(crate) later: Map<String, Value>,
}

impl Record {
    /// A new record of `task`, first written `now`.
    pub fn new(task: &Task, now: u64) -> Self {
        Self {
            version: VERSION,
            key: task.key().clone(),
            session: task.session().clone(),
            name: task.name().cloned(),
            started: now,
            updated: now,
            owned: Vec::new(),
            cleanups: Vec::new(),
            adopted_by: None,
            jobs: Vec::new(),
            outputs: Vec::new(),
            later: Map::new(),
        }
    }

    /// Note that the task started `job`, or what became of it. A job
    /// already listed keeps the identity first noted for it, which a stop
    /// must agree with: only how far it got changes, and only when the
    /// identity seen now is that one. Room is made by forgetting the oldest
    /// ended job once [`JOBS`] are listed; a job that may still run is
    /// never forgotten, so with none ended the new one is refused.
    pub(crate) fn noted_job(&mut self, job: JobEntry) -> Noted {
        if let Some(known) = self.jobs.iter_mut().find(|known| known.id == job.id) {
            if known.expected != job.expected {
                return Noted::Disagrees;
            }
            known.state = job.state;
            known.how = job.how;
            known.ended_at = job.ended_at;
            return Noted::Yes;
        }
        if self.jobs.len() >= JOBS {
            let Some(place) = self.jobs.iter().position(JobEntry::ended) else {
                return Noted::Full;
            };
            self.jobs.remove(place);
        }
        self.jobs.push(job);
        Noted::Yes
    }

    /// The job `id` this task started, when it is listed.
    pub(crate) fn job(&self, id: &JobId) -> Option<&JobEntry> {
        self.jobs.iter().find(|job| job.id == *id)
    }

    /// Note a collection the task made, keeping the newest [`OUTPUTS`].
    pub(crate) fn noted_output(&mut self, output: OutputEntry) {
        if self.outputs.len() >= OUTPUTS {
            self.outputs.remove(0);
        }
        self.outputs.push(output);
    }

    /// Note that the task is about to make `owned`, or made it, `now`. A
    /// thing already listed takes the new state where it is. Each open by
    /// name keeps its own claim, so activating an app does not erase the
    /// claim of its launch. When the list is full, room is made by
    /// forgetting the oldest thing that is gone,
    /// then the oldest app opened by name; with neither, the claim is
    /// refused.
    ///
    /// # Errors
    ///
    /// Returns an error when the record is full.
    pub fn claim(&mut self, owned: &Owned, state: State, now: u64) -> Result<()> {
        if !(matches!(owned, Owned::Launch { .. }) && state == State::Made)
            && self.settle(owned, state, now)
        {
            return Ok(());
        }
        if self.owned.len() >= OWNED {
            let finished = self.oldest(|claim| claim.state == State::Gone);
            let listed =
                || self.oldest(|claim| matches!(claim.owned(), Some(Owned::Launch { .. })));
            let Some(place) = finished.or_else(listed) else {
                return Err(Error::new(
                    Code::State,
                    "This task's record is full of things it has not cleaned up",
                ));
            };
            self.owned.remove(place);
        }

        self.owned.push(Entry::Known(Claim::new(owned, state, now)));
        Ok(())
    }

    /// Note what became of `owned` `now`; whether this record lists it.
    pub(crate) fn settle(&mut self, owned: &Owned, state: State, now: u64) -> bool {
        let mut settled = false;
        for entry in &mut self.owned {
            if let Entry::Known(claim) = entry
                && claim.owned().is_some_and(|known| known.same(owned))
            {
                claim.state = state;
                claim.at = now;
                settled = true;
            }
        }
        settled
    }

    /// Everything this record claims that this build understands, with its
    /// state.
    pub fn claims(&self) -> impl Iterator<Item = (Owned, State)> + '_ {
        self.timed_claims().map(|(owned, state, _)| (owned, state))
    }

    /// Every understood claim with its own state and time, including each
    /// open of the same app.
    pub fn timed_claims(&self) -> impl Iterator<Item = (Owned, State, u64)> + '_ {
        self.owned.iter().filter_map(|entry| match entry {
            Entry::Known(claim) => claim.owned().map(|owned| (owned, claim.state, claim.at)),
            Entry::Later(_) => None,
        })
    }

    /// When the newest claim of `owned` was made or last settled, when
    /// this record lists it.
    pub fn claimed_at(&self, owned: &Owned) -> Option<u64> {
        self.timed_claims()
            .filter(|(known, _, _)| known.same(owned))
            .map(|(_, _, at)| at)
            .max()
    }

    /// Whether anything this record lists may still be in the helper or
    /// still be under way: a claim not yet gone or kept, a cleanup that has
    /// not finished, or anything a later build wrote that this one cannot
    /// read (a field of the record or of a claim, or a whole claim), which
    /// it never takes for finished.
    pub(crate) fn holds_anything(&self) -> bool {
        !self.later.is_empty()
            || self.unfinished_cleanup().is_some()
            || self.jobs.iter().any(|job| !job.ended())
            || self.owned.iter().any(|entry| match entry {
                Entry::Known(claim) => {
                    !claim.later.is_empty() || claim.owned().is_none() || claim.state.live()
                }
                Entry::Later(_) => true,
            })
    }

    /// The newest cleanup of this task's work that has not finished.
    pub(crate) fn unfinished_cleanup(&self) -> Option<&CleanupNote> {
        self.cleanups
            .iter()
            .filter(|note| note.state != CleanupState::Complete)
            .max_by_key(|note| note.updated)
    }

    /// Note that cleanup `id` covered this task's work and got to `state`
    /// `now`. The oldest finished notes go first once there are more than
    /// [`CLEANUPS`]; unfinished ones are never forgotten.
    pub(crate) fn noted_cleanup(&mut self, id: &Token, state: CleanupState, now: u64) {
        match self.cleanups.iter_mut().find(|note| note.id == *id) {
            Some(note) => {
                note.state = state;
                note.updated = now;
            }
            None => self.cleanups.push(CleanupNote {
                id: id.clone(),
                state,
                updated: now,
            }),
        }
        while self.cleanups.len() > CLEANUPS {
            let Some(oldest) = self
                .cleanups
                .iter()
                .position(|note| note.state == CleanupState::Complete)
            else {
                break;
            };
            self.cleanups.remove(oldest);
        }
    }

    /// Where the oldest claim `which` picks is.
    fn oldest(&self, which: impl Fn(&Claim) -> bool) -> Option<usize> {
        self.owned
            .iter()
            .enumerate()
            .filter_map(|(place, entry)| match entry {
                Entry::Known(claim) if which(claim) => Some((claim.at, place)),
                Entry::Known(_) | Entry::Later(_) => None,
            })
            .min()
            .map(|(_, place)| place)
    }
}

/// Something a task made that a cleanup may undo or list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Owned {
    /// A folder under the copy root, by its token.
    Copy { id: Token },
    /// An environment plan, by its ID.
    Plan { id: Token },
    /// An app installed into the helper's Applications folder, by its
    /// install ID, with the app's name for listings only.
    Install { id: Token, app: String },
    /// An app opened by name: listed, never quit.
    Launch { app: String },
    /// A window a browser opened by name showed for the task's web pages:
    /// the browser's name, its process by ID and start time, and the
    /// window's number in the helper's window list. Its cleanup closes this
    /// window alone, and only while that very process shows it.
    Window {
        app: String,
        pid: i64,
        start: Start,
        number: i64,
    },
}

impl Owned {
    /// Whether `self` and `other` are the same thing: one copy, plan or
    /// install by its ID, one app by its name in any case, one window by
    /// its process and number.
    pub(crate) fn same(&self, other: &Self) -> bool {
        match self {
            Self::Copy { id } => matches!(other, Self::Copy { id: other } if id == other),
            Self::Plan { id } => matches!(other, Self::Plan { id: other } if id == other),
            Self::Install { id, .. } => {
                matches!(other, Self::Install { id: other, .. } if id == other)
            }
            Self::Launch { app } => {
                matches!(other, Self::Launch { app: other } if atlas_core::name::same_text(app, other))
            }
            Self::Window {
                pid, start, number, ..
            } => matches!(
                other,
                Self::Window { pid: other_pid, start: other_start, number: other_number, .. }
                    if pid == other_pid && start == other_start && number == other_number
            ),
        }
    }
}

/// How far a claimed thing got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Written before the thing is made, so a crash right after leaves it
    /// findable.
    Intent,
    Made,
    /// Removed, or found missing.
    Gone,
    /// Left on purpose by whatever undid the rest.
    Kept,
}

impl State {
    /// Whether what was claimed may still be in the helper: it is about to
    /// be made, or was made and not yet removed.
    pub fn live(self) -> bool {
        match self {
            Self::Intent | Self::Made => true,
            Self::Gone | Self::Kept => false,
        }
    }
}

/// The apps the tasks of session `key` among `tasks` installed into the
/// helper that may still be there, by name, never by path.
pub(crate) fn installs_of(tasks: &[Record], key: &Key) -> Vec<String> {
    tasks
        .iter()
        .filter(|task| task.session == *key)
        .flat_map(Record::claims)
        .filter_map(|(owned, state)| match owned {
            Owned::Install { app, .. } if state.live() => Some(app),
            Owned::Copy { .. }
            | Owned::Plan { .. }
            | Owned::Install { .. }
            | Owned::Launch { .. }
            | Owned::Window { .. } => None,
        })
        .collect()
}

/// How many browser windows the tasks of session `key` among `tasks` opened
/// in the helper that may still be open.
pub(crate) fn windows_of(tasks: &[Record], key: &Key) -> usize {
    tasks
        .iter()
        .filter(|task| task.session == *key)
        .flat_map(Record::claims)
        .filter(|(owned, state)| matches!(owned, Owned::Window { .. }) && state.live())
        .count()
}

/// How far the newest unfinished cleanup of the work of session `key`
/// among `tasks` got, when one has not finished.
pub(crate) fn unfinished_cleanup_of(tasks: &[Record], key: &Key) -> Option<CleanupState> {
    tasks
        .iter()
        .filter(|task| task.session == *key)
        .filter_map(Record::unfinished_cleanup)
        .max_by_key(|note| note.updated)
        .map(|note| note.state)
}

/// One entry of `owned`: one this build reads, or one a later build wrote
/// (another kind, or a state this build does not know), kept as it is.
pub(crate) type Entry = Lenient<Claim>;

/// A claim this build reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Claim {
    kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<Token>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    app: Option<String>,
    /// A window's process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pid: Option<i64>,
    /// When a window's process started, as the kernel tells it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start: Option<Start>,
    /// A window's number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    window: Option<i64>,
    /// When it was claimed or last settled, in milliseconds since 1970.
    at: u64,
    state: State,
    /// Fields a later build keeps on a claim, as it wrote them.
    #[serde(flatten)]
    later: Map<String, Value>,
}

impl Claim {
    pub(super) fn new(owned: &Owned, state: State, at: u64) -> Self {
        let claim = |kind| Self {
            kind,
            id: None,
            app: None,
            pid: None,
            start: None,
            window: None,
            at,
            state,
            later: Map::new(),
        };
        match owned {
            Owned::Copy { id } => Self {
                id: Some(id.clone()),
                ..claim(Kind::Copy)
            },
            Owned::Plan { id } => Self {
                id: Some(id.clone()),
                ..claim(Kind::Plan)
            },
            Owned::Install { id, app } => Self {
                id: Some(id.clone()),
                app: Some(app.clone()),
                ..claim(Kind::Install)
            },
            Owned::Launch { app } => Self {
                app: Some(app.clone()),
                ..claim(Kind::Launch)
            },
            Owned::Window {
                app,
                pid,
                start,
                number,
            } => Self {
                app: Some(app.clone()),
                pid: Some(*pid),
                start: Some(*start),
                window: Some(*number),
                ..claim(Kind::Window)
            },
        }
    }

    /// The thing claimed, when the claim names it as its kind should.
    pub(super) fn owned(&self) -> Option<Owned> {
        // A window's fields come all together or not at all.
        let window = match (self.pid, self.start, self.window) {
            (None, None, None) => None,
            (Some(pid), Some(start), Some(number)) => Some((pid, start, number)),
            _ => return None,
        };
        match (self.kind, self.id.clone(), self.app.clone(), window) {
            (Kind::Copy, Some(id), None, None) => Some(Owned::Copy { id }),
            (Kind::Plan, Some(id), None, None) => Some(Owned::Plan { id }),
            (Kind::Install, Some(id), Some(app), None) => Some(Owned::Install { id, app }),
            (Kind::Launch, None, Some(app), None) => Some(Owned::Launch { app }),
            (Kind::Window, None, Some(app), Some((pid, start, number)))
                if !app.is_empty()
                    && i32::try_from(pid).is_ok()
                    && pid > 0
                    && u32::try_from(number).is_ok()
                    && number > 0
                    && start[0] > 0
                    && start[1] < 1_000_000 =>
            {
                Some(Owned::Window {
                    app,
                    pid,
                    start,
                    number,
                })
            }
            (Kind::Copy | Kind::Plan | Kind::Install | Kind::Launch | Kind::Window, ..) => None,
        }
    }
}

/// The kinds of thing a claim may name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Copy,
    Plan,
    Install,
    Launch,
    Window,
}

/// How far a cleanup of a task's work got, as its receipt says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CleanupState {
    /// Every step done, or kept on purpose.
    Complete,
    /// Some step failed or has not run yet.
    Incomplete,
    /// A Stop ended it between steps.
    Blocked,
    /// A step's outcome is not known.
    Uncertain,
}

/// A cleanup that covered a task's work: its receipt's ID and state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CleanupNote {
    pub(crate) id: Token,
    pub(crate) state: CleanupState,
    /// When its receipt last changed, in milliseconds since 1970.
    pub(crate) updated: u64,
}

/// A background job a task started, as the person's side knows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct JobEntry {
    pub(crate) id: JobId,
    pub(crate) name: String,
    /// When it started, in milliseconds since 1970.
    pub(crate) started_at: u64,
    /// What it is: its boot, leader, start time and group.
    pub(crate) expected: Expected,
    pub(crate) state: Lenient<JobState>,
    /// How it ended, once it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) how: Option<Lenient<How>>,
    /// When it ended, in milliseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ended_at: Option<u64>,
    /// Fields a later build keeps on an entry, as it wrote them.
    #[serde(flatten)]
    pub(crate) later: Map<String, Value>,
}

impl JobEntry {
    /// Whether it is known to have ended: a state a later build wrote is
    /// never taken for one.
    pub(crate) fn ended(&self) -> bool {
        self.state == Lenient::Known(JobState::Ended)
    }
}

/// What noting a job came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Noted {
    Yes,
    /// The record already lists the job with another identity, which was
    /// kept.
    Disagrees,
    /// The record is full of jobs that may still run.
    Full,
}

/// One collection of files a task made: its receipt, when, and how many
/// files and bytes it kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OutputEntry {
    pub(crate) receipt: ReceiptId,
    pub(crate) at: u64,
    pub(crate) files: usize,
    pub(crate) bytes: u64,
    /// Fields a later build keeps on an entry, as it wrote them.
    #[serde(flatten)]
    pub(crate) later: Map<String, Value>,
}

/// Who took over a task's work after its session ended: the adopting
/// session's key (none for the person, through Atlas.app), and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Adoption {
    pub(crate) key: Option<Key>,
    pub(crate) at: u64,
}
