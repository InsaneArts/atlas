//! Which pending changes are commands agents started with `run`, kept
//! beside the marker as `["<generation>", …]`. An exclusive command carries
//! an `exclusive:` prefix. Older clients cannot match that mark to a pending
//! token and conservatively refuse to act. It is read only against the
//! marker and the claims: an entry the marker no longer has means nothing,
//! and one whose claim no live process holds is an outcome nothing will
//! settle, like any other. A list that is missing, unreadable, malformed or
//! too large reads as empty, so its commands count as unknown outcomes.
use super::{by_generation, marker::replace_private};
use atlas_core::error::Result;
pub(super) use by_generation::read;
use std::path::Path;

const EXCLUSIVE: &str = "exclusive:";

pub(super) fn reserved(mark: &str) -> Option<&str> {
    mark.strip_prefix(EXCLUSIVE)
}

pub(super) fn generation(mark: &str) -> &str {
    reserved(mark).unwrap_or(mark)
}

/// Mark `generation` as a command, keeping only the marks of generations
/// still `pending`.
pub(super) fn mark(path: &Path, token: &str, pending: &[String], exclusive: bool) -> Result<()> {
    let mut commands: Vec<String> = read(path);
    commands.retain(|kept| {
        generation(kept) != token && pending.iter().any(|entry| entry == generation(kept))
    });
    commands.push(if exclusive {
        format!("{EXCLUSIVE}{token}")
    } else {
        token.to_owned()
    });
    write(path, &commands)
}

/// Forget every mark whose generation is no longer `pending`, removing the
/// list once none is left. A missing list stays missing.
pub(super) fn keep(path: &Path, pending: &[String]) -> Result<()> {
    by_generation::keep_with(
        path,
        |path| {
            let mut commands: Vec<String> = read(path);
            commands.retain(|kept| pending.iter().any(|entry| entry == generation(kept)));
            (!commands.is_empty()).then_some(commands)
        },
        |path, commands: &Vec<String>| write(path, commands),
    )
}

/// Replace the list at `path` with `commands`, whole or not at all.
fn write(path: &Path, commands: &[String]) -> Result<()> {
    replace_private(path, &serde_json::to_vec(commands)?)
}
