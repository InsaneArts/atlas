//! A display kept awake, and woken: for a machine desktop, whose screen is
//! its own and is seen only through pictures. A display asleep draws
//! nothing, so a picture of it is black, and no input wakes it there.
//! Never for the hidden login, whose display is the person's Mac's own.
use objc2_core_foundation::CFString;
use objc2_core_graphics::{CGDisplayIsAsleep, CGMainDisplayID};
use objc2_io_kit::{
    IOPMAssertionCreateWithName, IOPMAssertionDeclareUserActivity, IOPMAssertionID,
    IOPMAssertionRelease, IOPMUserActiveType, kIOPMAssertionLevelOn,
};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// What macOS shows as holding the display awake, as `pmset -g assertions`
/// lists it.
const NAME: &str = "Atlas keeps its desktop's display awake";

/// The assertion that keeps the display from sleeping while nobody uses the
/// Mac, as `kIOPMAssertPreventUserIdleDisplaySleep`.
const NO_DISPLAY_SLEEP: &str = "PreventUserIdleDisplaySleep";

/// IOKit's word that a call succeeded, as `kIOReturnSuccess`.
const SUCCESS: i32 = 0;

/// Whether the main display is asleep, as the window server says: one read
/// of what it keeps, which does not wait.
pub fn display_asleep() -> bool {
    CGDisplayIsAsleep(CGMainDisplayID())
}

/// Tell macOS the person is active now, which wakes a sleeping display and
/// starts its idle time again: whether macOS took it.
#[allow(
    unsafe_code,
    reason = "FFI: IOKit's user-activity declaration takes an out-pointer and has no safe binding"
)]
pub fn declare_user_activity() -> bool {
    // The assertion macOS made for the last declaration, which it asks to
    // be given back at the next: none before the first. It ends by itself,
    // so it is never released here.
    static LAST: AtomicU32 = AtomicU32::new(0);
    let name = CFString::from_static_str(NAME);
    let mut assertion: IOPMAssertionID = LAST.load(Relaxed);
    // SAFETY: the name is a CF string that outlives the call, and the ID is
    // read and written through a pointer to a local that outlives it too.
    let declared = unsafe {
        IOPMAssertionDeclareUserActivity(Some(&name), IOPMUserActiveType::Local, &mut assertion)
    };
    LAST.store(assertion, Relaxed);
    declared == SUCCESS
}

/// The display held awake for as long as this is kept: macOS drops it when
/// this is dropped, or when the process ends however it does.
#[derive(Debug)]
pub struct Awake(IOPMAssertionID);

impl Awake {
    /// Hold the display awake from now; none when macOS refuses.
    #[allow(
        unsafe_code,
        reason = "FFI: IOKit's power assertion takes an out-pointer and has no safe binding"
    )]
    pub fn hold() -> Option<Self> {
        let kind = CFString::from_static_str(NO_DISPLAY_SLEEP);
        let name = CFString::from_static_str(NAME);
        let mut assertion: IOPMAssertionID = 0;
        // SAFETY: both are CF strings that outlive the call, the kind one
        // IOKit documents, and the ID is written through a pointer to a
        // local that outlives it too.
        let held = unsafe {
            IOPMAssertionCreateWithName(
                Some(&kind),
                kIOPMAssertionLevelOn,
                Some(&name),
                &mut assertion,
            )
        };
        (held == SUCCESS).then_some(Self(assertion))
    }
}

/// Hold the display awake for the rest of this process, under one
/// assertion however often it is asked: whether it is held.
pub fn keep_awake() -> bool {
    static HELD: std::sync::OnceLock<Option<Awake>> = std::sync::OnceLock::new();
    HELD.get_or_init(Awake::hold).is_some()
}

impl Drop for Awake {
    fn drop(&mut self) {
        // Best effort: macOS drops an assertion with its process anyway.
        let _ = IOPMAssertionRelease(self.0);
    }
}

#[cfg(test)]
#[path = "power_tests.rs"]
mod tests;
