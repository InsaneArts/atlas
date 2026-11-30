//! macOS boundary executed *inside* the helper login: the read-only session
//! identity probe, plus the input service and its event engine.
use atlas_core::error::{Code, Error, Result};
use serde_json::Value;

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "FFI: SessionGetInfo reports through out-pointers"
)]
/// Observe this process's macOS graphical-session identity and display geometry.
///
/// # Errors
///
/// Returns missing or unreadable macOS graphical-session facts, or a platform error where
/// session identity is unsupported. This observation alone does not authorize input.
pub fn session_info() -> Result<Value> {
    use objc2_core_graphics::{CGDisplayBounds, CGMainDisplayID};
    use objc2_security::{SessionAttributeBits, SessionGetInfo, callerSecuritySession};
    use serde_json::json;

    let mut security_id = 0;
    let mut attributes = SessionAttributeBits(0);

    // SAFETY: both outputs are valid for writes; the sentinel asks about this
    // process's own security session.
    let status =
        unsafe { SessionGetInfo(callerSecuritySession, &mut security_id, &mut attributes) };

    if status != 0 {
        return Err(Error::new(
            Code::Identity,
            format!("SessionGetInfo failed: {status}"),
        ));
    }

    let record = cf::session()
        .ok_or_else(|| Error::new(Code::Identity, "No graphical session dictionary"))?;
    let on_console = cf::boolean(&record, "kCGSSessionOnConsoleKey")
        .or_else(|| cf::boolean(&record, "kCGSessionOnConsoleKey"))
        .ok_or_else(|| Error::new(Code::Identity, "Missing console-session state"))?;
    let display_id = CGMainDisplayID();
    let bounds = CGDisplayBounds(display_id);

    Ok(json!({
        "ok": true,
        "uid": nix::unistd::getuid().as_raw(),
        "parentPID": nix::unistd::getppid().as_raw(),
        "securitySessionID": security_id,
        "hasGraphicAccess": attributes.contains(SessionAttributeBits::sessionHasGraphicAccess),
        "onConsole": on_console,
        "displayID": display_id,
        "width": bounds.size.width,
        "height": bounds.size.height,
        "scale": backing_scale(display_id),
    }))
}

/// The backing pixels per point of `display`, as its mode says; one when it
/// has none.
#[cfg(target_os = "macos")]
#[must_use]
pub fn backing_scale(display: u32) -> f64 {
    use objc2_core_graphics::{CGDisplayCopyDisplayMode, CGDisplayMode};
    let mode = CGDisplayCopyDisplayMode(display);
    let (pixels, points) = (
        CGDisplayMode::pixel_width(mode.as_deref()),
        CGDisplayMode::width(mode.as_deref()),
    );
    if points > 0 {
        pixels as f64 / points as f64
    } else {
        1.0
    }
}

#[cfg(not(target_os = "macos"))]
/// Report that graphical-session observation is unavailable on this platform.
///
/// # Errors
///
/// Returns missing or unreadable macOS graphical-session facts, or a platform error where
/// session identity is unsupported. This observation alone does not authorize input.
pub fn session_info() -> Result<Value> {
    Err(Error::new(
        Code::Platform,
        "Session identity requires macOS",
    ))
}

/// launchd's session type for this process (`launchctl managername`).
#[cfg(target_os = "macos")]
pub fn manager_name() -> String {
    atlas_core::spawn::output(std::process::Command::new("/bin/launchctl").arg("managername"))
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Unknown".into())
}

/// Whether this process may use Accessibility (macOS has let the person
/// allow it for Atlas).
#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "FFI: the Accessibility trust query has no safe binding"
)]
pub fn accessibility_trusted() -> bool {
    // SAFETY: no arguments; only reads this process's consent.
    unsafe { objc2_application_services::AXIsProcessTrusted() }
}

#[cfg(target_os = "macos")]
pub mod activity;
#[cfg(target_os = "macos")]
pub mod apps;
#[cfg(target_os = "macos")]
mod asking;
#[cfg(target_os = "macos")]
pub mod audio;
#[cfg(target_os = "macos")]
pub mod ax;
#[cfg(target_os = "macos")]
pub mod capture;
#[cfg(target_os = "macos")]
pub mod cf;
#[cfg(target_os = "macos")]
pub mod console_user;
#[cfg(target_os = "macos")]
pub mod endpoint;
#[cfg(target_os = "macos")]
mod events;
#[cfg(target_os = "macos")]
pub mod focus;
#[cfg(target_os = "macos")]
pub mod idle;
#[cfg(target_os = "macos")]
#[cfg(target_os = "macos")]
mod journal;
#[cfg(target_os = "macos")]
mod lease;
#[cfg(target_os = "macos")]
pub mod listeners;
#[cfg(target_os = "macos")]
pub mod power;
#[cfg(target_os = "macos")]
pub mod process_token;
#[cfg(target_os = "macos")]
pub mod process_watch;
#[cfg(target_os = "macos")]
pub mod processes;
#[cfg(target_os = "macos")]
pub mod resources;
#[cfg(target_os = "macos")]
pub mod service;
#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "FFI: Security's SecTranslocateCreateOriginalPathForURL has no safe binding"
)]
pub mod translocate;
#[cfg(target_os = "macos")]
pub mod windows;
