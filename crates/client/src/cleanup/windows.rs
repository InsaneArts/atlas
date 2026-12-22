//! A pending step is not authority to press a close button. Check the
//! current claim again and leave windows another task or the person may
//! have used. A targeted input can identify one window.
use super::{Entry, Scope, Step, receipt::Reason};
use crate::{
    activity_log::{self, Op, Row},
    task::{State, Work, store::Store},
};
use atlas_core::{
    error::{Code, Error, Result},
    time::now_ms,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// A window grant can only authorize closing that window. Even a window
/// kept on purpose can still be in a task's running install or copy.
#[derive(Default)]
pub(super) struct Protection {
    pub(super) kept: BTreeMap<u32, Reason>,
    owners: BTreeMap<u64, BTreeSet<atlas_core::process::Start>>,
    /// The window claims could not be read, so only job and output steps
    /// may run; the rest stay pending.
    pub(super) unread: bool,
}

impl Protection {
    pub(super) fn unread() -> Self {
        Self {
            unread: true,
            ..Self::default()
        }
    }

    /// A prior window owner can veto a quit when an app no longer
    /// identifies itself. A proved new process at the same PID cannot.
    pub(super) fn owns_window(&self, pid: u64, apps: &crate::client::AppList) -> bool {
        let Some(starts) = self.owners.get(&pid) else {
            return false;
        };
        apps.starts()
            .ok()
            .and_then(|current| current.get(&i64::try_from(pid).ok()?))
            .filter(|start| start[0] > 0 && start[1] < 1_000_000)
            .is_none_or(|start| starts.contains(start))
    }
}

/// Steps that must keep their window, including retries from old receipts.
/// Apply calls this while holding control, independently of any preview.
pub(super) async fn protected(output: &Path, scope: &Scope, steps: &[Entry]) -> Result<Protection> {
    let windows: Vec<_> = steps
        .iter()
        .filter(|entry| !entry.state.finished() && matches!(entry.step, Step::CloseWindow { .. }))
        .collect();
    let mut protected = Protection::default();
    if windows.is_empty()
        && !steps.iter().any(|entry| {
            !entry.state.finished()
                && matches!(
                    entry.step,
                    Step::Quit { .. } | Step::RemoveInstall { .. } | Step::RemoveCopy { .. }
                )
        })
    {
        return Ok(protected);
    }
    let mut checking = Vec::new();
    let store = Store::at(output);
    let claims = tokio::task::spawn_blocking(move || store.window_claims())
        .await
        .map_err(|cause| {
            Error::new(Code::State, "Checking browser window claims did not finish")
                .with_source(cause)
        })??;
    for claim in &claims {
        if claim.work.state != State::Gone
            && let crate::task::Owned::Window { pid, start, .. } = &claim.work.owned
            && let Ok(pid) = u64::try_from(*pid)
        {
            protected.owners.entry(pid).or_default().insert(*start);
        }
    }
    let now = now_ms();
    for entry in windows {
        let Some(owned) = entry.step.owned() else {
            continue;
        };
        let mut matching = claims.iter().filter(|claim| claim.work.owned.same(&owned));
        let Some(claim) = matching.next() else {
            protected.kept.insert(entry.n, Reason::Unreadable);
            continue;
        };
        let work = &claim.work;
        let at = &claim.at;
        if claim.shared
            || matching.next().is_some()
            || work.session != scope.session
            || scope.task.as_ref().is_some_and(|task| *task != work.task)
        {
            protected.kept.insert(entry.n, Reason::SharedWindow);
        } else if work.state != State::Made
            || work.owned != owned
            || *at == 0
            || *at > now
            || (entry.at != 0 && *at > entry.at)
        {
            protected.kept.insert(entry.n, Reason::Unreadable);
        } else {
            checking.push((entry, work, *at));
        }
    }
    if checking.is_empty() {
        return Ok(protected);
    }
    let output = output.to_owned();
    let rows = tokio::task::spawn_blocking(move || activity_log::window_history(&output))
        .await
        .ok()
        .flatten();
    let first = rows.iter().flatten().filter_map(Row::at_ms).min();
    for (entry, work, claimed) in checking {
        let Some(rows) = rows
            .as_ref()
            .filter(|_| first.is_some_and(|at| at <= claimed))
        else {
            protected.kept.insert(entry.n, Reason::Unreadable);
            continue;
        };
        if let Step::CloseWindow { app, .. } = &entry.step
            && rows.iter().any(|row| {
                row.at_ms().is_some_and(|at| at >= claimed) && may_have_used(row, work, app)
            })
        {
            protected.kept.insert(entry.n, Reason::SharedWindow);
        }
    }
    Ok(protected)
}

fn may_have_used(row: &Row, work: &Work, app: &str) -> bool {
    if row.actor() == "agent"
        && row.session.as_deref() == Some(work.session.as_str())
        && row.task.as_deref().or(row.session.as_deref()) == Some(work.task.as_str())
    {
        return false;
    }
    // Cleanup only presses a close button in the exact window it owns.
    if row.verb.as_deref() == Some("cleanup") {
        return false;
    }
    if row.is(&Op::Input) {
        if row.coded(Code::FocusChanged) && row.partial == Some(false) {
            return false;
        }
        if let crate::task::Owned::Window { number, .. } = &work.owned
            && row.window.is_some_and(|target| target != *number)
        {
            return false;
        }
        return row.actor() == "viewer"
            || row
                .app
                .as_deref()
                .is_none_or(|name| crate::agent::same_browser(name, app))
            || row
                .bundle_id
                .as_deref()
                .is_some_and(|id| crate::agent::same_browser(id, app));
    }
    // An agent's named browser open puts web pages in a separate window.
    // The default browser and a personal launch can reuse an existing tab.
    row.is(&Op::Run) && (row.actor() == "viewer" || row.verb.as_deref() == Some("open-link"))
}
