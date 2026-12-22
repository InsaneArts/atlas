//! What a session start says of a host session's own work in the helper:
//! one sentence when it, or the session before its `/clear`, left copies,
//! plans, installs, browser windows or unknown actions there, and nothing
//! otherwise. It reads the records, copy folders and marker only.
use super::{
    HostSession,
    record::{Leftovers, Record},
    store::Store,
};
use crate::client::Client;
use atlas_core::name::listed;

/// The sentence a session start adds when `session`, or the session before
/// its `/clear` in the same host process, left something in the helper.
pub fn leftovers(client: &Client, session: &HostSession) -> Option<String> {
    let output = client.output_dir().ok()?;
    let store = Store::at(output);
    let causes = client.controller.pending_causes().unwrap_or_default();
    let records = store.all();
    let own = records.iter().find(|record| record.key == *session.key());

    let store_tasks = crate::task::store::Store::at(output);
    let tasks = store_tasks.of_session(session.key());
    let unfinished = crate::task::record::unfinished_cleanup_of(&tasks, session.key()).is_some();
    let made = Made::of(&tasks, session.key());
    let cleanup = if unfinished {
        " Its cleanup is unfinished: atlas cleanup shows what is left."
    } else {
        ""
    };

    if let Some(own) = own {
        let left = store.leftovers(own, &causes);
        if !left.is_empty() || made.any() {
            return Some(format!(
                "This session left {} in the helper; atlas activity lists {}.{cleanup}",
                said(&left, &made),
                them(&left, &made)
            ));
        }
        if unfinished {
            return Some(
                "This session's cleanup is unfinished: atlas cleanup shows what is left.".into(),
            );
        }
    }

    let before = before_clear(&records, own, session)?;
    let left = store.leftovers(before, &causes);
    let made = Made::of(&store_tasks.of_session(&before.key), &before.key);
    (!left.is_empty() || made.any()).then(|| {
        format!(
            "The session before /clear left {} in the helper; atlas activity --session {} lists {}.",
            said(&left, &made),
            before.key,
            them(&left, &made)
        )
    })
}

/// The session `session` followed in its host process: the one its record
/// names, else the newest other record of the same process.
fn before_clear<'a>(
    records: &'a [Record],
    own: Option<&Record>,
    session: &HostSession,
) -> Option<&'a Record> {
    if let Some(previous) = own.and_then(|own| own.previous.as_ref()) {
        return records.iter().find(|record| record.key == *previous);
    }
    let process = session.process()?;
    records
        .iter()
        .find(|record| record.key != *session.key() && record.host_process == Some(process))
}

/// What a session's tasks made in the helper that may still be there.
#[derive(Default)]
struct Made {
    /// Apps installed.
    installs: usize,
    /// Browser windows opened for web pages.
    windows: usize,
}

impl Made {
    fn of(tasks: &[crate::task::record::Record], session: &crate::host_session::Key) -> Self {
        Self {
            installs: crate::task::record::installs_of(tasks, session).len(),
            windows: crate::task::record::windows_of(tasks, session),
        }
    }

    fn any(&self) -> bool {
        self.installs + self.windows > 0
    }
}

/// What was left, what its tasks `made` among it, in words: "1 open copy
/// and 1 applied environment plan".
fn said(left: &Leftovers, made: &Made) -> String {
    let parts: Vec<String> = [
        (left.copies.len(), "open copy", "open copies"),
        (
            left.plans,
            "applied environment plan",
            "applied environment plans",
        ),
        (made.installs, "installed app", "installed apps"),
        (made.windows, "browser window", "browser windows"),
        (left.uncertain, "unknown action", "unknown actions"),
    ]
    .into_iter()
    .filter(|(count, ..)| *count > 0)
    .map(|(count, one, many)| match count {
        1 => format!("1 {one}"),
        _ => format!("{count} {many}"),
    })
    .collect();

    listed(&parts)
}

/// "it" for one thing left, "them" for more.
fn them(left: &Leftovers, made: &Made) -> &'static str {
    if left.copies.len() + left.plans + made.installs + made.windows + left.uncertain == 1 {
        "it"
    } else {
        "them"
    }
}

#[cfg(test)]
#[path = "brief_tests.rs"]
mod tests;
