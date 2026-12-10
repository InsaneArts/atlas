//! The broker's one source of pictures. Only it reads the helper's live
//! stream, one acquisition at a time, on demand, keeping just the latest
//! picture; observers that stop waiting never cancel an acquisition half
//! way, and a source left without demand gives the helper's stream back.
//! A screen that stays still is read less often, until it changes or input
//! is sent; every picture is still read anew and timed when it was read.
//! A VM's picture that ended is opened again only after a pause that grows
//! with each try, so a lane its keeper keeps withholding is not asked for
//! again and again; meanwhile it stays withheld for the same reason.
use atlas_client::client::{Client, live::LiveStream};
use atlas_control::Visible;
use atlas_core::{
    desktop::Kind,
    error::{Code, Error, Holder},
    frame_pipe::{
        budget::Budget,
        diagnostics::{Reason, Ring},
        model::{Measure, Positive, Source},
        pixels::FramePixels,
    },
    protocol::CaptureBackend,
    session::Epoch,
};
use std::{
    future::Future,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{Notify, watch};

/// How long a source may go without demand before it gives the stream back.
pub(crate) const IDLE: Duration = Duration::from_secs(2);
/// The shortest time between two acquisitions: 30 a second at most.
const CADENCE: Duration = Duration::from_millis(33);
/// The time between acquisitions while the screen stays still. Every picture
/// is copied and sent whole, so reading a still screen less often saves the
/// helper and the broker CPU.
const STILL_CADENCE: Duration = Duration::from_millis(250);
/// How many pictures in a row must match the one before for the screen to
/// count as still.
const STILL_AFTER: u32 = 10;
/// How long a VM's picture waits before it is opened again once it ended,
/// at first and at most: each try that ends too doubles it.
const REOPEN_FIRST: Duration = Duration::from_millis(250);
const REOPEN_LONGEST: Duration = Duration::from_secs(4);

/// One verified picture of the helper, shared by every observer it serves.
pub(crate) struct Picture {
    pub(crate) pixels: FramePixels,
    pub(crate) sequence: Positive,
    /// When its acquisition passed the readiness checkpoint.
    pub(crate) at: Instant,
    pub(crate) display: [Measure; 3],
    pub(crate) backend: Source,
    /// The helper session both its proofs named.
    pub(crate) epoch: Epoch,
    /// The screen's privacy generation through the whole acquisition, or
    /// None when it was hidden or a sign-in began or ended meanwhile: such
    /// a picture is shown to the app alone.
    pub(crate) visible: Option<Visible>,
}

impl Picture {
    /// Whether `other` shows exactly what this one does, in the same session.
    fn same_as(&self, other: &Self) -> bool {
        self.epoch == other.epoch
            && self.display == other.display
            && self.pixels.width() == other.pixels.width()
            && self.pixels.height() == other.pixels.height()
            && self.pixels.as_slice() == other.pixels.as_slice()
    }
}

/// How long the screen has looked the same, by the source's own pictures.
#[derive(Default)]
struct Stillness {
    /// The newest picture, also held by the latest answer. It is let go
    /// once that answer is a failure or the stream was given back.
    last: Option<Arc<Picture>>,
    /// How many pictures in a row matched the one before.
    repeats: u32,
}

impl Stillness {
    /// Note `picture`, the newest.
    fn saw(&mut self, picture: &Arc<Picture>) {
        let same = self.last.as_ref().is_some_and(|last| last.same_as(picture));
        self.repeats = if same {
            self.repeats.saturating_add(1)
        } else {
            0
        };
        self.last = Some(picture.clone());
    }

    /// Input was sent: the screen may change at any moment.
    fn stirred(&mut self) {
        self.repeats = 0;
    }

    /// The time from one acquisition's start to the next one's.
    fn cadence(&self) -> Duration {
        if self.repeats >= STILL_AFTER {
            STILL_CADENCE
        } else {
            CADENCE
        }
    }
}

/// What reads pictures for the source.
pub(crate) trait Acquire: Send + 'static {
    /// The next verified picture, its pixels reserved from `budget`.
    fn acquire(&mut self, budget: &Budget) -> impl Future<Output = Result<Picture, Reason>> + Send;

    /// Give the helper's stream back, once it confirms it drained.
    fn stop(&mut self) -> impl Future<Output = Result<(), Reason>> + Send;

    /// Read later pictures at most `longest` pixels on their longest side.
    fn resize(&mut self, longest: u32) -> impl Future<Output = Result<(), Reason>> + Send {
        let _ = longest;
        async { Ok(()) }
    }
}

/// What the source last made of a demand.
#[derive(Clone)]
pub(crate) enum Latest {
    Nothing,
    Picture(Arc<Picture>),
    Failed(Reason),
    /// The stream was given back for want of demand.
    Idle,
}

/// The latest outcome, with the demand it answers: every demand up to it
/// was made before the acquisition that made it began.
#[derive(Clone)]
pub(crate) struct Answer {
    pub(crate) demand: u64,
    pub(crate) latest: Latest,
}

/// The broker's handle on its source.
pub(crate) struct Handle {
    demand: watch::Sender<u64>,
    longest: watch::Sender<u32>,
    pub(crate) answers: watch::Receiver<Answer>,
    task: tokio::task::JoinHandle<()>,
}

impl Handle {
    /// Read pictures at most `longest` pixels on their longest side from
    /// the next acquisition on, never fewer than the source started with.
    pub(crate) fn set_longest(&self, longest: u32) {
        self.longest.send_if_modified(|current| {
            let changed = *current != longest;
            *current = longest;
            changed
        });
    }

    /// Ask for a picture whose acquisition begins from now on; the answer
    /// to it carries this demand or a later one.
    pub(crate) fn want(&self) -> u64 {
        let mut wanted = 0;
        self.demand.send_modify(|demand| {
            *demand += 1;
            wanted = *demand;
        });
        wanted
    }

    /// End the source, giving the stream back first.
    pub(crate) async fn close(self) {
        drop(self.demand);
        let _ = self.task.await;
    }
}

/// The screen's privacy generation now, or None while it is hidden.
pub(crate) type Visibility = Arc<dyn Fn() -> Option<Visible> + Send + Sync>;

/// Start the source over `acquire`, charging its pictures to `budget` and
/// marking each with the privacy generation `visible` held through its
/// acquisition. A notice on `input` says input was just sent to the helper,
/// which ends a still screen's slower cadence at once.
pub(crate) fn spawn(
    mut acquire: impl Acquire,
    budget: Budget,
    input: Arc<Notify>,
    visible: Visibility,
) -> Handle {
    let (demand, mut wanted) = watch::channel(0_u64);
    let (longest, mut sizes) = watch::channel(0_u32);
    let (answer, answers) = watch::channel(Answer {
        demand: 0,
        latest: Latest::Nothing,
    });
    let task = tokio::spawn(async move {
        let mut answered = 0;
        let mut active = false;
        let mut still = Stillness::default();
        loop {
            let asked = *wanted.borrow_and_update();
            if asked > answered {
                let began = tokio::time::Instant::now();
                let before = visible();
                // A new size takes effect between acquisitions, never in one.
                let resized = match sizes.has_changed() {
                    Ok(true) => {
                        let size = *sizes.borrow_and_update();
                        acquire.resize(size).await
                    }
                    _ => Ok(()),
                };
                let read = match resized {
                    Ok(()) => read(&mut acquire, &budget).await,
                    Err(reason) => Err(reason),
                };
                let latest = match read {
                    Ok(mut picture) => {
                        picture.visible = before.filter(|before| visible() == Some(*before));
                        let picture = Arc::new(picture);
                        still.saw(&picture);
                        Latest::Picture(picture)
                    }
                    Err(reason) => {
                        still = Stillness::default();
                        Latest::Failed(reason)
                    }
                };
                active = true;
                answered = asked;
                answer.send_replace(Answer {
                    demand: asked,
                    latest,
                });
                // Waiting only puts off the next acquisition, which still
                // begins after the demand it answers: no picture is kept
                // longer or offered again.
                tokio::select! {
                    () = tokio::time::sleep_until(began + still.cadence()) => {}
                    () = input.notified() => {
                        still.stirred();
                        tokio::time::sleep_until(began + CADENCE).await;
                    }
                }
                continue;
            }
            tokio::select! {
                changed = wanted.changed() => if changed.is_err() { break },
                () = tokio::time::sleep(IDLE), if active => {
                    active = false;
                    still = Stillness::default();
                    let latest = match acquire.stop().await {
                        Ok(()) => Latest::Idle,
                        Err(reason) => Latest::Failed(reason),
                    };
                    answer.send_replace(Answer { demand: answered, latest });
                }
            }
        }
        let _ = acquire.stop().await;
    });
    Handle {
        demand,
        longest,
        answers,
        task,
    }
}

/// The next picture from `acquire`. One that came too late is read again,
/// once and at once: the helper was slow for a moment, as when WindowServer
/// stalls, and its stream is still at a frame boundary. Reported as a
/// failure, it would end every observer's credits and, with no demand left,
/// the helper's stream; the new reading still begins after the demand it
/// answers.
async fn read(acquire: &mut impl Acquire, budget: &Budget) -> Result<Picture, Reason> {
    match acquire.acquire(budget).await {
        Err(Reason::SourceStale) => acquire.acquire(budget).await,
        read => read,
    }
}

/// The desktop's live stream as a source.
pub(crate) struct Live {
    client: Arc<Client>,
    longest: u32,
    /// The size the source started with, which a resize never goes below.
    base: u32,
    backend: CaptureBackend,
    /// The open stream and the backend it was opened with.
    stream: Option<(LiveStream, CaptureBackend)>,
    ring: Ring,
    sequence: u64,
    /// When a VM's picture that ended may be opened again, and why it
    /// ended; none while one is open or none ended since the last picture.
    reopen: Option<Reopen>,
}

/// A VM's picture that ended: when it may be opened again, how long it
/// waited this time, and why it ended.
#[derive(Clone, Copy, Debug)]
struct Reopen {
    at: tokio::time::Instant,
    waited: Duration,
    reason: Reason,
}

impl Reopen {
    /// The pause after one that waited `before`, for `reason`.
    fn after(before: Option<Self>, reason: Reason) -> Self {
        let waited = before.map_or(REOPEN_FIRST, |before| {
            (before.waited * 2).min(REOPEN_LONGEST)
        });
        Self {
            at: tokio::time::Instant::now() + waited,
            waited,
            reason,
        }
    }
}

/// Why a VM's picture was withheld, as observers are told: its window took
/// the person's input, so its keeper's fence moved; Atlas VM's run or the
/// session's generation moved since it was proved; or the person's
/// maintenance holds its pictures. None for any other failure.
fn withheld(error: &Error) -> Option<Reason> {
    match error.code {
        Code::OnConsole => Some(Reason::Hidden),
        Code::SessionChanged => Some(Reason::EpochChanged),
        Code::Busy if error.holder == Some(Holder::Person) => Some(Reason::Paused),
        _ => None,
    }
}

/// Why a reading failed, and, when the first picture of a stream opened for
/// it failed and that stream was then stopped and confirmed, the error code
/// behind it: only then may another backend take its place.
struct Failure {
    reason: Reason,
    first_picture: Option<Code>,
}

impl From<Reason> for Failure {
    fn from(reason: Reason) -> Self {
        Self {
            reason,
            first_picture: None,
        }
    }
}

impl Live {
    pub(crate) fn new(client: Arc<Client>, longest: u32, backend: CaptureBackend) -> Self {
        Self {
            client,
            longest,
            base: longest,
            backend,
            stream: None,
            ring: Ring::default(),
            sequence: 0,
            reopen: None,
        }
    }

    /// Whether the source reads a VM, whose pictures that end are opened
    /// again only after a pause.
    fn on_vm(&self) -> bool {
        matches!(self.client.desktop().kind(), Kind::Vm(_))
    }

    /// Why `error` withheld a VM's picture, and `then`, what the stop that
    /// followed it was answered: paused whenever the person's maintenance
    /// is why, as either says or the VM's record does, however else its
    /// keeper ended the picture (as its window opening for maintenance);
    /// else why `error` says. None for Second Login's, and for any other
    /// failure.
    fn withheld(&self, error: &Error, then: Option<&Error>) -> Option<Reason> {
        if !self.on_vm() {
            return None;
        }
        let paused = |said: &Error| withheld(said) == Some(Reason::Paused);
        let maintained = paused(error)
            || then.is_some_and(paused)
            || self.client.maintenance_held().as_ref().is_some_and(paused);
        if maintained {
            return Some(Reason::Paused);
        }
        withheld(error)
    }

    /// Why `error` ended a picture: a VM's withheld one by why, anything
    /// else by its code, or `fallback` when that says more.
    fn reason(&self, error: &Error, fallback: Option<Reason>) -> Reason {
        self.withheld(error, None)
            .or(fallback)
            .unwrap_or(Reason::of(error.code))
    }

    /// Note that a VM's picture ended for `reason`: it is opened again only
    /// after a longer pause than the last.
    fn ended(&mut self, reason: Reason) {
        if self.on_vm() {
            self.reopen = Some(Reopen::after(self.reopen, reason));
        }
    }

    /// Give the open stream's source back, if one is open; else why it was
    /// not confirmed, in its own words.
    async fn give_back(&mut self) -> Result<(), Error> {
        match self.stream.take() {
            Some((mut stream, _)) => stream.stop(&self.client).await,
            None => Ok(()),
        }
    }

    /// The next picture of the open stream, opening one with `backend`
    /// first when none is open. A VM's picture that ended is not asked for
    /// again until its pause is over: until then it fails as it ended.
    async fn read(&mut self, backend: CaptureBackend, budget: &Budget) -> Result<Picture, Failure> {
        let opening = self.stream.is_none();
        if opening
            && let Some(reopen) = self.reopen
            && tokio::time::Instant::now() < reopen.at
        {
            return Err(reopen.reason.into());
        }
        let (stream, backend) = match &mut self.stream {
            Some(open) => open,
            None => {
                let opened = match LiveStream::connect(&self.client, self.longest, backend).await {
                    Ok(Some(opened)) => opened,
                    Ok(None) => {
                        self.ended(Reason::SourceStartFailed);
                        return Err(Reason::SourceStartFailed.into());
                    }
                    Err(error) => {
                        let reason = self.reason(&error, None);
                        self.ended(reason);
                        return Err(reason.into());
                    }
                };
                self.stream.insert((opened, backend))
            }
        };
        let backend = *backend;
        match stream
            .next_reserved(&self.client, &mut self.ring, budget)
            .await
        {
            Ok(frame) => {
                self.reopen = None;
                self.sequence += 1;
                let display = &frame.epoch.display;
                let measure = |value: f64| Measure::new(value).ok_or(Reason::WrongGeometry);
                Ok(Picture {
                    pixels: frame.rgb,
                    sequence: Positive::new(self.sequence).ok_or(Reason::Oversized)?,
                    at: frame.at,
                    display: [
                        measure(display.width)?,
                        measure(display.height)?,
                        measure(display.scale)?,
                    ],
                    backend: match backend {
                        CaptureBackend::CoreGraphics => Source::Cg,
                        CaptureBackend::ScreenCaptureKit => Source::Sck,
                    },
                    epoch: frame.epoch,
                    // The source marks it once read.
                    visible: None,
                })
            }
            Err(error) => {
                let recorded = self.ring.last().map(|record| record.reason);
                // Only a stream left at a frame boundary is read again.
                if stream.can_retry(&error) {
                    return Err(self.reason(&error, recorded).into());
                }
                let given_back = self.give_back().await;
                let reason = match &given_back {
                    // A withheld picture's lane was ended by its keeper,
                    // and the guest gives its source back as its lane
                    // ends: why it was withheld is what is said.
                    Err(unconfirmed) => self
                        .withheld(&error, Some(unconfirmed))
                        .unwrap_or(Reason::DrainUnconfirmed),
                    Ok(()) => self.reason(&error, recorded),
                };
                self.ended(reason);
                if given_back.is_err() {
                    return Err(reason.into());
                }
                Err(Failure {
                    reason,
                    first_picture: opening.then_some(error.code),
                })
            }
        }
    }
}

/// Whether a stream opened with `backend` whose first picture failed with
/// `first_picture`, and was then stopped and confirmed, gives way to a
/// CoreGraphics stream for the same reading: the helper could not capture
/// its display through ScreenCaptureKit, as when its daemon has no mode for
/// that display. A changed session, missing consent or a busy helper refuse
/// either way, as does a stream that failed to open or was not confirmed
/// stopped.
fn falls_back(backend: CaptureBackend, first_picture: Option<Code>) -> bool {
    backend == CaptureBackend::ScreenCaptureKit && first_picture == Some(Code::Capture)
}

impl Acquire for Live {
    async fn acquire(&mut self, budget: &Budget) -> Result<Picture, Reason> {
        match self.read(self.backend, budget).await {
            Err(failure) if falls_back(self.backend, failure.first_picture) => self
                .read(CaptureBackend::CoreGraphics, budget)
                .await
                .map_err(|failure| failure.reason),
            read => read.map_err(|failure| failure.reason),
        }
    }

    async fn stop(&mut self) -> Result<(), Reason> {
        self.give_back().await.map_err(|_| Reason::DrainUnconfirmed)
    }

    /// An open stream keeps its size, so a new size closes it; the next
    /// reading opens one at that size.
    async fn resize(&mut self, longest: u32) -> Result<(), Reason> {
        let longest = longest.min(4096).max(self.base);
        if longest == self.longest {
            return Ok(());
        }
        self.stop().await?;
        self.longest = longest;
        Ok(())
    }
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
