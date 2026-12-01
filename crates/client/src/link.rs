//! How the station reaches a desktop's command service: the helper login's
//! Unix socket, whose peer the kernel names, or a lane of a machine
//! desktop's session, whose peer its handshake proves; a desktop Atlas
//! cannot reach now has neither, and is refused.
use atlas_core::{
    config::desktops::{Chosen, Selected},
    desktop::DesktopId,
    error::{Code, Error, Result},
    files::Token,
    protocol::{self, ConnectionPhase},
    transport::{Pending, Transport, refusal as refusal_of},
};
use atlas_session::{
    lane::{LaneId, LaneKind},
    secure::Secure,
    station::{Desktop, Raw},
};
use serde_json::Value;
use std::{
    io,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::UnixStream,
    time::{Instant, timeout_at},
};

mod keeper;

pub use keeper::Keeper;
#[cfg(any(test, feature = "test-support"))]
pub(crate) use keeper::Trust;
pub(crate) use keeper::probe;
pub(crate) use keeper::{Launchd, Patience};

#[derive(Clone, Debug)]
pub enum Link {
    Unix(Transport),
    Session(Session),
    /// A VM desktop's session keeper: its own calls, the reads it carries
    /// to the guest and the changes a command makes; every other request is
    /// refused.
    Keeper(Keeper),
    Unreachable(Unreachable),
}

/// A machine desktop's live generation, as the station reaches it.
#[derive(Clone, Debug)]
pub struct Session {
    pub desktop: Arc<Desktop>,
    pub timeout: Duration,
}

/// A desktop Atlas cannot reach now: every request is refused, saying why
/// when that is known, before anything is opened. A VM's looks for its
/// keeper again when it is used, and keeps the keeper it finds.
#[derive(Clone, Debug)]
pub struct Unreachable {
    pub selected: Arc<Selected>,
    pub timeout: Duration,
    /// Why it cannot be reached now, when that is known: its keeper is not
    /// running, say, or it is not paired yet.
    pub why: Option<String>,
    found: Found,
}

/// How an unreachable VM's keeper is looked for again: `selected`'s VM `vm`,
/// its requests answered within `timeout`, looked at as `patience` says.
pub(crate) type LookAgain = fn(&Selected, &DesktopId, Duration, Patience) -> Link;

/// The keeper a later look found, shared by every copy of the link that
/// looked, and how it looks.
#[derive(Clone, Debug)]
struct Found {
    keeper: Arc<std::sync::Mutex<Option<Keeper>>>,
    look: LookAgain,
}

impl Unreachable {
    /// `selected`'s desktop, which Atlas cannot reach now, as `why` says
    /// when that is known: its requests answered within `timeout` once its
    /// keeper is found.
    #[must_use]
    pub fn new(selected: Arc<Selected>, timeout: Duration, why: Option<String>) -> Self {
        Self {
            selected,
            timeout,
            why,
            found: Found {
                keeper: Arc::default(),
                look: keeper::look_again,
            },
        }
    }

    /// This link, its keeper looked for again by `look`.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn looking_by(mut self, look: LookAgain) -> Self {
        self.found.look = look;
        self
    }

    /// Its refusal: that Atlas cannot reach it now, and why when that is
    /// known.
    pub fn refused(&self) -> Error {
        self.selected.not_reached(self.why.as_deref())
    }

    /// The keeper a look found since this link was made, its requests
    /// answered within this link's deadline; none while none was found.
    fn kept(&self) -> Option<Keeper> {
        let found = self
            .found
            .keeper
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        found.map(|mut keeper| {
            keeper.timeout = self.timeout;
            keeper
        })
    }

    /// The VM's keeper, looked for again off the runtime as `patience` says
    /// when none was found yet. One found is kept by every copy of this
    /// link, so a client made while its keeper was down reaches it once it
    /// is up, and looks no more.
    ///
    /// # Errors
    ///
    /// Returns the link as the look found it, saying why, when it found no
    /// keeper; a desktop that is no VM is never looked for.
    pub(crate) async fn reached(&self, patience: Patience) -> std::result::Result<Keeper, Self> {
        if let Some(keeper) = self.kept() {
            return Ok(keeper);
        }
        let Chosen::Vm(config) = &self.selected.desktop else {
            return Err(self.clone());
        };
        let (selected, vm, timeout, look) = (
            self.selected.clone(),
            config.id.clone(),
            self.timeout,
            self.found.look,
        );
        let looked =
            tokio::task::spawn_blocking(move || look(&selected, &vm, timeout, patience)).await;
        match looked {
            Ok(Link::Keeper(keeper)) => {
                *self
                    .found
                    .keeper
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(keeper.clone());
                Ok(keeper)
            }
            Ok(Link::Unreachable(again)) => Err(Self {
                why: again.why,
                ..self.clone()
            }),
            Ok(Link::Unix(_) | Link::Session(_)) | Err(_) => Err(self.clone()),
        }
    }
}

impl Link {
    /// How long a request has to be answered.
    pub fn timeout(&self) -> Duration {
        match self {
            Self::Unix(transport) => transport.timeout,
            Self::Session(session) => session.timeout,
            Self::Keeper(keeper) => keeper.timeout,
            Self::Unreachable(unreachable) => unreachable.timeout,
        }
    }

    /// The same link, its requests answered within `timeout`.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        match &mut self {
            Self::Unix(transport) => transport.timeout = timeout,
            Self::Session(session) => session.timeout = timeout,
            Self::Keeper(keeper) => keeper.timeout = timeout,
            Self::Unreachable(unreachable) => unreachable.timeout = timeout,
        }
        self
    }

    /// The VM keeper this link reaches: its own, or the one a later look
    /// found for an unreachable VM; none for any other link.
    #[must_use]
    pub fn keeper(&self) -> Option<Keeper> {
        match self {
            Self::Keeper(keeper) => Some(keeper.clone()),
            Self::Unreachable(unreachable) => unreachable.kept(),
            Self::Unix(_) | Self::Session(_) => None,
        }
    }

    /// The helper login's socket, for what only it does.
    ///
    /// # Errors
    ///
    /// Refuses a machine desktop, which does not do it yet.
    pub fn socket(&self) -> Result<&Transport> {
        match self {
            Self::Unix(transport) => Ok(transport),
            Self::Session(session) => Err(Error::new(
                Code::Platform,
                format!(
                    "Desktop {} cannot do this yet.",
                    session.desktop.id().as_str()
                ),
            )),
            Self::Keeper(keeper) => Err(keeper.selected.unreachable()),
            Self::Unreachable(unreachable) => Err(unreachable.selected.unreachable()),
        }
    }

    /// The helper login's socket, for a test that moves it.
    ///
    /// # Panics
    ///
    /// On a machine desktop.
    #[cfg(any(test, feature = "test-support"))]
    pub fn socket_mut(&mut self) -> &mut Transport {
        match self {
            Self::Unix(transport) => transport,
            Self::Session(_) | Self::Keeper(_) | Self::Unreachable(_) => {
                panic!("a machine desktop has no socket")
            }
        }
    }

    /// A connection for a request of `kind`, its peer proved, and what
    /// cancels the request's work should it go unanswered.
    ///
    /// # Errors
    ///
    /// Returns the failure to connect or to prove the peer.
    async fn connect(&self, kind: LaneKind) -> Result<(Pending<Stream>, Unanswered)> {
        match self {
            Self::Unix(transport) => Ok((
                transport.connect().await?.map(Stream::Unix),
                Unanswered(None),
            )),
            Self::Session(session) => {
                // One deadline for the whole request, its dial and handshake
                // included.
                let deadline = Instant::now() + session.timeout;
                // Boxed: a handshake's future is large, and every request's
                // future would carry it inline even on the helper login's socket.
                let opened = timeout_at(deadline, Box::pin(session.desktop.open(kind)))
                    .await
                    .map_err(|elapsed| {
                        Error::new(
                            Code::Transport,
                            format!(
                                "Timed out reaching desktop {}",
                                session.desktop.id().as_str()
                            ),
                        )
                        .with_source(elapsed)
                    })??;
                let unanswered = Unanswered(Some((session.desktop.clone(), opened.lane)));
                let pending = Pending::over_authenticated(
                    Stream::Lane(Box::new(opened.stream)),
                    deadline.saturating_duration_since(Instant::now()),
                );
                Ok((pending, unanswered))
            }
            Self::Keeper(keeper) => Err(keeper.selected.unreachable()),
            Self::Unreachable(unreachable) => Err(unreachable.refused()),
        }
    }

    /// Send `request` on the lane its operation needs, judged from this
    /// very request: what comes back is its reply to read, and what cancels
    /// it should that reply never come.
    ///
    /// # Errors
    ///
    /// Returns the failure to connect, to prove the peer or to send, and
    /// refuses a change to a machine desktop before anything is opened: it
    /// does not keep the records changes need yet.
    pub async fn send(&self, request: &Value) -> Result<(Pending<Stream>, Unanswered)> {
        self.send_in(request, None).await
    }

    /// [`Link::send`], a VM's read carried only in the generation
    /// `generation` its command proved, when it names one.
    ///
    /// # Errors
    ///
    /// As [`Link::send`]; a VM's keeper refuses the read unread in another
    /// generation.
    pub(crate) async fn send_in(
        &self,
        request: &Value,
        generation: Option<u64>,
    ) -> Result<(Pending<Stream>, Unanswered)> {
        let kind = match self {
            Self::Unix(_) => LaneKind::Read,
            Self::Session(session) => lane_for(session, request)?,
            // Its keeper carries its cancel, and only the reads it serves.
            Self::Keeper(keeper) => {
                return Ok((
                    keeper.send_read(request, generation).await?,
                    Unanswered(None),
                ));
            }
            // A VM's keeper found since goes as its own does.
            Self::Unreachable(unreachable) => {
                let keeper = unreachable
                    .reached(Patience::Polled)
                    .await
                    .map_err(|again| again.refused())?;
                return Ok((
                    keeper.send_read(request, generation).await?,
                    Unanswered(None),
                ));
            }
        };
        let (pending, unanswered) = self.connect(kind).await?;
        Ok((pending.dispatch(request).await?, unanswered))
    }

    /// Send `request`, a picture or a file's read that sends a lot: to the
    /// helper login's socket as any request goes, or through a VM's keeper
    /// on a picture lane of the generation `generation` its command proved.
    /// What comes back is the reply as its desktop sent it.
    ///
    /// # Errors
    ///
    /// Refuses a machine desktop reached any other way, and a VM's request
    /// its keeper does not carry, before anything is said; fails when the
    /// desktop cannot be reached or told.
    pub(crate) async fn send_bulk(
        &self,
        request: &Value,
        generation: u64,
    ) -> Result<Pending<Stream>> {
        match self {
            Self::Unix(transport) => {
                transport
                    .connect()
                    .await?
                    .map(Stream::Unix)
                    .dispatch(request)
                    .await
            }
            Self::Keeper(keeper) => keeper.send_bulk(request, generation).await,
            Self::Session(session) => Err(Error::new(
                Code::Platform,
                format!(
                    "Desktop {} cannot do this yet.",
                    session.desktop.id().as_str()
                ),
            )),
            Self::Unreachable(unreachable) => {
                unreachable
                    .reached(Patience::Polled)
                    .await
                    .map_err(|again| again.refused())?
                    .send_bulk(request, generation)
                    .await
            }
        }
    }

    /// A connection to a VM desktop's keeper for `request`, the change
    /// `route` names, in the generation `generation` its command proved,
    /// made and trusted within this link's deadline, and what is to be said
    /// on it: nothing is sent yet. A keeper cancels a change whose client
    /// goes before its final reply, so nothing is left to cancel here.
    ///
    /// # Errors
    ///
    /// Refuses every other link, and a read on an input lane the keeper
    /// does not carry in the one wording; fails when the keeper cannot be
    /// reached in time or trusted. Nothing was sent whichever.
    pub(crate) async fn connect_change(
        &self,
        route: &Route,
        request: &Value,
        generation: u64,
    ) -> Result<(Pending<Stream>, Value)> {
        match self {
            Self::Keeper(keeper) => {
                let asked = keeper.change(route, request, generation)?;
                Ok((keeper.connected().await?, asked))
            }
            Self::Unix(_) | Self::Session(_) => Err(Error::new(
                Code::Platform,
                "Only a VM desktop takes its changes through its keeper.",
            )),
            Self::Unreachable(unreachable) => {
                let keeper = unreachable
                    .reached(Patience::Polled)
                    .await
                    .map_err(|again| again.refused())?;
                let asked = keeper.change(route, request, generation)?;
                Ok((keeper.connected().await?, asked))
            }
        }
    }

    /// Exchange one request with the desktop within this link's deadline.
    ///
    /// # Errors
    ///
    /// Returns connection, framing, timeout or reply failures. A failure
    /// after dispatch can be uncertain, and is never safe to replay.
    pub async fn call(&self, request: &Value) -> Result<Value> {
        self.call_in(request, None).await
    }

    /// [`Link::call`], a VM's read carried only in the generation
    /// `generation` its command proved, when it names one.
    ///
    /// # Errors
    ///
    /// As [`Link::call`].
    pub(crate) async fn call_in(&self, request: &Value, generation: Option<u64>) -> Result<Value> {
        let (sent, unanswered) = self.send_in(request, generation).await?;
        let reply = sent.finish().await?;
        unanswered.answered();
        // A VM's guest says its words of itself: said of the VM as they
        // come in.
        Ok(match self {
            Self::Keeper(keeper) => {
                crate::vm::guest_words::reply_said_of(reply, &keeper.selected.name)
            }
            Self::Unreachable(unreachable) => {
                crate::vm::guest_words::reply_said_of(reply, &unreachable.selected.name)
            }
            Self::Unix(_) | Self::Session(_) => reply,
        })
    }
}

/// The lane `request` goes on to `session`'s desktop, judged by its
/// operation as the desktop judges it: a read on a lane that reads.
fn lane_for(session: &Session, request: &Value) -> Result<LaneKind> {
    let line = serde_json::to_vec(request)?;
    let asked = protocol::parse(&line).map_err(|refusal| refusal_of(&refusal))?;
    match asked.request.policy().phase {
        ConnectionPhase::Read(_) => Ok(LaneKind::Read),
        ConnectionPhase::Mutation(operation) => Err(Error::new(
            Code::Platform,
            format!(
                "Desktop {} cannot do {operation} yet.",
                session.desktop.id().as_str()
            ),
        )),
        ConnectionPhase::Refusal => Err(Error::new(
            Code::BadRequest,
            "The request cannot be sent to a desktop.",
        )),
    }
}

/// Which lane of a VM desktop's session a request goes on: a change of the
/// guest's daemon, a stage of a file or folder into it, or its input
/// service's own lane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// A change the guest's daemon carries out, named by its token.
    Change(Token),
    /// A stage, named by its token, whose bytes follow its request once
    /// the guest says it is ready for them.
    Stage(Token),
    /// The guest's input service: a change to what it holds or does, named
    /// by its token, or a read, which names none.
    Input(Option<Token>),
    /// The person's own control of the guest's input service: a change to
    /// it, named by its token, carried only with the keeper's capability
    /// for the person.
    Person(Token, Capability),
}

/// The keeper's capability for what only the person does, as their own
/// surface reads it: never printed.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Capability(String);

impl Capability {
    pub(crate) fn new(capability: &str) -> Self {
        Self(capability.to_owned())
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Capability {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Capability(..)")
    }
}

/// A request whose final reply has not come. Dropped so, its lane's work
/// is cancelled over control: the lane's connection closing says nothing
/// to the desktop's work. The helper login's socket needs none, as its
/// daemon ends a request whose connection goes.
#[derive(Debug)]
#[must_use = "dropping it cancels the request"]
pub struct Unanswered(Option<(Arc<Desktop>, LaneId)>);

impl Unanswered {
    /// A request with nothing to cancel here: the VM's keeper it went
    /// through cancels it on the guest should its client go first.
    pub(crate) fn none() -> Self {
        Self(None)
    }

    /// The final reply came: nothing to cancel.
    pub fn answered(mut self) {
        self.0 = None;
    }
}

impl Drop for Unanswered {
    fn drop(&mut self) {
        if let Some((desktop, lane)) = self.0.take() {
            desktop.cancel(lane);
        }
    }
}

/// A connection to a desktop's command service.
#[derive(Debug)]
pub enum Stream {
    Unix(UnixStream),
    Lane(Box<Secure<Raw>>),
    /// A VM's session keeper, trusted on this very connection.
    Keeper(UnixStream),
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Unix(stream) | Self::Keeper(stream) => {
                Pin::new(stream).poll_read(context, buffer)
            }
            Self::Lane(lane) => Pin::new(lane.as_mut()).poll_read(context, buffer),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Unix(stream) | Self::Keeper(stream) => {
                Pin::new(stream).poll_write(context, bytes)
            }
            Self::Lane(lane) => Pin::new(lane.as_mut()).poll_write(context, bytes),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Unix(stream) | Self::Keeper(stream) => Pin::new(stream).poll_flush(context),
            Self::Lane(lane) => Pin::new(lane.as_mut()).poll_flush(context),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Unix(stream) | Self::Keeper(stream) => Pin::new(stream).poll_shutdown(context),
            Self::Lane(lane) => Pin::new(lane.as_mut()).poll_shutdown(context),
        }
    }
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
