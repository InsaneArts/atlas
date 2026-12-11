//! One app's view for a program that draws the picture itself, such as a
//! native pane: pictures on standard output, input on standard input. It
//! uses the same frame keys, leases and recovery as the terminal viewer.
//!
//! Output is a series of messages: a 4-byte big-endian length, that many
//! bytes of a JSON header, then the header's `bytes` of payload.
//!
//! - `{"type":"frame","width":W,"height":H,"bytes":N}`: packed RGB, N = W × H × 3.
//! - `{"type":"state","controlling":bool,"message":"…","bytes":0}`.
//!
//! Input is one JSON object a line. Positions are fractions of the picture,
//! from its top left:
//!
//! - `{"pointer":{"x":0.5,"y":0.5,"phase":"down","button":"left","modifiers":[]}}`,
//!   with `phase` one of down, up or move.
//! - `{"move":{"x":0.5,"y":0.5}}` and `{"scroll":{"x":0.5,"y":0.5,"dx":0,"dy":1}}`.
//! - `{"key":"cmd+k"}` and `{"text":"hello"}`.
//! - `{"focus":false}` gives control back; `{"give":true}` too; `{"quit":true}` ends.
//!
//! A press, a key or text while the person holds no control takes it, as a
//! click on a Mac window makes it the one that gets input. That input and
//! what follows wait for control, then go to the app in order.
//!
//! With input only (`--input-only`), no frames are sent, and positions are
//! points of the helper's screen from its top left, for a program that shows
//! the window another way. Atlas still reads small pictures of its own: the
//! newest names the helper session the input is checked against.
use super::{Command, ControlPhase, State, viewport::Projection};
use atlas_core::error::{Code, Error, Result};
use nix::poll::{PollFd, PollFlags, poll};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    os::fd::AsFd,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, watch};

/// How long input waits for control after a press asked for it.
const TAKING: Duration = Duration::from_secs(3);
/// How much input may wait for control.
const WAITING: usize = 64;

/// The picture the drawing program has, which its positions are fractions of.
#[derive(Clone)]
struct Shown {
    key: String,
    projection: Projection,
    display: (f64, f64),
    /// Positions are display points, not fractions of a picture sent.
    points: bool,
}

impl Shown {
    /// A fraction of the picture, or a display point with input only, as
    /// helper display points.
    fn point(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        if self.points {
            let inside = |value: f64, size: f64| (0.0..=size).contains(&value);
            return (inside(x, self.display.0) && inside(y, self.display.1)).then_some((x, y));
        }
        let inside = |value: f64| (0.0..=1.0).contains(&value);
        if !inside(x) || !inside(y) {
            return None;
        }
        let projection = self.projection;
        let axis = |fraction: f64, origin: u32, size: u32, source: u32, display: f64| {
            (f64::from(origin) + fraction * f64::from(size)) / f64::from(source) * display
        };
        Some((
            axis(
                x,
                projection.origin.0,
                projection.size.0,
                projection.source.0,
                self.display.0,
            ),
            axis(
                y,
                projection.origin.1,
                projection.size.1,
                projection.source.1,
                self.display.1,
            ),
        ))
    }
}

pub(super) fn run(
    mut state: watch::Receiver<State>,
    commands: mpsc::Sender<Command>,
    stop: Arc<AtomicBool>,
    read_only: bool,
    budget: Arc<AtomicU64>,
    input_only: bool,
) -> Result<()> {
    let shown = Mutex::new(None::<Shown>);
    std::thread::scope(|scope| {
        let input_state = state.clone();
        let (stopped, shown) = (stop.as_ref(), &shown);
        let reader = scope.spawn(move || {
            let result = read(input_state, &commands, stopped, shown, read_only);
            stopped.store(true, Ordering::Release);
            result
        });
        let written = write(&mut state, stopped, shown, &budget, input_only);
        stopped.store(true, Ordering::Release);
        let read = reader
            .join()
            .map_err(|_| Error::new(Code::Io, "The input reader stopped"))?;
        written.and(read)
    })
}

/// Sends each new picture, cropped to the app's window, and each change of
/// control. With input only, a new picture is kept for the input, not sent.
fn write(
    state: &mut watch::Receiver<State>,
    stop: &AtomicBool,
    shown: &Mutex<Option<Shown>>,
    budget: &AtomicU64,
    input_only: bool,
) -> Result<()> {
    let mut out = io::stdout().lock();
    let mut last_frame = None;
    let mut last_state = None;
    while !stop.load(Ordering::Acquire) {
        let snapshot = state.borrow_and_update().clone();
        let control = (snapshot.controlling, snapshot.message.clone());
        if last_state.as_ref() != Some(&control) {
            let header =
                json!({"type":"state","controlling":control.0,"message":control.1,"bytes":0});
            send(&mut out, &header, &[])?;
            last_state = Some(control);
        }
        if input_only {
            if let Some(frame) = &snapshot.frame
                && !last_frame
                    .as_ref()
                    .is_some_and(|last| Arc::ptr_eq(last, frame))
            {
                *shown
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Shown {
                    key: frame.key.clone(),
                    projection: snapshot.view.projection(frame.pixels),
                    display: frame.display,
                    points: true,
                });
                last_frame = Some(frame.clone());
            }
        }
        // Only the app's window is sent, never the whole screen around it.
        else if snapshot.view.is_app()
            && let Some(frame) = &snapshot.frame
            && let Some(rgb) = &frame.rgb
            && !last_frame
                .as_ref()
                .is_some_and(|last| Arc::ptr_eq(last, frame))
        {
            let started = Instant::now();
            let projection = snapshot.view.projection(frame.pixels);
            let cropped;
            let pixels: &[u8] = if projection.is_full() {
                rgb.as_slice()
            } else {
                cropped = projection.crop_rgb(rgb)?;
                cropped.as_slice()
            };
            let header = json!({
                "type": "frame",
                "width": projection.size.0,
                "height": projection.size.1,
                "bytes": pixels.len(),
            });
            send(&mut out, &header, pixels)?;
            *shown
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Shown {
                key: frame.key.clone(),
                projection,
                display: frame.display,
                points: false,
            });
            budget.store(started.elapsed().as_millis() as u64, Ordering::Relaxed);
            last_frame = Some(frame.clone());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

fn send(out: &mut impl Write, header: &Value, payload: &[u8]) -> Result<()> {
    let header = serde_json::to_vec(header)
        .map_err(|error| Error::new(Code::Io, format!("A picture header: {error}")))?;
    let length = u32::try_from(header.len())
        .map_err(|_| Error::new(Code::Io, "A picture header is too long"))?;
    // A closed output means the drawing program ended: stop quietly.
    let written = out
        .write_all(&length.to_be_bytes())
        .and_then(|()| out.write_all(&header))
        .and_then(|()| out.write_all(payload))
        .and_then(|()| out.flush());
    written.map_err(|error| Error::new(Code::Io, format!("The pane stopped reading: {error}")))
}

/// Turns input lines into commands, holding input back while control is taken.
fn read(
    state: watch::Receiver<State>,
    commands: &mpsc::Sender<Command>,
    stop: &AtomicBool,
    shown: &Mutex<Option<Shown>>,
    read_only: bool,
) -> Result<()> {
    let stdin = io::stdin();
    let mut input = stdin.lock();
    // Bytes read but not yet a whole line. Reads are larger than stdin's
    // own buffer, so it never holds a line back from poll.
    let mut pending = Vec::new();
    let mut chunk = vec![0_u8; 64 * 1024];
    let mut waiting: Vec<Value> = Vec::new();
    let mut asked = None::<Instant>;
    while !stop.load(Ordering::Acquire) {
        let (controlling, phase) = {
            let state = state.borrow();
            (state.controlling, state.phase)
        };
        let current = shown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        // Held input goes once control is held, or is dropped when taking failed.
        if let Some(at) = asked {
            if controlling && let Some(current) = &current {
                for action in waiting.drain(..) {
                    forward(commands, current, action)?;
                }
                asked = None;
            } else if at.elapsed() > TAKING
                || (phase == ControlPhase::Watching && at.elapsed() > Duration::from_millis(500))
            {
                waiting.clear();
                asked = None;
            }
        }
        let Some(end) = pending.iter().position(|byte| *byte == b'\n') else {
            let mut fd = [PollFd::new(stdin.as_fd(), PollFlags::POLLIN)];
            poll(&mut fd, 20u16).map_err(io::Error::other)?;
            if fd[0]
                .revents()
                .is_some_and(|flags| flags.intersects(PollFlags::POLLIN | PollFlags::POLLHUP))
            {
                let count = input.read(&mut chunk)?;
                if count == 0 {
                    // The drawing program closed its end: it is gone.
                    let _ = commands.try_send(Command::Quit);
                    return Ok(());
                }
                pending.extend_from_slice(&chunk[..count]);
            }
            continue;
        };
        let line: Vec<u8> = pending.drain(..=end).collect();
        let Ok(message) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        if message["quit"] == true {
            let _ = commands.try_send(Command::Quit);
            return Ok(());
        }
        if message["give"] == true || message["focus"] == false {
            waiting.clear();
            asked = None;
            send_command(
                commands,
                Command::Suspend("Control given back: you left the pane."),
            )?;
            continue;
        }
        let Some(current) = current else { continue };
        let Some(action) = action(&message, &current) else {
            continue;
        };
        if read_only {
            continue;
        }
        if controlling {
            forward(commands, &current, action)?;
        } else if asked.is_some() {
            if waiting.len() < WAITING {
                waiting.push(action);
            }
        } else if takes_control(&action) {
            send_command(
                commands,
                Command::TakeView(current.key.clone(), current.projection.generation),
            )?;
            waiting.push(action);
            asked = Some(Instant::now());
        }
    }
    Ok(())
}

/// Whether `action` is one the person means for the app: a press, a key or
/// text. Hovering and scrolling over the picture take nothing.
fn takes_control(action: &Value) -> bool {
    (action["type"] == "pointer" && action["phase"] == "down")
        || action["type"] == "key"
        || action["type"] == "type"
}

/// The Atlas action a line asks for, with its position in display points.
fn action(message: &Value, shown: &Shown) -> Option<Value> {
    let at = |value: &Value| shown.point(value["x"].as_f64()?, value["y"].as_f64()?);
    if let Some(pointer) = message.get("pointer") {
        let (x, y) = at(pointer)?;
        let phase = pointer["phase"].as_str()?;
        if !["down", "up", "move"].contains(&phase) {
            return None;
        }
        return Some(json!({
            "type": "pointer",
            "x": x,
            "y": y,
            "button": pointer["button"].as_str().unwrap_or("left"),
            "modifiers": pointer.get("modifiers").cloned().unwrap_or_else(|| json!([])),
            "phase": phase,
        }));
    }
    if let Some(motion) = message.get("move") {
        let (x, y) = at(motion)?;
        return Some(json!({"type": "move", "x": x, "y": y}));
    }
    if let Some(scroll) = message.get("scroll") {
        let (x, y) = at(scroll)?;
        let delta = |name: &str| scroll[name].as_i64().unwrap_or(0).clamp(-20, 20);
        return Some(
            json!({"type": "scroll", "x": x, "y": y, "dx": delta("dx"), "dy": delta("dy")}),
        );
    }
    if let Some(key) = message["key"].as_str() {
        return Some(json!({"type": "key", "key": key}));
    }
    if let Some(text) = message["text"].as_str().filter(|text| !text.is_empty()) {
        return Some(json!({"type": "type", "text": text}));
    }
    None
}

fn forward(commands: &mpsc::Sender<Command>, shown: &Shown, action: Value) -> Result<()> {
    send_command(
        commands,
        Command::InputView {
            frame: shown.key.clone(),
            action,
            generation: shown.projection.generation,
        },
    )
}

/// Overflow ends the view: a dropped release must not leave a button held.
fn send_command(commands: &mpsc::Sender<Command>, command: Command) -> Result<()> {
    commands
        .try_send(command)
        .map_err(|_| Error::new(Code::Io, "Input arrived faster than the helper took it"))
}

#[cfg(test)]
#[path = "pipe_tests.rs"]
mod tests;
