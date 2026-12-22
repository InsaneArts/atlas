//! Agent-facing commands: small, stable verbs over the guarded input path,
//! the helper's window list, accessibility elements, app launching and
//! waiting for windows. Every action is an ordinary validated batch with the
//! usual ownership and epoch checks; nothing here bypasses them.
mod elements;
mod expect;
mod input;
mod launch;
mod quit;
mod target;
mod windows;

pub use crate::app_selection::Closing;
pub(crate) use elements::press_close;
pub use elements::{Asked, Form, click_element, click_reference, element, elements, screenshot};
pub use expect::{Expected, act};
pub use input::{click, drag, keys, move_to, scroll, type_text};
pub(crate) use launch::{browser_id, browser_owns, same_browser};
pub use launch::{open, open_for_person};
pub use quit::close;
pub(crate) use quit::{QUIT_WAIT, Quitting, quit_until};
pub use target::Target;
pub use windows::{WindowFilter, list, wait, wait_for_element};

#[cfg(test)]
#[path = "agent_tests.rs"]
mod tests;
