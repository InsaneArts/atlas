//! Changes sent to the helper as recorded mutations: refused while agents
//! are stopped, kept pending until a reply proves what they did, and cut
//! short by a stop. A reply's completion is checked against its mutation.
use super::{
    Actor, Client, picture,
    record::{NOT_RECORDED, recorded_code},
    run::RUN_MARGIN,
};
use crate::link::{Capability, Route};
use atlas_control::{Lease, Ownership, Pending, SharedLease, executors::Executor};
use atlas_core::{
    actions::{Batch, Expect, Verification},
    desktop::Kind,
    error::{Code, Error, Result},
    files::Token,
    outcomes::Outcome,
    protocol::{
        Expected, JobId, JobReply, JobStart, JobState, JobView, SessionPin, StopCameTo, Stopped,
    },
    session::InputEpoch,
    time::ms,
    transport::{self, Transport},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    future::Future,
    time::{Duration, Instant},
};
use tokio::sync::MutexGuard;

/// How long a service is given to say what a change came to, once its
/// reply was lost.
const OUTCOME_WAIT: Duration = Duration::from_secs(2);
/// How long a VM's guest is given, through its keeper and a lane of its
/// own, to say what a change came to once its reply was lost.
const KEPT_OUTCOME_WAIT: Duration = Duration::from_secs(10);
/// How long a VM's guest is given to start a job and say so: longer than
/// it waits for the job's program to start.
const JOB_START: Duration = Duration::from_secs(30);
/// How long a VM's guest is given to remove a copy and say what it came to:
/// it may first put right what an earlier change to it left.
const REMOVE_COPY: Duration = Duration::from_secs(60);
/// How long a VM's guest is given to take input, send one batch of it, or
/// let it go, and say so: longer than its input service gives one batch.
const INPUT: Duration = Duration::from_secs(30);
/// How long a VM's guest is given to open a page for the person and say
/// how it went: longer than it lets `open` run.
const PERSON_OPEN: Duration = Duration::from_secs(45);

/// Whether the input service proved it sent nothing for a request: only
/// checked it before a command types, or refused it before its first event
/// to ask the person, or for a Look Only account. A refusal after some of
/// it ran, partly or uncertainly, keeps its picture.
fn gated(reply: &Value) -> bool {
    reply["dry"] == true
        || reply["ok"] == false
            && matches!(
                Code::of_reply(reply, Code::Native),
                Code::WaitingForPerson | Code::Denied
            )
            && reply["performed"].as_u64().unwrap_or(0) == 0
            && reply["partial"] != true
            && reply["uncertain"] != true
}

/// Whether any of an input may have been sent, as its `reply` says: done,
/// done in part, or of an outcome not known. A certain refusal, a check
/// that sent nothing, and whatever says it was never sent prove none was.
fn may_have_gone(reply: &Result<Value>) -> bool {
    match reply {
        Err(error) => error.uncertain && error.details.get("sent") != Some(&json!(false)),
        Ok(reply) if reply["sent"] == false || reply["dry"] == true => false,
        Ok(reply) if reply["ok"] == false => {
            reply["uncertain"] == true
                || reply["partial"] == true
                || reply["performed"].as_u64().unwrap_or(0) > 0
        }
        Ok(_) => true,
    }
}

/// One change to the helper. Its wire request, completion proof, destination
/// and ownership all come from this one value, independently of the tolerant
/// activity-log vocabulary, so they cannot disagree.
#[derive(Debug)]
pub(crate) enum Mutation<'a> {
    Input {
        actions: Batch<'a>,
        owner: &'a str,
        epoch: InputEpoch,
        /// The picture before it, being taken since its session was known:
        /// kept apart, so the change it goes with stays small.
        picture: Option<Box<picture::Taking>>,
        /// An agent's command names the app it acted in.
        app: bool,
        expect: Option<&'a Expect>,
        /// The accounts and grants an agent's input is judged by, while the
        /// person lists any; none keeps the request as it always was.
        asking: Option<Value>,
        /// The person's own input to a VM's guest, under the owner they
        /// took control by: a Stop neither refuses it nor ends it there.
        person: bool,
    },
    Run {
        argv: Vec<String>,
        timeout: Duration,
        pin: Option<SessionPin>,
    },
    JobStart {
        start: JobStart,
        uid: u32,
        pin: SessionPin,
    },
    JobStop {
        id: &'a JobId,
        expected: &'a Expected,
        grace: Duration,
    },
    Restart,
    Logout {
        force: bool,
    },
    /// A VM guest's copy removed, while it is still the folder `node` says.
    RemoveCopy {
        copy: &'a Token,
        node: &'a str,
    },
    /// Input on a VM's guest taken by `owner` for an agent, or for the
    /// `person`, in the session `epoch` names: the owner its input and its
    /// release name.
    Acquire {
        owner: &'a str,
        epoch: InputEpoch,
        person: bool,
    },
    /// The person's control of a VM's guest input, taken by `owner`, kept a
    /// while longer.
    Renew {
        owner: &'a str,
    },
    /// Input on a VM's guest let go of by `owner`, and whatever it left held
    /// released: the `person`'s own, or an agent's.
    Release {
        owner: &'a str,
        person: bool,
    },
    /// A page opened in a browser on a VM's guest for the person, under
    /// `lease`, the owner their control holds there: `url` in the app named
    /// `app`.
    PersonOpen {
        app: &'a str,
        url: &'a str,
        lease: &'a str,
    },
    /// A VM's guest's own environment worker handed `packet`, in the
    /// session `pin` names, stopped after `timeout`: `apply` when it may
    /// change the guest. It goes as the change `change`, named by its
    /// caller first, so what the caller keeps of it carries that name.
    Environment {
        packet: &'a Value,
        apply: bool,
        timeout: Duration,
        pin: SessionPin,
        change: &'a Token,
    },
}

impl Mutation<'_> {
    /// The request this mutation sends.
    pub(crate) fn request(&self) -> Value {
        match self {
            Self::Input {
                actions,
                owner,
                epoch,
                app,
                expect,
                asking,
                person,
                ..
            } => {
                let mut request = json!({
                    "op": "input",
                    "actions": actions.wire(),
                    "owner": owner,
                    "epoch": epoch,
                    "app": app,
                });
                if let Some(expect) = expect {
                    request["expect"] = json!(expect);
                }
                if let Some(asking) = asking {
                    request["asking"] = asking.clone();
                }
                if *person {
                    request["person"] = json!(true);
                }
                request
            }
            Self::Run { argv, timeout, pin } => {
                let mut request = json!({"op": "run", "argv": argv, "timeoutMs": ms(*timeout)});
                if let Some(pin) = pin {
                    request["session"] = json!(pin);
                }
                request
            }
            Self::JobStart { start, uid, pin } => {
                let mut request = json!({
                    "op": "job",
                    "action": "start",
                    "argv": start.argv,
                    "lifetimeMs": ms(start.lifetime),
                    "uid": uid,
                    "session": pin,
                });
                if let Some(name) = &start.name {
                    request["name"] = json!(name);
                }
                if let Some(task) = &start.task {
                    request["task"] = json!(task);
                }
                if let Some(session) = &start.session {
                    request["hostSession"] = json!(session);
                }
                request
            }
            Self::JobStop {
                id,
                expected,
                grace,
            } => json!({
                "op": "job",
                "action": "stop",
                "id": id,
                "expect": expected,
                "graceMs": ms(*grace),
            }),
            Self::Restart => json!({"op": "restart"}),
            Self::Logout { force } => json!({"op": "logout", "force": force}),
            Self::RemoveCopy { copy, node } => {
                json!({"op": "remove-copy", "copy": copy, "node": node})
            }
            Self::Acquire {
                owner,
                epoch,
                person,
            } => {
                json!({"op": "acquire", "owner": owner, "epoch": epoch, "person": person})
            }
            Self::Renew { owner } => json!({"op": "renew", "owner": owner, "person": true}),
            Self::Release { owner, person } => {
                let mut request = json!({"op": "release", "owner": owner});
                if *person {
                    request["person"] = json!(true);
                }
                request
            }
            Self::PersonOpen { app, url, lease } => {
                json!({"op": "person-open", "app": app, "url": url, "lease": lease,
                    "person": true})
            }
            Self::Environment {
                packet,
                apply,
                timeout,
                pin,
                ..
            } => json!({"op": "environment", "apply": apply, "timeoutMs": ms(*timeout),
                "session": pin, "packet": packet}),
        }
    }

    /// Whether what it came to is a command's own end: a command, or one
    /// the environment worker runs.
    fn command(&self) -> bool {
        match self {
            Self::Run { .. } => true,
            Self::Environment { packet, .. } => packet["request"]["operation"] == "run",
            Self::Input { .. }
            | Self::JobStart { .. }
            | Self::JobStop { .. }
            | Self::Restart
            | Self::Logout { .. }
            | Self::RemoveCopy { .. }
            | Self::Acquire { .. }
            | Self::Renew { .. }
            | Self::Release { .. }
            | Self::PersonOpen { .. } => false,
        }
    }

    pub(crate) fn validate(&self, reply: &Value) -> Result<()> {
        if reply["ok"] != true {
            return Ok(());
        }

        let valid = match self {
            // A checked batch is confirmed only with its expectation echoed: a
            // service that ignored it posted the input unchecked. An action
            // on an element is confirmed only with how it was verified, and
            // one already as asked (matched) sent nothing, so is not counted.
            // A check before a command types sends nothing: confirmed only as
            // judged, with nothing performed.
            Self::Input {
                asking: Some(asking),
                ..
            } if asking["dry"] == true => reply["dry"] == true && reply["performed"] == 0,
            Self::Input {
                actions, expect, ..
            } => {
                let count = actions.actions().len() as u64;
                let on_elements = actions
                    .actions()
                    .iter()
                    .any(|action| action.element_action().is_some());
                let verification = Verification::deserialize(&reply["verification"]).ok();
                let performed = reply["performed"].as_u64();
                (performed == Some(count)
                    || (verification == Some(Verification::Matched)
                        && performed == count.checked_sub(1)))
                    && expect.is_none_or(|expect| reply["expect"] == json!(expect))
                    && (!on_elements
                        || (reply["mechanism"] == "accessibility" && verification.is_some()))
            }
            Self::JobStart { uid, .. } => {
                matches!(JobReply::deserialize(reply), Ok(JobReply::Start { job }) if job_started(*uid, &job))
            }
            Self::JobStop { id, .. } => match JobReply::deserialize(reply) {
                Ok(JobReply::Stop(Stopped { job, came_to })) => {
                    let confirmed = match came_to {
                        StopCameTo::Signalled(signal) => signal == "SIGTERM",
                        StopCameTo::AlreadyEnded(ended) => ended,
                        StopCameTo::AlreadyStopping(stopping) => stopping,
                    };
                    id.as_str() == job.id.as_str() && confirmed
                }
                _ => false,
            },
            // The guest opens a page as it runs a command: how it ended says
            // whether it opened.
            Self::Run { .. } | Self::PersonOpen { .. } => ended_as_command(reply),
            Self::Environment { .. } if self.command() => ended_as_command(reply),
            Self::Restart | Self::Logout { .. } => true,
            // What a removal came to names the copy it was asked for.
            Self::RemoveCopy { copy, .. } => {
                reply["op"] == "remove-copy"
                    && reply["copy"] == json!(copy)
                    && reply["outcome"].is_string()
            }
            Self::Acquire { .. } | Self::Renew { .. } => true,
            // Only a release that says so let go of what was held.
            Self::Release { .. } => reply["released"] == true,
            // Any other request of the worker's is answered by the worker's
            // own whole answer, kept as what the change came to.
            Self::Environment { .. } => {
                reply["op"] == "environment"
                    && reply["exitCode"].is_i64()
                    && reply["result"]["ok"].is_boolean()
            }
        };

        valid.then_some(()).ok_or_else(unconfirmed)
    }
}

/// Whether `reply` says how a command ended: whether its time ran out, and
/// its exit code, or the signal or timeout it ended by.
fn ended_as_command(reply: &Value) -> bool {
    reply["timedOut"].is_boolean()
        && reply.get("exitCode").is_some()
        && (reply["exitCode"].is_i64()
            || (reply["exitCode"].is_null()
                && (reply["timedOut"] == true
                    || reply["signal"]
                        .as_str()
                        .is_some_and(|s| s.starts_with("SIG") && s.len() <= 32))))
}

/// A reply that does not prove what the helper did, which is then not known.
pub(crate) fn unconfirmed() -> Error {
    Error::new(
        Code::Protocol,
        "Helper did not confirm operation completion",
    )
    .uncertain()
}

impl Client {
    /// [`unconfirmed`], said of the desktop this client acts on.
    pub(crate) fn unconfirmed(&self) -> Error {
        if !matches!(self.desktop().kind(), atlas_core::desktop::Kind::Vm(_)) {
            return unconfirmed();
        }
        Error::new(
            Code::Protocol,
            format!(
                "{} did not confirm operation completion",
                self.selected.name
            ),
        )
        .uncertain()
    }
}

/// Whether a job start's reply proves the job it started: a leader that
/// is a group of its own, an exact start time, the boot it started in, the
/// helper account `uid` it was for, and a state. Else a job may run that
/// the person's side knows nothing of.
fn job_started(uid: u32, job: &JobView) -> bool {
    job.pid.is_some_and(|pid| pid > 1)
        && job.pgid == job.pid
        && job
            .start
            .is_some_and(|[seconds, micros]| seconds > 0 && micros < 1_000_000)
        && !job.boot.is_empty()
        && uid == job.uid
        && match job.state {
            JobState::Running | JobState::Stopping | JobState::Ended => true,
            JobState::Starting | JobState::Launched => false,
        }
}

/// What the person's own change to a VM's guest input carries: the
/// keeper's capability for the person, and the lease and the frame seen at
/// `observed_at` that authorize their input.
pub(crate) struct ForPerson<'a> {
    pub(crate) capability: &'a str,
    pub(crate) lease: Option<(&'a SharedLease, &'a str)>,
    pub(crate) observed_at: Option<Instant>,
}

/// The person's lease, locked for only the final authorization and the
/// bounded sending of the request, once it still names `lease`'s owner and
/// the frame seen at `observed_at` is still fresh.
async fn authorize<'a>(
    lease: Option<(&'a SharedLease, &str)>,
    observed_at: Option<Instant>,
) -> Result<Option<MutexGuard<'a, Lease>>> {
    let authorization = match lease {
        Some((state, owner)) => {
            let mut state = state.lock().await;
            state.require(owner)?;
            Some(state)
        }
        None => None,
    };

    if observed_at.is_some_and(|at| at.elapsed() >= Duration::from_secs(8)) {
        return Err(Error::stale_frame());
    }

    Ok(authorization)
}

impl Client {
    /// Send `mutation` to the helper, or to its input service for input, as
    /// a recorded mutation: refused while agents are stopped when it is one
    /// of theirs, carried out under its own claim unless its caller holds
    /// one, and settled only once its reply proves what it did. With
    /// `lease` the person's input is authorized under it, and with
    /// `observed_at` the frame it acts on must still be fresh.
    pub(crate) async fn mutate(
        &self,
        mut mutation: Mutation<'_>,
        lease: Option<(&SharedLease, &str)>,
        observed_at: Option<Instant>,
        // Control to let go of once the request has reached the helper; its
        // claim is then marked as a running command.
        release: Option<Ownership>,
    ) -> Result<Value> {
        debug_assert!(
            release.is_none() || matches!(mutation, Mutation::Run { .. }),
            "only a command started with run lets go of control while it runs"
        );
        // A VM's changes go through its keeper: a command and a job's start
        // or stop, which `mutate_vm` carries.
        if let Kind::Vm(_) = self.desktop().kind() {
            return Err(self.unreachable());
        }
        self.reach().await?;
        let started = Instant::now();
        self.controller.interrupt().check()?;
        let command = release.is_some();
        let agent = self.actor == Actor::Agent && self.doing.is_some();
        let (agent_command, stop_before) = match mutation {
            Mutation::Run { .. } => (agent, agent),
            Mutation::JobStart { .. } | Mutation::JobStop { .. } => (false, agent),
            Mutation::Input { .. }
            | Mutation::Restart
            | Mutation::Logout { .. }
            | Mutation::RemoveCopy { .. }
            | Mutation::Acquire { .. }
            | Mutation::Renew { .. }
            | Mutation::Release { .. }
            | Mutation::PersonOpen { .. }
            | Mutation::Environment { .. } => (false, false),
        };
        if stop_before && self.stop_marked() {
            return Err(Error::stopped());
        }

        // The picture before an agent's input is taken beside its preflight,
        // and kept only when it is in hand before the input is sent: the
        // input waits for it until its deadline at most, and goes either way.
        let picture = match &mut mutation {
            Mutation::Input { picture, .. } => picture.take().map(|taking| *taking),
            _ => None,
        };
        // Connect without holding the lease. Release can cancel slow preflight.
        let connection = self.connect(&mutation).await?;
        let authorization = authorize(lease, observed_at).await?;
        // The only picture ever saved or shown is the frame in hand here,
        // before the input is sent. A frame later than this is never read:
        // `taken` drops its task, and with it the frame, should the helper
        // still take one after the input.
        let picture = match picture {
            Some(taking) => taking.taken().await,
            None => None,
        };
        let mut claim = self.claim(&mutation, lease.is_some(), command)?;
        // The change goes by one name on both sides: its own claim's, when
        // it has one, so what is pending here is what the helper remembers.
        let change = claim
            .as_ref()
            .and_then(|claim| Token::parse(claim.generation()))
            .unwrap_or_default();
        let mut request = mutation.request();
        request["change"] = json!(change);
        let sent = self.send(connection, &request, claim.as_ref()).await?;

        drop(authorization);
        // A command an agent started lets go of control once its request is
        // sent: from here its claim, marked as a running command, keeps
        // recovery out until it ends, and other agents may act beside it.
        drop(release);

        let reply = if agent_command {
            self.run_to_its_end(
                sent.finish(),
                (&mutation, &change),
                &request,
                command,
                &mut claim,
                started,
            )
            .await
        } else {
            self.answer_or_ask(sent, &mutation, &change, started).await
        };
        if let Some(picture) = picture {
            self.keep_before(picture, &mutation, &reply);
        }
        let reply = reply?;
        mutation.validate(&reply)?;

        let mut reply = self
            .settle(&request, reply, command, claim, started)
            .await?;
        // What the input service says of the element an input reached is
        // for the facts of its picture alone, and the account it acted in
        // and what let it are for its activity row alone: kept as its row
        // was written, never in the reply. A command that types in batches
        // keeps the account for the row that stands for them all.
        if matches!(mutation, Mutation::Input { .. }) {
            self.keep_from_reply(&mut reply);
        }
        Ok(reply)
    }

    /// Keep `picture`, taken before the input `mutation` sent, as its
    /// `reply` says. A request the person must be asked about, or that a
    /// Look Only account refused, sent nothing: no picture is kept for it,
    /// and the attempt allowed after it takes its own. A lost reply may
    /// follow input that was sent, so its picture is kept.
    fn keep_before(
        &self,
        (picture, admitted): (crate::before::Raw, atlas_control::Visible),
        mutation: &Mutation<'_>,
        reply: &Result<Value>,
    ) {
        let Mutation::Input {
            actions,
            epoch,
            expect,
            ..
        } = mutation
        else {
            return;
        };
        if reply.as_ref().is_ok_and(gated) {
            if let Some(doing) = &self.doing {
                doing.before().reset();
            }
            // What the person is asked about shows it, in their question
            // alone: never in activity. Not when the input service brought
            // an app or window forward first, for a target or a
            // referenced element: then the screen is taken afresh.
            let prepared = expect.is_some()
                || actions
                    .actions()
                    .iter()
                    .any(|action| matches!(action, atlas_core::actions::Action::Reference { .. }));
            if crate::asking::asks_person(reply) && !prepared {
                self.keep_for_ask(picture, admitted);
            }
        } else {
            self.keep_picture(picture, actions.actions(), epoch);
        }
    }

    /// [`Client::keep_before`] on a VM, only for input that may have gone,
    /// and once a proof after it shows what the input's own proof `proved`
    /// showed: a picture the person may have been in, or one of input proven
    /// never sent, is never kept, nor put to them.
    async fn keep_before_on_vm(
        &self,
        picture: (crate::before::Raw, atlas_control::Visible),
        proved: Option<&super::Pinned>,
        mutation: &Mutation<'_>,
        reply: &Result<Value>,
    ) {
        let unchanged = match proved {
            Some(proved) if may_have_gone(reply) => self.reproved(proved).await.is_ok(),
            _ => false,
        };
        if unchanged {
            self.keep_before(picture, mutation, reply);
        } else if let Some(doing) = &self.doing {
            doing.before().reset();
        }
    }

    /// Take from an input's `reply`, its row written, what is for that row
    /// and its picture alone: the element it reached, and the listed
    /// account it acted in with what let it, noted for the row that stands
    /// for all of a command's batches.
    pub(super) fn keep_from_reply(&self, reply: &mut Value) {
        let Some(reply) = reply.as_object_mut() else {
            return;
        };
        reply.remove("element");
        let account = reply.remove("account");
        let allowed = reply.remove("allowed");
        if let Some(doing) = &self.doing
            && let Some(account) = account
        {
            doing.note_account(account, allowed);
        }
    }

    /// Where `mutation` goes: the input service for input, and the helper
    /// daemon for everything else. Changes reach the helper login's socket
    /// only: a machine desktop takes them once it keeps their records.
    pub(super) fn transport_for(&self, mutation: &Mutation<'_>) -> Result<Transport> {
        let daemon = self.link.socket()?;
        Ok(match mutation {
            Mutation::Input { .. } => self.input_transport()?,
            // A long command's reply comes after it ends, and after the
            // helper has stopped whatever it left running.
            Mutation::Run { timeout, .. } => {
                let mut transport = daemon.clone();
                transport.timeout = transport.timeout.max(*timeout + RUN_MARGIN);
                transport
            }
            Mutation::JobStart { .. }
            | Mutation::JobStop { .. }
            | Mutation::Restart
            | Mutation::Logout { .. } => daemon.clone(),
            // Only a VM's guest keeps copies of its own, removed through its
            // keeper, and is handed its own environment worker's requests; and
            // input on one is taken and let go of through it, where the
            // helper's is taken under its caller's own claim, and the
            // person's kept through the viewer's own requests.
            Mutation::RemoveCopy { .. }
            | Mutation::Acquire { .. }
            | Mutation::Renew { .. }
            | Mutation::Release { .. }
            | Mutation::PersonOpen { .. }
            | Mutation::Environment { .. } => {
                return Err(self.unreachable());
            }
        })
    }

    async fn connect(&self, mutation: &Mutation<'_>) -> Result<transport::Pending> {
        let transport = self.transport_for(mutation)?;
        transport
            .connect()
            .await
            .map_err(atlas_core::context::context(
                "Connect mutation service",
                &transport.path,
            ))
    }

    /// The claim the mutation is carried out under, marked as a running command for
    /// a `command` that lets go of control. Restart, log-out and standalone
    /// input (input without a lease) run under the claim their caller holds
    /// through verification or cleanup, so they take none here.
    fn claim(
        &self,
        mutation: &Mutation<'_>,
        leased: bool,
        command: bool,
    ) -> Result<Option<Pending>> {
        let callers = match mutation {
            Mutation::Restart | Mutation::Logout { .. } => true,
            Mutation::Input { .. } => !leased,
            Mutation::Run { .. }
            | Mutation::JobStart { .. }
            | Mutation::JobStop { .. }
            | Mutation::RemoveCopy { .. }
            | Mutation::Acquire { .. }
            | Mutation::Renew { .. }
            | Mutation::Release { .. }
            | Mutation::PersonOpen { .. }
            | Mutation::Environment { .. } => false,
        };
        if callers {
            return Ok(None);
        }

        let claim = if command {
            self.controller.quarantine_command()
        } else {
            self.controller.quarantine()
        };
        claim.map(Some)
    }

    /// Send `request` over `connection`, the last moment a stop refuses it:
    /// it is sent whole, or not at all, so its `claim` is settled whenever
    /// it is not sent.
    async fn send(
        &self,
        connection: transport::Pending,
        request: &Value,
        claim: Option<&Pending>,
    ) -> Result<transport::Pending> {
        let interrupt = self.controller.interrupt();
        let sent = {
            let _sending = interrupt.sending();
            match interrupt.check() {
                Ok(()) => connection.dispatch(request).await,
                Err(stop) => Err(stop),
            }
        };

        if let (Err(error), Some(claim)) = (&sent, claim)
            && !error.uncertain
        {
            self.controller.clear_if(claim)?;
        }

        sent
    }

    /// The reply to a sent request, unless a signal's stop cuts it short
    /// once its grace is over.
    pub(super) async fn answer(&self, sent: transport::Pending) -> Result<Value> {
        let interrupt = self.controller.interrupt();
        tokio::select! {
            biased;
            reply = sent.finish() => reply,
            signal = interrupt.cut() => Err(interrupt.cut_short(signal)),
        }
    }

    /// [`Client::answer`] to `mutation`, sent under the name `change`, as
    /// [`Client::answer_or_ask_for`] says.
    async fn answer_or_ask(
        &self,
        sent: transport::Pending,
        mutation: &Mutation<'_>,
        change: &Token,
        started: Instant,
    ) -> Result<Value> {
        self.answer_or_ask_for(sent.finish(), (mutation, change), started)
            .await
    }

    /// [`Client::answer`] to the change `asked` names, its `reply` to come.
    /// When that reply never arrives whole, the service that took it is
    /// asked what the change came to, and a reply it remembers stands for
    /// the one that was lost, with the time since `started` for how long it
    /// took; anything else it says leaves the loss as it was. A reply that
    /// arrived and was wrong is never asked for again, and a signal's stop
    /// cuts the question as it cuts the wait.
    async fn answer_or_ask_for(
        &self,
        reply: impl Future<Output = Result<Value>>,
        asked: (&Mutation<'_>, &Token),
        started: Instant,
    ) -> Result<Value> {
        let interrupt = self.controller.interrupt();
        tokio::select! {
            biased;
            reply = self.answered_or_asked(reply, asked, started) => reply,
            signal = interrupt.cut() => Err(interrupt.cut_short(signal)),
        }
    }

    /// `reply`, or what the service remembers of the change `asked` names
    /// once that reply was lost, as [`Client::answer_or_ask`] says.
    async fn answered_or_asked(
        &self,
        reply: impl Future<Output = Result<Value>>,
        (mutation, change): (&Mutation<'_>, &Token),
        started: Instant,
    ) -> Result<Value> {
        match reply.await {
            Err(lost) if transport::reply_lost(&lost) => {
                let Some(mut reply) = self.remembered(mutation, change).await else {
                    return Err(lost);
                };
                reply["elapsedMs"] = json!(started.elapsed().as_secs_f64() * 1000.0);
                Ok(reply)
            }
            reply => reply,
        }
    }

    /// The final reply the service `mutation` went to remembers for
    /// `change`, when it remembers one. A command started with `run` in the
    /// helper login is never asked about: its reply is its output and the
    /// group it started, which no remembered reply holds, and the helper
    /// ends it when its connection goes. A VM's guest keeps a command's
    /// reply with what it printed, says `outputTruncated` when that was cut,
    /// and a reply it kept without it says its output is unavailable.
    async fn remembered(&self, mutation: &Mutation<'_>, change: &Token) -> Option<Value> {
        let asking = json!({"op": "outcome", "change": change});
        if let Kind::Vm(_) = self.desktop().kind() {
            let mut reply = self.kept_on_vm(change).await?;
            if mutation.command() {
                match reply["truncated"].as_bool() {
                    None => reply["output"] = json!("unavailable"),
                    // Said in the word a command's reply always cuts by.
                    Some(true) => reply["outputTruncated"] = json!(true),
                    Some(false) => {}
                }
            }
            return Some(reply);
        }
        match mutation {
            Mutation::Run { .. } => return None,
            Mutation::Input { .. }
            | Mutation::JobStart { .. }
            | Mutation::JobStop { .. }
            | Mutation::Restart
            | Mutation::Logout { .. }
            | Mutation::RemoveCopy { .. }
            | Mutation::Acquire { .. }
            | Mutation::Renew { .. }
            | Mutation::Release { .. }
            | Mutation::PersonOpen { .. }
            | Mutation::Environment { .. } => {}
        }
        let mut transport = self.transport_for(mutation).ok()?;
        transport.timeout = OUTCOME_WAIT;
        let answer = transport.call(&asking).await.ok()?;
        Outcome::remembered(&answer)
    }

    /// The final reply a VM's guest kept for `change`, when it keeps one,
    /// asked in whatever generation is live: the guest's disk keeps it.
    pub(super) async fn kept_on_vm(&self, change: &Token) -> Option<Value> {
        let asking = json!({"op": "outcome", "change": change});
        let link = self.link.clone().with_timeout(KEPT_OUTCOME_WAIT);
        Outcome::remembered(&link.call(&asking).await.ok()?)
    }

    /// The reply to an agent's sent command, `reply` to come, which is
    /// written as started first. It runs until it ends, unless the person
    /// stops agents: then the connection is dropped, which ends the command
    /// in the helper. What it did by then is unknown, so it stays pending. A
    /// command that started ends with a row too, however it ends. A signal's
    /// stop cuts a command still unanswered after its grace the same way. A
    /// reply lost on its way from a VM is asked for, as the guest keeps it.
    async fn run_to_its_end(
        &self,
        reply: impl Future<Output = Result<Value>>,
        asked: (&Mutation<'_>, &Token),
        request: &Value,
        command: bool,
        claim: &mut Option<Pending>,
        started: Instant,
    ) -> Result<Value> {
        let interrupt = self.controller.interrupt();
        let _ = self.record_start(request).await;
        let ended = tokio::select! {
            biased;
            reply = self.answered_or_asked(reply, asked, started) => reply,
            () = self.stopped_while_running() => {
                Err(self.stopped().uncertain())
            }
            signal = interrupt.cut() => Err(interrupt.cut_short(signal)),
        };

        let Err(error) = ended else {
            return ended;
        };

        // Its outcome is unknown from here: it stops counting as a running
        // command before its row is written, which may wait for another
        // command's.
        let _recording = interrupt.step();
        if command && let Some(claim) = claim.take() {
            self.controller.abandon_command(claim);
        }
        let failed = json!({"ok": false, "code": recorded_code(&error)});
        let _ = self.record(request, &failed, started.elapsed()).await;
        Err(error)
    }

    /// Settle `request` once its `reply` is confirmed: a command whose
    /// helper could not say what it did is unknown from here, before its row
    /// is written, and any other outcome the helper is sure of clears its
    /// claim. A VM's guest is told once its claim is cleared, never before:
    /// what its command left is the guest's own to keep. What could not be
    /// cleared or recorded is said in warnings.
    pub(super) async fn settle(
        &self,
        request: &Value,
        mut reply: Value,
        command: bool,
        mut claim: Option<Pending>,
        started: Instant,
    ) -> Result<Value> {
        let unknown = command && reply["uncertain"] == true;
        let _recording = unknown.then(|| self.controller.interrupt().step());
        if unknown && let Some(claim) = claim.take() {
            self.controller.abandon_command(claim);
        }
        let vm = matches!(self.desktop().kind(), Kind::Vm(_));

        let mut warnings = Vec::new();
        // Any command run in the helper under a claim (an agent's own, an
        // environment's step, an app opened) may leave work running in its
        // group: it is kept before its claim is cleared, so the person never
        // signs in beside it. Work that can't be noted keeps the claim, as
        // an unknown outcome, until a later look notes it or finds it ended.
        if request["op"] == "run"
            && !vm
            && reply["uncertain"] != true
            && let Some(group) = started_group(&reply)
            && let Err(error) = self.controller.note_run_group(group)
        {
            if let Some(claim) = claim.take() {
                self.controller.keep_unrecorded_run(claim, group);
            }
            warnings.push(format!(
                "The command finished, but what it left running could not be noted, so Atlas \
                 treats its outcome as unknown until it can: {error}"
            ));
        }
        if let Some(claim) = &claim
            && reply["uncertain"] != true
        {
            match self.controller.clear_if(claim) {
                // Said only to a guest that may have heard of it.
                Ok(()) if vm && reply["sent"] != false => {
                    if let Some(change) = Token::parse(claim.generation()) {
                        self.settle_guest(&[change]).await;
                    }
                }
                Ok(()) => {}
                Err(error) => warnings.push(format!(
                    "Operation completed, but its pending marker could not be cleared: {error}"
                )),
            }
        }

        // The person's taking, keeping and giving back of control is no
        // row of its own, on a VM as on Second Login: only their input is.
        // Nor is the page a sign-in opens on a VM: it names the site.
        let control = self.actor == Actor::Viewer
            && matches!(
                request["op"].as_str(),
                Some("acquire" | "renew" | "release" | "person-open")
            );
        if !control
            && self
                .record(request, &reply, started.elapsed())
                .await
                .is_err()
        {
            warnings.push(NOT_RECORDED.to_owned());
        }

        if !warnings.is_empty() {
            reply["warnings"] = json!(warnings);
        }

        Ok(reply)
    }

    /// [`Client::mutate`] on a VM, in the generation `generation` of its
    /// keeper's session its command's proof was taken in: a command, a job's
    /// start or stop, a copy's removal, a request of its environment worker,
    /// or input taken, sent or let go of on its input service's lane,
    /// claimed as the guest's before anything goes, said through its keeper,
    /// and settled with the guest once its claim is cleared. An agent's
    /// change is cut short by the person's Stop, its outcome left pending
    /// until the guest answers it. Input let go of is cleanup: it goes after
    /// a signal's stop or the person's Stop as well. Anything else is refused
    /// before it is claimed.
    pub(crate) async fn mutate_vm(
        &self,
        mutation: Mutation<'_>,
        generation: u64,
        release: Option<Ownership>,
    ) -> Result<Value> {
        self.mutate_vm_as(mutation, generation, release, None).await
    }

    /// [`Client::mutate_vm`], for the person's own control of the guest's
    /// input when `person` says so: carried with the keeper's capability
    /// for the person, and authorized by their lease and the frame they
    /// acted on, when it names them, right before it goes.
    pub(crate) async fn mutate_vm_as(
        &self,
        mut mutation: Mutation<'_>,
        generation: u64,
        release: Option<Ownership>,
        person: Option<ForPerson<'_>>,
    ) -> Result<Value> {
        self.reach().await?;
        let within = match (self.desktop().kind(), &mutation) {
            (
                Kind::Vm(_),
                Mutation::Run { timeout, .. } | Mutation::Environment { timeout, .. },
            ) => *timeout + RUN_MARGIN,
            (Kind::Vm(_), Mutation::JobStart { .. }) => JOB_START,
            (Kind::Vm(_), Mutation::JobStop { .. }) => self.link.timeout(),
            (Kind::Vm(_), Mutation::RemoveCopy { .. }) => REMOVE_COPY,
            (
                Kind::Vm(_),
                Mutation::Input { .. }
                | Mutation::Acquire { .. }
                | Mutation::Renew { .. }
                | Mutation::Release { .. },
            ) => INPUT,
            // Only the person opens a page, on their own lane.
            (Kind::Vm(_), Mutation::PersonOpen { .. }) if person.is_some() => PERSON_OPEN,
            _ => return Err(self.unreachable()),
        };
        debug_assert!(
            release.is_none() || matches!(mutation, Mutation::Run { .. }),
            "only a command started with run lets go of control while it runs"
        );
        let started = Instant::now();
        let cleanup = matches!(mutation, Mutation::Release { .. });
        if !cleanup {
            self.controller.interrupt().check()?;
        }
        // A read of the guest's environment takes no control: it is claimed
        // as a command is, so other agents act beside it while it runs.
        let command =
            release.is_some() || matches!(mutation, Mutation::Environment { apply: false, .. });
        let agent = self.actor == Actor::Agent && self.doing.is_some();
        // An agent's environment request heeds the person's Stop whatever its
        // command records of itself: a plan's steps name no activity of their
        // own.
        let heeds_stop = agent
            || (self.actor == Actor::Agent && matches!(mutation, Mutation::Environment { .. }));
        if heeds_stop && !cleanup && self.stop_marked() {
            return Err(self.stopped());
        }
        let change = match &mutation {
            Mutation::Environment { change, .. } => (*change).clone(),
            _ => Token::new(),
        };
        // The picture before an agent's input is in hand before the input
        // is sent, or given up and cancelled then: a frame later than this
        // is never read.
        let (picture, proved) = match &mut mutation {
            Mutation::Input { picture, .. } => match picture.take() {
                Some(taking) => {
                    let proved = taking.proved().cloned();
                    ((*taking).taken().await, proved)
                }
                None => (None, None),
            },
            _ => (None, None),
        };
        let claim = if command {
            self.controller
                .quarantine_command_by(change.as_str(), Executor::Guest)?
        } else {
            self.controller
                .quarantine_by(change.as_str(), Executor::Guest)?
        };
        let mut request = mutation.request();
        request["change"] = json!(change);
        let link = self
            .link
            .clone()
            .with_timeout(self.link.timeout().max(within));
        let route = match (&mutation, &person) {
            (
                Mutation::Input { .. }
                | Mutation::Acquire { .. }
                | Mutation::Renew { .. }
                | Mutation::Release { .. }
                | Mutation::PersonOpen { .. },
                Some(person),
            ) => Route::Person(change.clone(), Capability::new(person.capability)),
            (
                Mutation::Input { .. }
                | Mutation::Acquire { .. }
                | Mutation::Renew { .. }
                | Mutation::Release { .. },
                None,
            ) => Route::Input(Some(change.clone())),
            _ => Route::Change(change.clone()),
        };
        let authority = person
            .as_ref()
            .map_or((None, None), |person| (person.lease, person.observed_at));
        let sent = self
            .send_change(
                &link,
                (&route, &request, generation),
                &claim,
                cleanup,
                authority,
            )
            .await
            .map_err(|error| self.pending_on_vm(error))?;
        // As for the helper login: control goes once the request is sent.
        drop(release);

        let mut claim = Some(claim);
        let asked = (&mutation, &change);
        let reply = match &mutation {
            Mutation::Run { .. } if agent => {
                self.run_to_its_end(
                    through_keeper(sent),
                    asked,
                    &request,
                    command,
                    &mut claim,
                    started,
                )
                .await
            }
            // The guest ends every job on the person's Stop: what this change
            // came to is then the guest's to say. A copy's removal is the
            // guest's own to refuse under a Stop, and its answer is waited for.
            // The guest ends its environment worker on the Stop too.
            Mutation::JobStart { .. } | Mutation::JobStop { .. } | Mutation::Environment { .. }
                if heeds_stop =>
            {
                tokio::select! {
                    biased;
                    reply = self.answer_or_ask_for(through_keeper(sent), asked, started) => reply,
                    () = self.stopped_while_running() => Err(self.stopped().uncertain()),
                }
            }
            _ => {
                self.answer_or_ask_for(through_keeper(sent), asked, started)
                    .await
            }
        };
        if let Some(picture) = picture {
            self.keep_before_on_vm(picture, proved.as_ref(), &mutation, &reply)
                .await;
        }
        let reply = reply.map_err(|error| self.pending_on_vm(error))?;
        // What the guest said of itself is said of the VM as it comes in.
        let reply = crate::vm::guest_words::reply_said_of(reply, &self.selected.name);
        mutation.validate(&reply).map_err(|_| self.unconfirmed())?;
        let mut reply = self
            .settle(&request, reply, command, claim, started)
            .await?;
        if reply["ok"] == false && reply["uncertain"] == true && reply.get("next").is_none() {
            reply["next"] = json!(self.kept_pending());
        }
        if matches!(mutation, Mutation::Input { .. }) {
            self.keep_from_reply(&mut reply);
        }
        Ok(reply)
    }

    /// `error`, of a change to this VM that may or may not have happened,
    /// with what an agent does about it there: the helper's own advice
    /// (a screenshot and a restart) is refused on a VM.
    pub(super) fn pending_on_vm(&self, error: Error) -> Error {
        if !error.uncertain || error.details.contains_key("next") {
            return error;
        }
        let next = self.kept_pending();
        error.with("next", json!(next))
    }

    /// What an agent does about a change to this VM whose outcome is not
    /// known.
    fn kept_pending(&self) -> String {
        let name = &self.selected.name;
        format!(
            "It may or may not have happened, so don't repeat it. It stays pending until {name} \
             answers what it came to; atlas --desktop {name} status shows it."
        )
    }

    /// Send `request`, the change `route` names, through `link`'s keeper in
    /// `generation`: connected first, which a signal's stop cuts; then sent,
    /// the last moment a stop refuses it, unless it is `cleanup`, which goes
    /// whatever the stop. The person's lease and the frame they acted on,
    /// when `authority` names them, authorize it at that moment too, held
    /// while it is sent. Its `claim` is settled whenever it is not sent.
    async fn send_change(
        &self,
        link: &crate::link::Link,
        (route, request, generation): (&Route, &Value, u64),
        claim: &Pending,
        cleanup: bool,
        (lease, observed_at): (Option<(&SharedLease, &str)>, Option<Instant>),
    ) -> Result<transport::Pending<crate::link::Stream>> {
        let interrupt = self.controller.interrupt();
        let connected = if cleanup {
            link.connect_change(route, request, generation).await
        } else {
            tokio::select! {
                biased;
                connected = link.connect_change(route, request, generation) => connected,
                signal = interrupt.cut() => Err(interrupt.cut_short(signal).certain()),
            }
        };
        let sent = match connected {
            Ok((connection, asked)) => match authorize(lease, observed_at).await {
                Ok(_authorized) => {
                    let _sending = interrupt.sending();
                    match interrupt.check() {
                        Err(stop) if !cleanup => Err(stop),
                        Ok(()) | Err(_) => connection.dispatch(&asked).await,
                    }
                }
                Err(refused) => Err(refused),
            },
            Err(error) => Err(error),
        };
        if let Err(error) = &sent
            && !error.uncertain
        {
            self.controller.clear_if(claim)?;
        }
        sent
    }
}

/// The reply to a change `sent` through a VM's keeper: the keeper's own word
/// that the guest's reply did not come whole is a reply lost on its way, and
/// what the change came to may be asked of the guest.
async fn through_keeper(sent: transport::Pending<crate::link::Stream>) -> Result<Value> {
    let reply = sent.finish().await?;
    if reply["ok"] == false && reply["sent"] == true && reply["uncertain"] == true {
        return Err(transport::lost_reply(transport::refusal(&reply)));
    }
    Ok(reply)
}

/// The process group of the command a `run` reply is of: the PID its
/// `started` event names, as the helper starts each command in a group of
/// its own.
fn started_group(reply: &Value) -> Option<i32> {
    reply["pid"]
        .as_i64()
        .or_else(|| {
            reply["events"]
                .as_array()?
                .iter()
                .find(|event| event["event"] == "started")?["pid"]
                .as_i64()
        })
        .and_then(|pid| i32::try_from(pid).ok())
}

#[cfg(test)]
#[path = "mutate_tests.rs"]
mod tests;
