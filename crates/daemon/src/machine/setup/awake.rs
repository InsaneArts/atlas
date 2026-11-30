//! A guest that never sleeps: its display, the Mac and its disks stay on
//! whatever its power source, and its account's screen saver never starts
//! by itself. A machine desktop is seen only through pictures, and one of a
//! sleeping display, or of a screen saver, shows nothing of it. Nothing
//! locks its screen from idleness then either: macOS asks for the password
//! again only after a screen saver or a display sleep.
//!
//! Each setting is made on its own, and one that cannot be made stops
//! nothing: the guest's daemon keeps its display awake while it runs, and
//! wakes it before a picture.
use super::System;
use serde_json::{Value, json};

/// Set the guest never to sleep, and `account`'s screen saver never to
/// start by itself: which of the two held.
pub(super) fn awake(system: &impl System, account: &str) -> Value {
    let power = system.never_sleep();
    let screen_saver = system
        .account(account)
        .is_some_and(|account| system.no_screen_saver(&account));
    json!({"ok": true, "awake": {"power": power, "screenSaver": screen_saver}})
}
