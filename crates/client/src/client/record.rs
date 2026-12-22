//! The activity rows a client writes for what its commands do: fixed
//! codes and what [`Doing`](crate::doing::Doing) names, never typed text,
//! argv or output. The log itself is [`crate::activity_log`]'s.
use super::{Actor, Client, timestamp};
use crate::activity_log::{self, Failure, Op, Row, Step};
use atlas_core::host::Key;
use atlas_core::{
    error::{Code, Error, Result},
    name::same_text,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::time::Instant;

/// How long the person's input through a viewer gathers into one row
/// before the row is written.
pub(crate) const PERSON_INPUT_SPAN: Duration = Duration::from_secs(5);

/// The warning on a valid result whose activity row could not be written.
pub(crate) const NOT_RECORDED: &str =
    "Operation result is valid; local metadata could not be recorded";

/// The most host sessions [`LOGGED`] keeps, the newest: a process acts for
/// one, or a few.
const LOGGED_SESSIONS: usize = 64;

/// When this process last wrote an activity row naming each host session,
/// in milliseconds since 1970, whichever client wrote it: what the
/// session's record keeps once the command ends, through a client of its
/// own.
static LOGGED: Mutex<BTreeMap<Key, u64>> = Mutex::new(BTreeMap::new());

/// Note that a row naming `session` was written at `at`.
fn note_logged(session: &Key, at: u64) {
    let mut logged = LOGGED.lock().unwrap_or_else(PoisonError::into_inner);
    let newest = logged.get(session).map_or(at, |kept| at.max(*kept));
    logged.insert(session.clone(), newest);
    if logged.len() > LOGGED_SESSIONS
        && let Some(oldest) = logged
            .iter()
            .min_by_key(|(_, at)| **at)
            .map(|(key, _)| key.clone())
    {
        logged.remove(&oldest);
    }
}

/// When this process last wrote an activity row naming `session`, in
/// milliseconds since 1970.
pub(crate) fn logged_at(session: &Key) -> Option<u64> {
    LOGGED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(session)
        .copied()
}

/// The person's input through a viewer, gathered into one row a span,
/// [`PERSON_INPUT_SPAN`] unless made with another: their mouse and keyboard
/// send a message every few milliseconds, and a row for each would push
/// everyone else's work out of the log's reach. The row counts the actions
/// and takes the newest one's time; like every row, it keeps no coordinates
/// or text. Clones share it.
#[derive(Clone)]
pub struct PersonInput {
    gathering: Arc<Mutex<Gathering>>,
    span: Duration,
}

impl Default for PersonInput {
    fn default() -> Self {
        Self::with_span(PERSON_INPUT_SPAN)
    }
}

/// The current span and its deadline, rows awaiting a successful append,
/// and which generation has a timer.
#[derive(Default)]
struct Gathering {
    row: Option<(PathBuf, Row, Instant)>,
    pending: VecDeque<(PathBuf, Row)>,
    generation: u64,
    timed: bool,
}

#[derive(Clone, Copy)]
pub(super) struct InputTimer {
    generation: u64,
    deadline: Instant,
}

impl Gathering {
    fn keep_row(&mut self) {
        if let Some((directory, row, _)) = self.row.take() {
            self.pending.push_back((directory, row));
        }
    }

    fn write_pending(&mut self) -> Result<()> {
        while let Some((directory, row)) = self.pending.front() {
            activity_log::append(directory, row)?;
            self.pending.pop_front();
        }
        Ok(())
    }
}

impl PersonInput {
    /// Input gathered into one row each `span`.
    pub(crate) fn with_span(span: Duration) -> Self {
        Self {
            gathering: Arc::default(),
            span,
        }
    }

    /// How long input gathers into one row before it is written.
    #[cfg(test)]
    pub(crate) fn span(&self) -> Duration {
        self.span
    }

    /// Gather `row`, one input that worked, for `directory`'s log: written
    /// once its span ends, with the earlier gathered row first when that
    /// span has ended, it is on another local day or it is for another log.
    fn gather(&self, directory: &Path, row: Row) -> Result<()> {
        let mut gathering = self.lock();
        if let Some((into, gathered, deadline)) = gathering.row.as_mut()
            && into == directory
            && Instant::now() < *deadline
            && gathered
                .at_ms()
                .zip(row.at_ms())
                .is_some_and(|(earlier, later)| atlas_core::time::same_local_day(earlier, later))
        {
            gathered.action_count =
                Some(gathered.action_count.unwrap_or(0) + row.action_count.unwrap_or(0));
            gathered.elapsed_ms =
                Some(gathered.elapsed_ms.unwrap_or(0.0) + row.elapsed_ms.unwrap_or(0.0));
            gathered.at = row.at;
            return gathering.write_pending();
        }

        gathering.keep_row();
        gathering.row = Some((directory.to_owned(), row, Instant::now() + self.span));
        gathering.generation = gathering.generation.wrapping_add(1);
        gathering.timed = false;
        gathering.write_pending()
    }

    /// Write the row gathered so far, when there is one.
    pub(crate) fn flush(&self) -> Result<()> {
        let mut gathering = self.lock();
        gathering.timed = false;
        gathering.keep_row();
        gathering.write_pending()
    }

    /// Time this generation's row once, at the deadline set when it began.
    pub(super) fn untimed(&self) -> Option<InputTimer> {
        let mut gathering = self.lock();
        let deadline = gathering.row.as_ref()?.2;
        if gathering.timed {
            return None;
        }
        gathering.timed = true;
        Some(InputTimer {
            generation: gathering.generation,
            deadline,
        })
    }

    /// A timer only writes the row it was scheduled for, once it is due.
    fn flush_due(&self, timer: InputTimer) -> Result<()> {
        let mut gathering = self.lock();
        if gathering.generation != timer.generation
            || gathering
                .row
                .as_ref()
                .is_none_or(|(_, _, deadline)| *deadline != timer.deadline)
            || Instant::now() < timer.deadline
        {
            return Ok(());
        }
        gathering.timed = false;
        gathering.keep_row();
        gathering.write_pending()
    }

    pub(super) async fn write_at(self, timer: InputTimer) -> Result<()> {
        tokio::time::sleep_until(timer.deadline).await;
        tokio::task::spawn_blocking(move || self.flush_due(timer))
            .await
            .map_err(row_worker_failed)?
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Gathering> {
        // Rows are metadata, never authority: keep them for a later flush
        // even after a writer panicked.
        self.gathering
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn row_worker_failed(cause: tokio::task::JoinError) -> Error {
    Error::new(Code::State, "The activity row could not be written").with_source(cause)
}

/// The code a failure is recorded with: `uncertain` when it may have
/// finished in the helper all the same, so the activity never says it
/// didn't happen.
pub(super) fn recorded_code(error: &Error) -> Code {
    if error.uncertain {
        Code::Uncertain
    } else {
        error.code
    }
}

/// Why a mutation failed, as a fixed code: the helper's error code, or
/// `timeout` and `exit` for a command that ran too long or failed. Only a
/// short lowercase code is kept, so no message text reaches the log.
fn failure_code(reply: &Value) -> Option<Failure> {
    if let Some(code) = reply["code"].as_str() {
        let fixed = !code.is_empty()
            && code.len() <= 32
            && code
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte == b'-');
        return fixed.then(|| Failure::parse(code));
    }
    if reply["timedOut"] == true {
        return Some(Failure::Timeout);
    }
    (!reply["signal"].is_null() || reply["exitCode"].as_i64().is_some_and(|code| code != 0))
        .then_some(Failure::Exit)
}

/// Why a focus refusal in `reply` was refused, when it is one of the input
/// service's fixed words: another app had keyboard focus (`app`), another
/// app's window was at the point (`point`), another window of the app had
/// focus or was there (`window`), a sheet over it had focus (`sheet`),
/// another field had focus (`field`) or the field was disabled
/// (`disabled`), or Atlas couldn't tell (`unreadable`).
fn focus_reason(reply: &Value) -> Option<&str> {
    match reply["reason"].as_str()? {
        reason @ ("app" | "point" | "window" | "sheet" | "field" | "disabled" | "unreadable") => {
            Some(reason)
        }
        _ => None,
    }
}

/// The app a reply names, projected onto the only identity fields the log
/// keeps. Nested app replies may also contain window data; none is copied.
fn app_seen(reply: &Value, installs: bool) -> Option<(String, Option<String>)> {
    let (app, id) = if installs {
        let installed = crate::environment::installed_app(reply)?;
        (installed.app, installed.bundle_id)
    } else if reply["app"].is_object() {
        let app = &reply["app"];
        (
            app["name"].as_str()?.to_owned(),
            app["bundleId"].as_str().map(str::to_owned),
        )
    } else {
        let app = reply["app"].as_str()?;
        (
            app.to_owned(),
            reply["bundleId"].as_str().map(str::to_owned),
        )
    };
    let app = atlas_core::name::bounded(&app);
    if app.is_empty() {
        return None;
    }
    Some((app, id.as_deref().and_then(crate::doing::bundle_id)))
}

/// Whether a mutation did what it was for: the helper accepted it and, for
/// a command, the command ran to its end and succeeded.
pub(super) fn worked(reply: &Value) -> bool {
    reply["ok"] == true
        && reply["exitCode"].as_i64().is_none_or(|code| code == 0)
        && reply["timedOut"] != true
        && reply["signal"].is_null()
}

impl Client {
    /// Record the app a completed open or close acted on once its identity
    /// is known. Its command token replaces the lower-level steps on read.
    pub(crate) async fn record_app_completion(
        &self,
        name: Option<&str>,
        bundle_id: Option<&str>,
        elapsed: Duration,
    ) {
        if self.doing.is_some() {
            let _ = self
                .record(
                    &json!({"op": "run"}),
                    &json!({"ok": true, "app": {"name": name, "bundleId": bundle_id}}),
                    elapsed,
                )
                .await;
        }
    }

    /// Keep the final launch outcome even if an intermediate command
    /// succeeded. A missing acknowledgement always stays uncertain.
    pub(crate) async fn record_open_failure(&self, error: &Error, elapsed: Duration) {
        if self.doing.is_some() {
            let reply = json!({"ok": false, "code": recorded_code(error)});
            let _ = self.record(&json!({"op": "run"}), &reply, elapsed).await;
        }
    }

    /// Record that a command began, so what it does shows while it runs;
    /// the row it ends with stands for it after.
    pub(super) async fn record_start(&self, request: &Value, exclusive: bool) -> Result<()> {
        let step = if exclusive {
            Step::ReservedStart
        } else {
            Step::Start
        };
        self.recorded(request, &json!({"ok": null}), Duration::ZERO, step)
            .await
    }

    /// Write the activity row of a command that ended as `reply` says.
    pub(crate) async fn record(
        &self,
        request: &Value,
        reply: &Value,
        elapsed: Duration,
    ) -> Result<()> {
        self.recorded(request, reply, elapsed, Step::End).await
    }

    /// [`Client::write_row`] on a blocking thread: a row waits its turn
    /// behind another command's, which must not hold up the runtime. Only
    /// the row goes there, never the request or reply it was projected from.
    /// The facts beside the command's picture are kept there first, saying
    /// how it went as its row does.
    async fn recorded(
        &self,
        request: &Value,
        reply: &Value,
        elapsed: Duration,
        step: Step,
    ) -> Result<()> {
        let (row, ok) = (self.row(request, reply, elapsed, step), worked(reply));
        let facts = (step == Step::End)
            .then(|| self.picture_facts(request, &row, reply))
            .flatten();
        let client = self.clone();
        let written = tokio::task::spawn_blocking(move || {
            if let Some((before, facts)) = facts {
                // Facts that cannot be kept leave the picture unmarked; the
                // row stands.
                let _ = crate::before::keep_facts(&client.config.output_dir, &before, &facts);
            }
            client.write_row(row, step, ok)
        })
        .await
        .map_err(row_worker_failed)?;

        // The person's gathered input is written once its span ends, even
        // when no more comes.
        if let Some(gathering) = self.person_input.clone()
            && let Some(timer) = gathering.untimed()
        {
            tokio::spawn(async move {
                let _ = gathering.write_at(timer).await;
            });
        }

        written
    }

    /// Write the person's input gathered so far, as when they give control
    /// back.
    ///
    /// # Errors
    ///
    /// Returns the failure to write the activity log.
    pub async fn flush_person_input(&self) -> Result<()> {
        let Some(gathering) = self.person_input.clone() else {
            return Ok(());
        };
        tokio::task::spawn_blocking(move || gathering.flush())
            .await
            .map_err(row_worker_failed)?
    }

    /// [`Client::record_start`] on this thread, for tests.
    #[cfg(test)]
    pub(super) fn record_start_blocking(&self, request: &Value) -> Result<()> {
        let reply = json!({"ok": null});
        let row = self.row(request, &reply, Duration::ZERO, Step::Start);
        self.write_row(row, Step::Start, worked(&reply))
    }

    /// [`Client::record`] on this thread, for tests.
    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn record_blocking(
        &self,
        request: &Value,
        reply: &Value,
        elapsed: Duration,
    ) -> Result<()> {
        let row = self.row(request, reply, elapsed, Step::End);
        self.write_row(row, Step::End, worked(reply))
    }

    /// [`Client::record`] a finished command's row, for tests elsewhere in
    /// the workspace.
    ///
    /// # Panics
    ///
    /// If the row can't be written.
    #[cfg(any(test, feature = "test-support"))]
    pub fn record_for_test(&self, request: &Value, reply: &Value) {
        self.record_blocking(request, reply, Duration::ZERO)
            .unwrap();
    }

    /// Stamp `row`, for `step` of a request that `worked` or not, and append
    /// it.
    fn write_row(&self, mut row: Row, step: Step, worked: bool) -> Result<()> {
        let directory = self.output_dir()?;
        row.at = Some(timestamp().to_string());

        // The person's input through a viewer is gathered; a failure is
        // written at once, after the input gathered before it.
        if let Some(gathering) = &self.person_input
            && row.persons_input()
            && step == Step::End
        {
            if worked && row.code.is_none() {
                return gathering.gather(directory, row);
            }
            gathering.flush()?;
        }

        if step == Step::ReservedStart {
            activity_log::try_append_start(directory, &row)?;
        } else {
            activity_log::append(directory, &row)?;
        }
        if let Some(session) = self.host_session.as_ref().filter(|_| row.session.is_some()) {
            note_logged(session.key(), atlas_core::time::now_ms());
        }
        Ok(())
    }

    /// The activity row for `step` of `request`, unstamped. No input text, argv,
    /// coordinates, window titles, output or image payloads reach it: only
    /// what `Doing` names.
    pub(super) fn row(&self, request: &Value, reply: &Value, elapsed: Duration, step: Step) -> Row {
        let start = step != Step::End;
        let ok = worked(reply);
        let mut row = Row {
            operation: Op::of(request),
            window: request["expect"]["window"].as_i64(),
            ok: (!start).then_some(ok),
            elapsed_ms: Some(elapsed.as_secs_f64() * 1000.0),
            action_count: request["actions"]
                .as_array()
                .map(|actions| actions.len() as u64),
            actor: Some(self.actor.as_str().to_owned()),
            ..Row::default()
        };

        // A failure keeps its fixed code (never its message), so the app can
        // say why in plain words. A refusal for another app in front says
        // whether some of the command was sent before it, and why it was
        // refused.
        if !start
            && !ok
            && let Some(code) = failure_code(reply)
        {
            if code == Failure::Code(Code::FocusChanged) {
                let sent = reply["performed"]
                    .as_u64()
                    .is_some_and(|performed| performed > 0);
                row.partial = Some(sent || reply["partial"] == true);
                row.reason = focus_reason(reply).map(str::to_owned);
            }
            row.code = Some(code);
        }

        // Only an agent's own command names its host session; the person's,
        // through a viewer, never does.
        if self.actor == Actor::Agent {
            row.session = self
                .host_session
                .as_ref()
                .map(|session| session.key().as_str().to_owned());
            // A task ATLAS_TASK split from its session names its key, never its
            // name; a session's default task adds nothing.
            row.task = self
                .task
                .as_ref()
                .filter(|task| task.name().is_some())
                .map(|task| task.key().as_str().to_owned());
            // The picture before its first input, once saved: never one
            // still being written.
            row.before = self.doing.as_ref().and_then(|doing| doing.before().name());
            // The listed account its input acted in, as the input service
            // found it, and what let it act there: never for an app or site
            // the person didn't list.
            row.account = activity_log::Account::of(&reply["account"]);
            row.allowed = row
                .account
                .as_ref()
                .and_then(|_| serde_json::from_value(reply["allowed"].clone()).ok());
        }

        // A collection says how many files and bytes it kept, never which.
        if row.operation == Some(Op::Collect) {
            row.count = reply["count"].as_u64();
            row.bytes = reply["bytes"].as_u64();
        }

        // A screenshot names the file it gave: Atlas's own timestamp name,
        // never a path or a person's file.
        if row.operation == Some(Op::Screenshot)
            && let Some(capture) = reply["capture"].as_str()
            && crate::helper_info::capture_time(capture).is_some()
        {
            row.capture = Some(capture.to_owned());
        }

        if let Some(doing) = &self.doing {
            // Typed text names its field only by the role the helper found
            // it of, checking it had keyboard focus.
            doing.fill(&mut row, ok, reply["field"]["role"].as_str());
            if start {
                row.started = Some(true);
            }
            if let Some((app, id)) = app_seen(reply, doing.verb() == "install") {
                // A bundle identifier belongs only to the app this row
                // names, never to another app observed along the way.
                let named = row.app.get_or_insert_with(|| app.clone());
                if same_text(named, &app) {
                    row.bundle_id = id;
                }
            }
        }

        row
    }
}

#[cfg(test)]
#[path = "record_tests.rs"]
mod tests;
