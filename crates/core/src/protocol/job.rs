//! What is asked of the helper's background jobs, and what the daemon says
//! back: each job as a reply shows it, why a request was refused, and the
//! reply to each action. Both sides of the socket read and write these
//! types, so a field or reason is named once.
use super::{SessionPin, failure};
use crate::{
    error::Code,
    host::Key,
    name::{lower_hex, name_type, random_hex},
    process::Start,
    record_folder::RecordName,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::time::Duration;

name_type! {
    /// A background job's handle: 12 lowercase hexadecimal digits, drawn at
    /// random when it starts, so it says nothing of the job.
    #[derive(Hash, PartialOrd, Ord)]
    pub struct JobId;
    refused(text) = format!("{text} is not a job's ID");
    display
}

impl JobId {
    /// How many hexadecimal digits a job's ID has.
    pub(crate) const LEN: usize = 12;

    /// A new random ID.
    pub fn new() -> Self {
        Self(random_hex(Self::LEN))
    }

    /// `text` as a job's ID, when it is exactly 12 lowercase hexadecimal digits.
    pub fn parse(text: &str) -> Option<Self> {
        lower_hex(text, Self::LEN).then(|| Self(text.to_owned()))
    }
}

impl Default for JobId {
    fn default() -> Self {
        Self::new()
    }
}

impl RecordName for JobId {
    fn parse(text: &str) -> Option<Self> {
        Self::parse(text)
    }
}

/// What the person's side knows a job to be: the boot it started in, its
/// leader's PID and exact start time, and its process group. A record a
/// later build wrote may hold more beside it; a request names exactly
/// these.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expected {
    pub boot: String,
    pub pid: i32,
    pub start: Start,
    pub pgid: i32,
}

/// Why every job is being stopped at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StopReason {
    /// The person stopped agents.
    Person,
    /// The helper came on screen.
    OnConsole,
    /// Atlas is logging the helper out or being uninstalled.
    Stopped,
}

/// What a job start asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobStart {
    pub argv: Vec<String>,
    pub lifetime: Duration,
    pub name: Option<String>,
    pub task: Option<Key>,
    pub session: Option<Key>,
}

/// What is asked of the helper's background jobs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobRequest {
    /// Start a job for the helper account `uid`: its program runs for at
    /// most the start's lifetime, for its task of its host session.
    Start {
        start: JobStart,
        uid: u32,
        pin: Option<SessionPin>,
    },
    /// Stop job `id` when it is still what `expect` says, waiting `grace`
    /// between TERM and KILL.
    Stop {
        id: JobId,
        expect: Expected,
        grace: Duration,
    },
    /// Stop every job, by the daemon's own records alone.
    StopAll { reason: StopReason },
    /// One job, or every one.
    Show { id: Option<JobId> },
    /// The last `bytes` of a job's output.
    Log { id: JobId, bytes: usize },
}

/// How far a job got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    /// Written before anything is spawned: no process yet.
    Starting,
    /// Its launcher runs, with its PID and start time, but it has not yet
    /// said it is a session of its own.
    Launched,
    Running,
    /// Told to end: TERM, then KILL after the grace.
    Stopping,
    Ended,
}

impl JobState {
    /// Whether a job in this state may still have processes.
    pub fn live(self) -> bool {
        match self {
            Self::Launched | Self::Running | Self::Stopping => true,
            Self::Starting | Self::Ended => false,
        }
    }
}

/// How a job ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum How {
    /// It ended by itself.
    Exited,
    /// An agent stopped it.
    Stopped,
    /// It ran past its time limit.
    Timeout,
    /// The person stopped agents.
    Person,
    /// The helper came on screen.
    OnConsole,
    /// It was found ended with nothing to say why: the daemon was down, or
    /// its PID is another process's now.
    Gone,
    /// It started in another boot.
    Restarted,
    /// Atlas observed members of the group after its leader was gone.
    /// Without the leader to verify ownership, Atlas sends no further
    /// signals to that group.
    LeaderGone,
}

impl From<StopReason> for How {
    fn from(reason: StopReason) -> Self {
        match reason {
            StopReason::Person => Self::Person,
            StopReason::OnConsole => Self::OnConsole,
            StopReason::Stopped => Self::Stopped,
        }
    }
}

/// One observation of a process outside the job's group or in the group
/// after its leader was gone. A PID can appear in several groups over time.
/// The process may have received an earlier signal and may since have exited.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Left {
    pub pid: i32,
    pub name: String,
    /// The process group it was in when it was noted: what it starts stays
    /// in that group unless it moves.
    #[serde(
        default,
        deserialize_with = "survivor_group",
        skip_serializing_if = "Option::is_none"
    )]
    pub pgid: Option<i32>,
}

/// Old records omitted the group. An explicit null is malformed.
fn survivor_group<'de, D: Deserializer<'de>>(input: D) -> Result<Option<i32>, D::Error> {
    i32::deserialize(input).map(Some)
}

/// Whether anything an ended job left may still run as account `uid`: a
/// process it listed in `left`, or any process in the job's own group
/// `group` or in a group a listed process was in, so work a survivor handed
/// to a child before it exited is still counted. Older records omit the
/// survivor's group. Its PID is a possible group if it was a group leader,
/// so check it too without treating it as a recorded identity.
/// Descendants are followed only through groups. One that moved to a new
/// group and lost its parent before Atlas looked isn't seen. Processes
/// with invalid identities or that can't be read or listed may run.
pub fn left_may_run(left: &[Left], group: Option<i32>, uid: u32) -> bool {
    use crate::process::user_pid;
    if group.is_some_and(|id| !user_pid(id))
        || left
            .iter()
            .any(|p| !user_pid(p.pid) || p.pgid.is_some_and(|id| !user_pid(id)))
    {
        return true;
    }
    let listed_runs = left
        .iter()
        .any(|left| match crate::process::info(left.pid) {
            Ok(Some(info)) => info.may_run_as(uid),
            Ok(None) => false,
            Err(_) => true,
        });
    if listed_runs {
        return true;
    }
    let groups = group
        .into_iter()
        .chain(left.iter().map(|left| left.pgid.unwrap_or(left.pid)));
    groups_may_run(groups, uid, crate::process::group)
}

/// A set-user-ID child can keep the helper's real or saved UID after
/// its parent exits. An effective-UID census alone would miss it.
pub(super) fn groups_may_run(
    groups: impl Iterator<Item = i32>,
    uid: u32,
    mut read: impl FnMut(i32) -> crate::error::Result<Vec<crate::process::Info>>,
) -> bool {
    let mut checked = std::collections::HashSet::new();
    groups
        .filter(|group| checked.insert(*group))
        .any(|group| match read(group) {
            Ok(members) => members.iter().any(|process| process.may_run_as(uid)),
            Err(_) => true,
        })
}

/// Why a job request was refused, or why nothing could be sent to a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum JobRefusal {
    /// No record names the job, its record cannot be read, or it has not
    /// finished starting.
    Unknown,
    /// The job is no longer the process Atlas started.
    Identity,
    /// Its processes could not be read.
    Unobserved,
    /// Part of the job belongs to another account.
    OtherAccount,
    /// As many jobs run as may.
    Limit,
    /// It may run, but its start could not be confirmed.
    Unconfirmed,
    /// It belongs to another task, which was not named.
    OtherTask,
    /// It was told to stop and has not ended yet.
    StillStopping,
}

/// A job as replies show it. The arguments it was started with are never
/// shown: they may carry secrets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobView {
    pub id: JobId,
    /// The agent's name for it, or its program's file name.
    pub name: String,
    pub task: Option<Key>,
    pub session: Option<Key>,
    /// The helper account it runs as.
    pub uid: u32,
    pub boot: String,
    pub pid: Option<i32>,
    pub start: Option<Start>,
    pub pgid: Option<i32>,
    pub state: JobState,
    pub started_at: u64,
    pub ends_at: u64,
    /// How often its log was emptied for growing past its limit.
    pub log_resets: u32,
    /// Found again by a daemon that did not start it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub adopted: bool,
    #[serde(flatten)]
    pub progress: Progress,
}

impl JobView {
    /// A stop is still in progress only with no contradictory end.
    pub fn stopping(&self) -> bool {
        self.state == JobState::Stopping && self.ended().is_none()
    }

    /// Stop and cleanup require a consistent report of how the job ended.
    /// A state label alone can also occur in a partial or newer reply.
    pub fn confirmed_end(&self) -> bool {
        self.state == JobState::Ended
            && self.ended().is_some_and(|end| {
                (end.how != How::LeaderGone || !end.left.is_empty())
                    && end.remaining.is_none_or(|n| n == end.left.len())
            })
    }

    /// Whether the caller can account for this ended job in the chosen login.
    /// The caller must still check its listed processes and groups for liveness.
    pub fn ended_in(&self, uid: u32) -> bool {
        use crate::process::user_pid as valid;
        let leader = match (self.pid, self.start, self.pgid) {
            (Some(pid), Some(start), Some(group)) => {
                valid(pid)
                    && pid == group
                    && start[0] > 0
                    && start[1] < 1_000_000
                    && crate::process::canonical_boot(&self.boot)
            }
            _ => false,
        };
        self.uid == uid
            && self.confirmed_end()
            && leader
            && self.ended().is_some_and(|end| {
                end.left
                    .iter()
                    .all(|p| valid(p.pid) && p.pgid.is_some_and(valid))
            })
    }

    /// Complete job evidence from the verified account can only refer to
    /// current processes on the same boot. Reused numeric IDs are unrelated.
    pub fn idle_on(&self, uid: u32, boot: &str) -> bool {
        self.ended_in(uid)
            && crate::process::canonical_boot(boot)
            && (self.boot != boot
                || self
                    .ended()
                    .is_some_and(|end| !left_may_run(&end.left, self.pgid, uid)))
    }

    /// What the job is, when it has a process: what a stop is checked
    /// against.
    pub fn expected(&self) -> Option<Expected> {
        Some(Expected {
            boot: self.boot.clone(),
            pid: self.pid?,
            start: self.start?,
            pgid: self.pgid?,
        })
    }

    /// How it ended, once it did.
    pub fn ended(&self) -> Option<&EndedView> {
        match &self.progress {
            Progress::Ended(ended) => Some(ended),
            Progress::Stopping(_) | Progress::Neither {} => None,
        }
    }
}

/// How a stop is going, or how the job ended: shown beside the job once
/// either is known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Progress {
    Ended(EndedView),
    Stopping(StoppingView),
    Neither {},
}

/// How a job ended, and what it left.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EndedView {
    pub how: How,
    /// When, in milliseconds since 1970.
    pub ended_at: u64,
    /// The last signal Atlas sent it, if any.
    pub signal: Option<String>,
    /// Its leader's exit, when the daemon collected it.
    pub exit_code: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_signal: Option<String>,
    pub left: Vec<Left>,
    /// For `leader-gone`, the number of observations in `left`. Multiple
    /// groups for a PID each count, even after that process has exited.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining: Option<usize>,
}

/// A stop under way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StoppingView {
    /// The last signal Atlas sent, if any.
    pub signal: Option<String>,
    /// How many of its processes outlived KILL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining: Option<usize>,
    /// Why no signal could be sent the last time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<JobRefusal>,
}

/// Read leniently: a job that says how it ended has ended, one that says
/// how its stop goes is stopping, and any other has neither, whatever else
/// a reply leaves out.
impl<'de> Deserialize<'de> for Progress {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Fields {
            how: Option<How>,
            ended_at: Option<u64>,
            #[serde(default, deserialize_with = "present")]
            signal: Option<Option<String>>,
            exit_code: Option<i32>,
            exit_signal: Option<String>,
            #[serde(default)]
            left: Vec<Left>,
            remaining: Option<usize>,
            refused: Option<JobRefusal>,
        }

        /// A field that is there, null or not.
        fn present<'de, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<Option<Option<String>>, D::Error> {
            Option::deserialize(deserializer).map(Some)
        }

        let fields = Fields::deserialize(deserializer)?;
        Ok(match fields.how {
            Some(how) => Self::Ended(EndedView {
                how,
                ended_at: fields.ended_at.unwrap_or(0),
                signal: fields.signal.flatten(),
                exit_code: fields.exit_code,
                exit_signal: fields.exit_signal,
                left: fields.left,
                remaining: fields.remaining,
            }),
            None if fields.signal.is_some()
                || fields.remaining.is_some()
                || fields.refused.is_some() =>
            {
                Self::Stopping(StoppingView {
                    signal: fields.signal.flatten(),
                    remaining: fields.remaining,
                    refused: fields.refused,
                })
            }
            None => Self::Neither {},
        })
    }
}

/// A job whose record cannot be read, so whether it runs is not known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unreadable {
    pub id: JobId,
    pub state: Unread,
    pub error: String,
}

/// The state an unreadable record's job is shown in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unread {
    Unknown,
}

/// One job as the daemon shows it: its view, or that its record cannot be
/// read. A row of another shape, which a later build may send, is kept as
/// it came.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Shown {
    Job(Box<JobView>),
    Unreadable(Unreadable),
    Later(Value),
}

impl Shown {
    /// The job's view, when its record could be read.
    pub fn job(&self) -> Option<&JobView> {
        match self {
            Self::Job(job) => Some(job),
            Self::Unreadable(_) | Self::Later(_) => None,
        }
    }

    /// The job's ID, when the row names one.
    pub fn id(&self) -> Option<JobId> {
        match self {
            Self::Job(job) => Some(job.id.clone()),
            Self::Unreadable(unreadable) => Some(unreadable.id.clone()),
            Self::Later(row) => row["id"].as_str().and_then(JobId::parse),
        }
    }

    /// When the job started; 0 when the row does not say.
    pub fn started_at(&self) -> u64 {
        self.job().map_or(0, |job| job.started_at)
    }

    /// How far the job got, as far as the row says: none for a job whose
    /// record cannot be read.
    pub fn state(&self) -> Option<JobState> {
        match self {
            Self::Job(job) => Some(job.state),
            Self::Unreadable(_) => None,
            Self::Later(row) => JobState::deserialize(&row["state"]).ok(),
        }
    }

    /// Whether the job's record cannot be read, so whether it runs is not
    /// known.
    pub fn unreadable(&self) -> bool {
        match self {
            Self::Job(_) => false,
            Self::Unreadable(_) => true,
            Self::Later(row) => row["state"] == "unknown",
        }
    }
}

/// The daemon's reply to a job request it carried out, by its action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum JobReply {
    Start { job: JobView },
    Stop(Stopped),
    StopAll(StoppedAll),
    Show(Showing),
    Log(Logged),
}

impl JobReply {
    /// The reply as it goes on the wire, with `ok` and `op` beside it.
    pub fn into_value(self) -> Value {
        match serde_json::to_value(self) {
            Ok(Value::Object(mut reply)) => {
                reply.insert("ok".into(), Value::Bool(true));
                reply.insert("op".into(), Value::from("job"));
                Value::Object(reply)
            }
            _ => failure(
                Code::Job,
                "The helper could not write its reply about its jobs",
            ),
        }
    }
}

/// The reply to a stop: the job, and what the stop came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stopped {
    pub job: JobView,
    #[serde(flatten)]
    pub came_to: StopCameTo,
}

/// What a stop of one job came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StopCameTo {
    /// The signal sent to its group.
    Signalled(String),
    /// It was already being stopped.
    AlreadyStopping(bool),
    /// It had already ended.
    AlreadyEnded(bool),
}

/// The reply to a stop of every job: how many are stopping and ended, and
/// which could not be signalled or read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StoppedAll {
    pub stopping: u64,
    pub ended: u64,
    /// Those nothing could be sent to, and why.
    pub refused: Vec<RefusedJob>,
    /// Those whose processes could not be read.
    pub unknown: Vec<NamedJob>,
    /// Those whose records could not be read.
    pub unresolved: Vec<NamedJob>,
}

/// A job nothing could be sent to, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefusedJob {
    pub id: JobId,
    pub reason: JobRefusal,
}

/// A job named by its ID alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedJob {
    pub id: JobId,
}

/// The reply to a show: one job, or every one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Showing {
    Every {
        jobs: Vec<Shown>,
        /// The daemon reconciled the directory with its supervised jobs.
        /// Older helpers list jobs but cannot prove a complete inventory.
        #[serde(default, rename = "checkedSupervision")]
        checked_supervision: bool,
    },
    One {
        job: Option<Shown>,
    },
}

/// The end of a job's output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Logged {
    pub id: JobId,
    /// The task the job belongs to.
    pub task: Option<Key>,
    /// The output's last bytes, as base64.
    pub data: String,
    /// How long the log is now.
    pub size: u64,
    pub output_truncated: bool,
    pub log_resets: u32,
}

/// What the daemon's hello says of its jobs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Census {
    /// How many may run.
    pub running: usize,
    /// How many a start is launching.
    pub launching: usize,
    /// How many records cannot be read, whose jobs may still run too.
    pub unresolved: usize,
    /// Whether the records could not all be read, so the counts are only of
    /// those that could, and more jobs may still run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub incomplete: bool,
}

/// The daemon's refusal of a job request: why, and which job, with the
/// job as the daemon keeps it when its start could not be confirmed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobFailure {
    pub error: String,
    pub reason: JobRefusal,
    /// Whether the job may run anyway.
    pub uncertain: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<JobId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<JobView>,
}

impl JobFailure {
    /// A refusal for `reason`: never of unknown outcome.
    pub fn new(reason: JobRefusal, error: impl Into<String>) -> Self {
        Self {
            error: error.into(),
            reason,
            uncertain: false,
            id: None,
            job: None,
        }
    }

    /// The refusal, naming job `id`.
    #[must_use]
    pub fn about(self, id: &JobId) -> Self {
        Self {
            id: Some(id.clone()),
            ..self
        }
    }

    /// The refusal as it goes on the wire, in the shape every Atlas
    /// failure has.
    pub fn into_value(self) -> Value {
        let mut reply = failure(Code::Job, "");
        if let (Ok(Value::Object(fields)), Some(reply)) =
            (serde_json::to_value(self), reply.as_object_mut())
        {
            reply.extend(fields);
        }
        reply
    }
}
