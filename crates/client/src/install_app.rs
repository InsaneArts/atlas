//! `atlas install-app`: put an app from this Mac into the helper's
//! `~/Applications` for the current task, never over anything already
//! there, and record it so `atlas cleanup --apply` moves it aside once the
//! task is done, unless it changed meanwhile. The install is claimed for
//! the task before the helper is asked, so a crash on the way leaves it
//! findable by its ID. For a live claim, `open --app NAME` requires the
//! helper to verify that install before opening it by path.
use crate::{
    client::{AppList, AppRow, Client},
    environment,
    handoff::{self, Target},
    task::{Claims, Owned, State, Task, store::Store as Tasks},
};
use atlas_core::{
    error::{Code, Error, Result},
    files::Token,
    name::{bounded, same_text},
};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Install the app at `path` into the helper for the current task.
///
/// # Errors
///
/// Rejects an invalid bundle, unsafe destination or changed helper identity, and returns
/// copy or registration failures. Unknown installation retains its ownership record.
pub async fn install(client: &Client, path: &Path) -> Result<Value> {
    let (bundle, name) = bundle(path)?;
    let task = client.task.clone().ok_or_else(|| {
        Error::new(
            Code::Usage,
            "Atlas installs an app only for a task, so atlas cleanup can remove it. Set \
             ATLAS_SESSION=NAME before the task's first command, then install again.",
        )
    })?;
    // Before anything is made or the helper asked: the person's sign-ins and secrets never reach it, by the path
    // given or the bundle it leads to.
    let target = Target::Path(bundle);
    crate::credential_files::refuse([path])?;
    handoff::refuse_targets(
        std::slice::from_ref(&target),
        &handoff::Copies::of(&client.desktop()),
    )?;
    let app = bounded(name.strip_suffix(".app").unwrap_or(&name));
    let output = client.output_dir()?;
    let claims = Claims::in_store(Tasks::at(output), task.clone());
    if let Some((earlier, _)) = install_named(&Tasks::at(output), &task, &app)? {
        return Err(Error::new(
            Code::Input,
            format!(
                "This task already installed {app} (installId {earlier}). Clean it up with \
                 atlas cleanup --apply before installing it again."
            ),
        )
        .with("installId", serde_json::json!(earlier)));
    }

    // Copying, installing and removing the copy happen under one ownership,
    // so no other open, close or cleanup interleaves.
    let ownership = Arc::new(client.controller.acquire(false)?);
    let listed = client.running_apps().await?;
    let running = listed.rows();

    let id = Token::new();
    let install = Owned::Install {
        id: id.clone(),
        app: app.clone(),
    };
    claims.claim(&install, State::Intent)?;

    let handed = match handoff::hand_over(client, &ownership, vec![target], running).await {
        Ok(handed) => handed,
        Err(error) => {
            let _ = claims.settle_all(&[(install, State::Gone)]);
            return Err(error);
        }
    };
    let source = PathBuf::from(handed.paths.first().cloned().unwrap_or_default());
    let transport = handed.copied.first().map(|copied| copied.token.clone());

    let result = environment::install_app(client, &ownership, &id, &source, &name).await;
    let made = match &result {
        // Its outcome is not known: the install and the copy it came from
        // stay claimed, for cleanup to settle by their IDs.
        Err(error) if error.uncertain => return result,
        Err(_) => false,
        Ok(reply) => environment::placed_app(reply),
    };
    let mut settled = vec![(install, if made { State::Made } else { State::Gone })];
    if let Some(token) = transport {
        let session = task.session().clone();
        let gone = matches!(
            handoff::Copies::of(&client.desktop()).remove(&token, &session, running),
            handoff::CopyRemoval::Removed | handoff::CopyRemoval::AlreadyGone
        );
        if gone {
            settled.push((Owned::Copy { id: token }, State::Gone));
        }
    }
    let _ = claims.settle_all(&settled);
    result
}

/// The bundle `path` names, made absolute, and its file name: a real
/// folder (never a link) called `NAME.app` with a Contents/Info.plist.
fn bundle(path: &Path) -> Result<(PathBuf, String)> {
    let usage = || {
        Error::new(
            Code::Usage,
            "Give the path of an app bundle on this Mac, such as ./build/Probe.app",
        )
    };
    let absolute = std::path::absolute(path).map_err(|_| usage())?;
    let real = fs::symlink_metadata(&absolute).is_ok_and(|metadata| metadata.is_dir());
    let name = absolute
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| name.len() > 4 && name.ends_with(".app") && !name.starts_with('.'))
        .map(str::to_owned);
    let plist = absolute.join("Contents/Info.plist");
    match name {
        Some(name)
            if real && fs::symlink_metadata(&plist).is_ok_and(|metadata| metadata.is_file()) =>
        {
            let bundle = fs::canonicalize(&absolute).map_err(|_| usage())?;
            Ok((bundle, name))
        }
        _ => Err(usage()),
    }
}

/// The live install claim for the bounded app name kept in the task record.
fn install_named(tasks: &Tasks, task: &Task, app: &str) -> Result<Option<(Token, State)>> {
    let Some(record) = tasks.load_claims(task)? else {
        return Ok(None);
    };
    let mut matching = record.claims().filter_map(|(owned, state)| match owned {
        Owned::Install { id, app: named } if state.live() && same_text(&named, app) => {
            Some((id, state))
        }
        _ => None,
    });
    let first = matching.next();
    if matching.next().is_some() {
        return Err(Error::new(
            Code::State,
            "This task has more than one install with that name. Check them with atlas cleanup.",
        ));
    }
    Ok(first)
}

/// The task install selected for a launch, including the executable
/// and folder identity that must still agree on a retry.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Launch {
    pub(crate) path: String,
    id: Token,
    root: environment::model::Node,
    executable: PathBuf,
    bundle_id: Option<String>,
}

/// A verified path can still lack the process inventory needed to
/// attribute a window. In particular, an omitted list is not an empty list.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct LaunchProcesses {
    pub(crate) pids: Vec<u64>,
    pub(crate) complete: bool,
}

impl Launch {
    pub(crate) fn bundle_id(&self) -> Option<&str> {
        self.bundle_id.as_deref()
    }

    fn verified(
        id: &Token,
        found: &environment::InstallState,
        home: &Path,
    ) -> Result<(Self, LaunchProcesses)> {
        let path = found.launch_path(home).ok_or_else(|| unverified(id))?;
        let placed = found.placed.as_ref().ok_or_else(|| unverified(id))?;
        let program = placed.executable.as_deref().ok_or_else(|| unverified(id))?;
        let launch = Self {
            path: path.to_owned(),
            executable: placed.path.join("Contents/MacOS").join(program),
            root: placed.root.clone(),
            bundle_id: found
                .recorded
                .as_ref()
                .and_then(|app| app.bundle_id.clone()),
            id: id.clone(),
        };
        let pids = placed
            .processes()
            .iter()
            .filter(|process| launch.executable.as_os_str() == process.executable.as_str())
            .map(|process| u64::from(process.pid))
            .collect();
        let complete = placed.processes.is_some() && placed.unproven.is_some();
        Ok((launch, LaunchProcesses { pids, complete }))
    }

    /// Check only the previously selected ID after handing off files,
    /// before retrying, and when confirming a successful launch.
    pub(crate) async fn recheck(&self, client: &Client, home: &Path) -> Result<LaunchProcesses> {
        let name = Path::new(&self.path)
            .file_name()
            .and_then(|file| file.to_str())
            .ok_or_else(|| unverified(&self.id))?;
        let answer =
            environment::install_states(client, std::slice::from_ref(&self.id), Some(name)).await?;
        if let [found] = answer.as_slice()
            && found.install_id == self.id.as_str()
            && let (launch, processes) = Self::verified(&self.id, found, home)?
            && launch == *self
        {
            return Ok(processes);
        }
        Err(unverified(&self.id))
    }

    /// A running copy with the same ID can absorb open even when we give
    /// macOS an explicit bundle path. Never report that as our launch.
    pub(crate) fn running<'a>(&self, apps: &'a AppList) -> Result<Vec<&'a AppRow>> {
        let mut found = Vec::new();
        for row in apps.rows() {
            let here = row
                .executable()
                .is_some_and(|path| self.executable.as_os_str() == path);
            if let Some(id) = &self.bundle_id {
                let same = row
                    .bundle_id()
                    .is_some_and(|other| id.eq_ignore_ascii_case(other));
                // The install may run a second program of its own.
                let inside = row
                    .executable()
                    .is_some_and(|path| Path::new(path).starts_with(&self.path));
                if same && !here && inside {
                    continue;
                }
                if here != same {
                    return Err(Error::new(Code::Input,
                        "Another copy of the installed app may be running. Check atlas apps before opening it.")
                        .with("installId", serde_json::json!(self.id)));
                }
            }
            if here {
                found.push(row);
            }
        }
        Ok(found)
    }
}

fn unverified(id: &Token) -> Error {
    Error::new(
        Code::Input,
        "Atlas could not verify this task's installed app. Check it with atlas cleanup.",
    )
    .with("installId", serde_json::json!(id))
}

/// Return the install and the PIDs seen at selection, before any handoff.
/// Never fall back to Launch Services for a name that means an install
/// Atlas cannot verify. Other names are the ordinary open's.
pub(crate) async fn installed_path(
    client: &Client,
    app: &str,
    home: &Path,
) -> Result<Option<(Launch, LaunchProcesses)>> {
    let Some(task) = &client.task else {
        return Ok(None);
    };
    let tasks = Tasks::at(client.output_dir()?);
    let Some(record) = tasks.load_claims(task)? else {
        return Ok(None);
    };
    let installs: Vec<_> = record
        .claims()
        .filter_map(|(owned, state)| match owned {
            Owned::Install { id, app } if state.live() => Some((id, app, state)),
            _ => None,
        })
        .collect();
    if installs.is_empty() {
        return Ok(None);
    }
    let name = environment::installs::stem(app);
    let labelled = |label: &str| same_text(&bounded(name), label);
    let ids: Vec<_> = installs.iter().map(|(id, _, _)| id.clone()).collect();
    let answer = environment::install_states(client, &ids, Some(app)).await?;
    if answer.len() != ids.len() {
        return Err(unverified(&ids[0]));
    }
    let mut selected = None;
    for (id, label, state) in installs {
        let Some(found) = answer.iter().find(|row| row.install_id == id.as_str()) else {
            return Err(unverified(&id));
        };
        // An install that changed, moved or was never confirmed cannot be
        // opened, but only a name that may mean it waits for that.
        let named = found.matches(app);
        if !named && !labelled(&label) {
            continue;
        }
        // Versions through 0.1.5 stripped repeated extensions for the
        // task label. Only the complete worker filename can select it.
        if !named
            || state != State::Made
            || found.aliases.is_none()
            || found.recorded.as_ref().is_none_or(|recorded| {
                bounded(&recorded.app) != label
                    && bounded(recorded.app.trim_end_matches(".app")) != label
            })
        {
            return Err(unverified(&id));
        }
        if selected.is_some() {
            return Err(Error::new(
                Code::Input,
                "More than one task install matches this name. Choose a unique bundle filename.",
            ));
        }
        selected = Some(Launch::verified(&id, found, home)?);
    }
    Ok(selected)
}

#[cfg(test)]
#[path = "install_app_tests.rs"]
mod tests;
