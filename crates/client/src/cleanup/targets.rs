//! What a cleanup's quit step signals: the processes running from the
//! task's own bundles, each chosen by where it runs from, never by its
//! name, and only from a bundle proven to be the task's right now: a copy
//! folder labelled for this session (or for none), an install whose
//! destination still holds the exact folder Atlas placed. Each carries the
//! node its bundle was proven to have, which the helper checks again
//! before it signals.
use super::{plan::Bundle, run::Hands, windows::Protection};
use crate::{
    agent::browser_id,
    app_selection::{Process, Within},
    client::AppList,
    environment::{InstallState, RunningFrom},
    handoff,
    host_session::Key,
};
use atlas_core::files::Token;
use std::path::Path;

/// What the quit step signals and waits for, and what it leaves.
#[derive(Debug, Default)]
pub(super) struct Targets {
    /// Owning the bundle cannot establish exclusive use of its windows.
    /// A browser vetoes the entire quit batch, including helper processes.
    pub(super) browser: bool,
    pub(super) processes: Vec<Process>,
    /// The proven bundles' folders, which nothing must run from once done.
    pub(super) folders: Vec<String>,
    /// The apps that may run from an install through a copy macOS moved
    /// them to that cannot be traced to it: never signalled.
    pub(super) untraced: Vec<String>,
}

/// The installs among `bundles`, by their IDs, each once.
pub(super) fn installs_of(bundles: &[Bundle]) -> Vec<Token> {
    let mut ids: Vec<Token> = Vec::new();
    for bundle in bundles {
        if let Bundle::Install(id) = bundle
            && !ids.contains(id)
        {
            ids.push(id.clone());
        }
    }
    ids
}

/// What the helper said of install `id` in `installs`, its answer.
pub(super) fn install_in<'a>(installs: &'a [InstallState], id: &Token) -> Option<&'a InstallState> {
    installs
        .iter()
        .find(|install| install.install_id == id.as_str())
}

/// What the quit step signals for `bundles` of `session`'s work: the apps
/// in `apps` (a list the helper gave) running from a proven bundle, and
/// the other processes `installs` (the helper's word on them) says run
/// from a proven install.
pub(super) fn targets(
    hands: &impl Hands,
    session: &Key,
    bundles: &[Bundle],
    installs: &[InstallState],
    apps: &AppList,
    protection: &Protection,
) -> Targets {
    let mut proven = Vec::new();
    let mut targets = Targets::default();
    for bundle in bundles {
        let within = match bundle {
            Bundle::Copy(token) => hands.copies().identity(token, session).map(|copy| Within {
                folder: copy.folder,
                node: copy.node,
            }),
            Bundle::Install(id) => install_in(installs, id).and_then(proven_install),
        };
        let Some(within) = within else {
            continue;
        };

        let mut browser = false;
        if let Bundle::Install(id) = bundle
            && let Some(install) = install_in(installs, id)
            && let Some(placed) = &install.placed
        {
            browser = install.recorded.as_ref().is_some_and(|recorded| {
                browser_id(recorded.bundle_id.as_deref().unwrap_or(&recorded.app)).is_some()
            });
            targets.browser |=
                browser && (!placed.processes().is_empty() || !placed.unproven().is_empty());
            for process in placed.processes() {
                if let Some(process) = helper_process(process, &within) {
                    targets.processes.push(process);
                }
            }
            let app = install
                .recorded
                .as_ref()
                .map_or("an app", |recorded| recorded.app.as_str());
            if !placed.unproven().is_empty() && !targets.untraced.iter().any(|known| known == app) {
                targets.untraced.push(app.to_owned());
            }
        }
        proven.push((within, browser));
    }

    for app in apps.rows() {
        let Some(executable) = app.executable() else {
            continue;
        };
        let Some((within, browser)) = proven
            .iter()
            .find(|(within, _)| handoff::runs_from(executable, Path::new(&within.folder)))
        else {
            continue;
        };
        targets.browser |= *browser;
        let pid = app.pid();
        if !targets.processes.iter().any(|known| known.pid == pid) {
            targets.processes.push(Process {
                pid,
                executable: executable.to_owned(),
                name: app.name().unwrap_or("").to_owned(),
                protected: false,
                within: Some(within.clone()),
            });
        }
    }
    targets.browser |= targets
        .processes
        .iter()
        .any(|process| protection.owns_window(process.pid, apps) || browser_process(process, apps));
    targets.folders = proven
        .into_iter()
        .map(|(within, _)| within.folder)
        .collect();
    targets
}

/// A worker and the app list can both describe this process. Check the
/// app's bundle even when the worker supplied the signal target first.
/// Names and paths can veto a quit when no identifier was available.
fn browser_process(process: &Process, apps: &AppList) -> bool {
    let mut identified = false;
    for app in apps.rows().iter().filter(|app| app.pid() == process.pid) {
        if let Some(id) = app.bundle_id().filter(|id| !id.is_empty()) {
            if browser_id(id).is_some() {
                return true;
            }
            identified = true;
        } else if app.name().and_then(browser_id).is_some() {
            return true;
        }
    }
    !identified
        && Path::new(&process.executable)
            .ancestors()
            .filter_map(|part| part.file_name()?.to_str())
            .any(|part| browser_id(part).is_some())
}

/// An install's folder and node, when the helper verified that its
/// destination holds the exact folder Atlas placed.
fn proven_install(install: &InstallState) -> Option<Within> {
    if !install.verified() {
        return None;
    }
    let placed = install.placed.as_ref()?;
    Some(Within {
        folder: placed.path.to_string_lossy().into_owned(),
        node: format!("{}:{}", placed.root.device, placed.root.inode),
    })
}

/// A process the helper listed as running from an install, to signal only
/// while that install is still the one proven.
fn helper_process(process: &RunningFrom, within: &Within) -> Option<Process> {
    let executable = process.executable.as_str();
    Some(Process {
        pid: Some(u64::from(process.pid)).filter(|pid| *pid > 0)?,
        executable: executable.to_owned(),
        name: Path::new(executable)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        protected: false,
        within: Some(within.clone()),
    })
}

/// The app processes in `apps` (a list the helper gave) that still run
/// from one of `folders`.
pub(super) fn still_running<'a>(
    apps: &'a AppList,
    folders: &[String],
) -> Vec<&'a crate::client::AppRow> {
    apps.rows()
        .iter()
        .filter(|app| {
            app.executable().is_some_and(|executable| {
                folders
                    .iter()
                    .any(|folder| handoff::runs_from(executable, Path::new(folder)))
            })
        })
        .collect()
}

/// The processes `installs` (the helper's word on them) says still run
/// from a verified install.
pub(super) fn still_in_installs(installs: &[InstallState]) -> usize {
    installs
        .iter()
        .filter(|install| install.verified())
        .filter_map(|install| install.placed.as_ref())
        .map(|placed| placed.processes().len())
        .sum()
}
