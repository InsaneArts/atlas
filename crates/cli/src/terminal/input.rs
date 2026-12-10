//! Translate only terminal events the person supplies; nothing reads remote commands.
use super::Command;
use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use serde_json::{Value, json};
use std::io::{self, Write};

/// Ask whether the terminal can report the pointer in pixels (mode 1016).
pub(super) fn pixels_query(out: &mut io::Stdout) -> io::Result<()> {
    out.write_all(b"\x1b[?1016$p")
}

/// The terminal knows mode 1016 when it answers that the mode is set or reset.
pub(super) fn pixels_supported(reply: &[u8]) -> bool {
    [b"\x1b[?1016;1$y".as_slice(), b"\x1b[?1016;2$y".as_slice()]
        .iter()
        .any(|answer| reply.windows(answer.len()).any(|part| part == *answer))
}

/// Where a pointer report falls, in cells that may be fractional, and the
/// whole cell it is in for the footer. With mode 1016 a report is in
/// pixels; `cell` is one cell's size in pixels then.
pub(super) fn located(event: MouseEvent, cell: Option<(f64, f64)>) -> ((f64, f64), MouseEvent) {
    let Some((width, height)) = cell else {
        let at = (f64::from(event.column) + 0.5, f64::from(event.row) + 0.5);
        return (at, event);
    };
    // A pixel at the edge is 0, which crossterm's taking one from wraps around.
    let pixel = |value: u16| {
        if value == u16::MAX {
            0.0
        } else {
            f64::from(value)
        }
    };
    let at = (
        (pixel(event.column) + 0.5) / width,
        (pixel(event.row) + 0.5) / height,
    );
    let whole = MouseEvent {
        column: at.0 as u16,
        row: at.1 as u16,
        ..event
    };
    (at, whole)
}

/// Plain letters are local only while watching. Reserved control chords
/// remain available after typing has been handed to the helper.
pub(super) fn shortcut(
    event: KeyEvent,
    controlling: bool,
    read_only: bool,
    frame: Option<&str>,
) -> Option<Command> {
    if event.kind == KeyEventKind::Release {
        return None;
    }
    if event.modifiers.contains(KeyModifiers::CONTROL) {
        return match event.code {
            KeyCode::Char('q' | 'Q') => Some(Command::Quit),
            KeyCode::Char('g' | 'G') => Some(Command::GiveBack),
            KeyCode::Char('c' | 'C') if !controlling => Some(Command::Quit),
            KeyCode::Esc if event.modifiers.contains(KeyModifiers::SHIFT) => {
                Some(Command::GiveBack)
            }
            _ => None,
        };
    }
    if controlling
        || event
            .modifiers
            .intersects(KeyModifiers::ALT | KeyModifiers::SUPER)
    {
        return None;
    }
    match event.code {
        KeyCode::Char('q' | 'Q') => Some(Command::Quit),
        KeyCode::Char('t' | 'T') if !read_only => frame.map(|frame| Command::Take(frame.into())),
        KeyCode::Char('s' | 'S') if !read_only => Some(Command::Stop),
        _ => None,
    }
}

pub(super) fn modifiers(mods: KeyModifiers) -> Vec<&'static str> {
    [
        (KeyModifiers::CONTROL, "ctrl"),
        (KeyModifiers::ALT, "alt"),
        (KeyModifiers::SUPER, "cmd"),
        (KeyModifiers::SHIFT, "shift"),
    ]
    .into_iter()
    .filter_map(|(flag, name)| mods.contains(flag).then_some(name))
    .collect()
}

pub(super) fn key(event: KeyEvent) -> Option<Value> {
    if event.kind == KeyEventKind::Release {
        return None;
    }
    let mods = event.modifiers;
    if let KeyCode::Char(character) = event.code
        && !mods.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
    {
        return Some(json!({"type":"type", "text":character.to_string()}));
    }
    let name = match event.code {
        KeyCode::Char(' ') => "space".into(),
        KeyCode::Char(c) if c.is_ascii_alphanumeric() => c.to_ascii_lowercase().to_string(),
        KeyCode::Char(c) if "-=][';\\,/`.".contains(c) => c.to_string(),
        KeyCode::Enter => "return".into(),
        KeyCode::Tab => "tab".into(),
        KeyCode::BackTab => "tab".into(),
        KeyCode::Backspace => "delete".into(),
        KeyCode::Delete => "forwarddelete".into(),
        KeyCode::Esc => "escape".into(),
        KeyCode::Left => "left".into(),
        KeyCode::Right => "right".into(),
        KeyCode::Up => "up".into(),
        KeyCode::Down => "down".into(),
        KeyCode::Home => "home".into(),
        KeyCode::End => "end".into(),
        KeyCode::PageUp => "pageup".into(),
        KeyCode::PageDown => "pagedown".into(),
        KeyCode::F(n) if (1..=12).contains(&n) => format!("f{n}"),
        _ => return None,
    };
    let mut held = modifiers(mods);
    if event.code == KeyCode::BackTab && !held.contains(&"shift") {
        held.push("shift");
    }
    held.push(&name);
    Some(json!({"type":"key", "key":held.join("+")}))
}

pub(super) fn mouse(event: MouseEvent, point: (f64, f64)) -> Option<Value> {
    let (x, y) = point;
    let button = |b| match b {
        MouseButton::Left => "left",
        MouseButton::Right => "right",
        MouseButton::Middle => "middle",
    };
    Some(match event.kind {
        MouseEventKind::Down(b) | MouseEventKind::Up(b) | MouseEventKind::Drag(b) => json!({
            "type":"pointer", "x":x, "y":y, "button":button(b), "modifiers":modifiers(event.modifiers),
            "phase":match event.kind { MouseEventKind::Down(_) => "down", MouseEventKind::Up(_) => "up", _ => "move" }
        }),
        MouseEventKind::Moved => json!({"type":"move", "x":x, "y":y}),
        MouseEventKind::ScrollUp => json!({"type":"scroll", "x":x, "y":y, "dy":-1}),
        MouseEventKind::ScrollDown => json!({"type":"scroll", "x":x, "y":y, "dy":1}),
        MouseEventKind::ScrollLeft => json!({"type":"scroll", "x":x, "y":y, "dx":-1}),
        MouseEventKind::ScrollRight => json!({"type":"scroll", "x":x, "y":y, "dx":1}),
    })
}
