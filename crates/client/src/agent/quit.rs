//! Quitting apps in the helper: each process is signalled only while it is
//! still the one listed, and waited for until none is left; closing one app
//! or every app also removes the copies `open` made of them.
use crate::{
    app_selection::{Closing, Process, atlas_bundle_in, close_command, selected},
    client::{AppList, AppRow, Client},
    handoff, task,
};
use atlas_control::Ownership;
use atlas_core::error::{Code, Error, Result};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// The names of the selected processes that were (or, with `quit` false,
/// were not) among the `signalled` ones, sorted, each once.
pub(super) fn names_by_quit(processes: &[Process], signalled: &[u64], quit: bool) -> Vec<String> {
    sorted(
        processes
            .iter()
            .filter(|process| signalled.contains(&process.pid) == quit)
            .map(|process| process.name.clone()),
    )
}

/// `names` sorted, each once.
fn sorted(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut names: Vec<String> = names.collect();
    names.sort();
    names.dedup();

    names
}

/// The processes the quit script signalled, one ID per line of its output.
pub(super) fn signalled(output: &[u8]) -> Vec<u64> {
    String::from_utf8_lossy(output)
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}

/// How long `close` waits for the apps it signalled to quit.
pub(crate) const QUIT_WAIT: Duration = Duration::from_secs(10);

/// In the helper, each process is signalled only while it is still the
/// executable listed, so a reused process ID is left alone, and, when a
/// folder is given with it, only while that folder still has the node it
/// was proven to have (`stat` without `-L` looks at a link itself, never
/// through it). It prints each process it signalled.
pub(super) const QUIT: &str = r#"while [ $# -ge 4 ]; do
  pid=$1 exe=$2 folder=$3 node=$4; shift 4
  [ -n "$exe" ] || continue
  [ "$(/bin/ps -o comm= -p "$pid")" = "$exe" ] || continue
  if [ -n "$folder" ]; then
    [ "$(/usr/bin/stat -f %d:%i "$folder" 2>/dev/null)" = "$node" ] || continue
  fi
  /bin/kill "$pid" && echo "$pid"
done
exit 0"#;

/// What quitting apps did.
pub(crate) struct Quit {
    /// The processes that were signalled.
    pub(crate) signalled: Vec<u64>,
    /// The first valid app list in which none of them was left, which
    /// copies are judged against.
    pub(crate) after: AppList,
}

/// How waiting for apps to quit ended.
pub(crate) enum Quitting {
    /// None is left.
    Gone(Quit),
    /// These were still running when the wait ran out.
    TimedOut { still: Vec<String> },
}

/// Signal `processes`, then wait up to `limit` until `left` (given an app
/// list and the processes signalled) names none still running in a fresh,
/// valid app list. A list that cannot be read after the signal ends the
/// wait with its error, naming what was signalled: nothing is judged
/// without proof the apps exited.
pub(crate) async fn quit_until(
    client: &Client,
    ownership: &Ownership,
    processes: &[Process],
    left: impl Fn(&AppList, &[u64]) -> Vec<String>,
    limit: Duration,
) -> Result<Quitting> {
    let mut argv = vec![
        "/bin/sh".to_owned(),
        "-c".to_owned(),
        QUIT.to_owned(),
        "sh".to_owned(),
    ];
    for process in processes {
        let (folder, node) = process
            .within
            .as_ref()
            .map(|within| (within.folder.clone(), within.node.clone()))
            .unwrap_or_default();
        argv.extend([
            process.pid.to_string(),
            process.executable.clone(),
            folder,
            node,
        ]);
    }

    let finished = client.run_finished(ownership, argv, 64 * 1024).await?;
    if finished.timed_out || !finished.succeeded {
        return Err(Error::new(
            Code::WaitFailed,
            "The helper did not finish quitting the apps; run atlas apps to see what is open",
        ));
    }

    // Only the processes signalled are waited for: one whose program did
    // not check out was left alone.
    let signalled = self::signalled(finished.output());
    let deadline = Instant::now() + limit;

    loop {
        let after = client
            .running_apps()
            .await
            .map_err(|error| unconfirmed(error, &names_by_quit(processes, &signalled, true)))?;
        let still = left(&after, &signalled);
        if still.is_empty() {
            return Ok(Quitting::Gone(Quit { signalled, after }));
        }
        if Instant::now() >= deadline {
            return Ok(Quitting::TimedOut { still });
        }

        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// `error`, from reading the app list after `names` were asked to quit, as
/// what it leaves: they may or may not have exited, and their copies stay.
/// The signal's own reply was received, so it is not uncertain.
pub(super) fn unconfirmed(mut error: Error, names: &[String]) -> Error {
    let named: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|name| !name.is_empty())
        .collect();
    let asked = match (names.is_empty(), named.is_empty()) {
        (true, _) => "Atlas could not read the helper's apps to confirm the apps it was closing \
                      exited"
            .to_owned(),
        (false, true) => "Atlas asked the apps it was closing to quit but could not read the \
                          helper's apps to confirm they exited"
            .to_owned(),
        (false, false) => format!(
            "Atlas asked {} to quit but could not read the helper's apps to confirm they exited",
            named.join(", ")
        ),
    };
    error.error = format!(
        "{asked} ({}). Their copies were kept; run atlas close --app NAME again.",
        error.error
    );
    error.with("signalled", json!(named))
}

/// Quit apps in the helper: one by name (every process of it), or with
/// [`Closing::All`] every app that is not part of macOS or Atlas. Waits
/// until they are gone, then removes the copies `open` made of them.
///
/// # Errors
///
/// Returns selection, ownership, identity or close failures. A refusal can follow earlier
/// completed closes; unknown outcomes retain their recovery records.
pub async fn close(client: &Client, closing: Closing<'_>) -> Result<Value> {
    close_in(client, closing, &handoff::Copies::of(&client.desktop())).await
}

/// [`close`], with `open`'s `copies`.
pub(super) async fn close_in(
    client: &Client,
    closing: Closing<'_>,
    copies: &handoff::Copies,
) -> Result<Value> {
    if let Closing::App(app) = closing
        && (app.trim().is_empty() || (app.contains('/') && !app.starts_with('/')))
    {
        return Err(Error::new(
            Code::Usage,
            "Give close the app's display name, bundle file name, bundle ID or full path",
        ));
    }

    let ownership = client.controller.acquire_beside_commands()?;
    let started = Instant::now();
    let atlas = atlas_bundle_in(&client.desktop());
    let apps = client.running_apps().await?;
    let given = closing;
    let real = match closing {
        Closing::App(app) => real_path(app, &apps),
        Closing::All => None,
    };
    let closing = real.as_deref().map_or(closing, Closing::App);
    let processes = selected(&apps, closing, atlas.as_deref());
    // The helper's session and Atlas's own services are never closed, and
    // a name two apps answer to closes neither.
    let identity = if let Closing::App(app) = closing {
        if processes.iter().any(|process| process.protected) {
            return Err(Error::new(
                Code::Input,
                format!("Atlas does not close {app}: it is part of macOS or of Atlas"),
            ));
        }
        let rows: Vec<&AppRow> = apps
            .rows()
            .iter()
            .filter(|running| running.chosen_by(app))
            .collect();
        refuse_several(app, &rows)?;
        // Keep the app's identity before it disappears from the running list.
        rows.first().map(|row| {
            (
                row.name().map(str::to_owned),
                row.bundle_id().map(str::to_owned),
            )
        })
    } else {
        None
    };

    // What runs in the helper once the apps are gone, from the list that
    // proved it; with nothing to quit, what ran already.
    let (after, quit) = if processes.is_empty() {
        (None, Vec::new())
    } else {
        // One app is closed once no process of its name is left (a relaunch
        // counts); everything once each process signalled is gone, whatever
        // started since.
        let left = |apps: &AppList, pids: &[u64]| {
            sorted(
                selected(apps, closing, atlas.as_deref())
                    .into_iter()
                    .filter(|process| match closing {
                        Closing::App(_) => true,
                        Closing::All => pids.contains(&process.pid),
                    })
                    .map(|process| process.name),
            )
        };
        let quit = match quit_until(client, &ownership, &processes, left, QUIT_WAIT).await? {
            Quitting::Gone(quit) => quit,
            Quitting::TimedOut { still } => {
                return Err(Error::new(
                    Code::WaitFailed,
                    format!(
                        "{} did not quit within {} seconds",
                        still.join(", "),
                        QUIT_WAIT.as_secs()
                    ),
                ));
            }
        };
        (Some(quit.after), quit.signalled)
    };

    let closed_apps = match closing {
        Closing::App(app) if processes.is_empty() => handoff::ClosedApps::Named(app.to_owned()),
        _ => handoff::ClosedApps::Running {
            by_path: matches!(closing, Closing::App(app) if app.starts_with('/')),
            apps: apps
                .rows()
                .iter()
                .filter(|row| match closing {
                    // None of its processes is left, also of one that quit
                    // before Atlas could ask it to.
                    Closing::App(_) => processes.iter().any(|process| process.pid == row.pid()),
                    Closing::All => quit.contains(&row.pid()),
                })
                .cloned()
                .collect(),
        },
    };
    let removed = remove_copies(
        client,
        copies,
        ownership,
        closed_apps,
        after.unwrap_or(apps),
    )
    .await?;
    if let Closing::App(app) = given
        && processes.is_empty()
        && (removed.folders.is_empty() || !removed.failed.is_empty() || !removed.unclear.is_empty())
    {
        return Err(not_running(app, &removed));
    }
    let reply = closed(given, &processes, &quit, removed);

    if let Some((name, bundle_id)) = identity {
        client
            .record_app_completion(name.as_deref(), bundle_id.as_deref(), started.elapsed())
            .await;
    }
    Ok(reply)
}

/// Where the path `app` leads when no app in `apps` runs from it as given:
/// `open` follows links too.
fn real_path(app: &str, apps: &AppList) -> Option<String> {
    if !app.starts_with('/') || apps.rows().iter().any(|row| row.chosen_by(app)) {
        return None;
    }
    let real = std::fs::canonicalize(app).ok()?;
    real.into_os_string().into_string().ok()
}

/// Never signal two different apps that answer to the same name.
fn refuse_several(app: &str, rows: &[&AppRow]) -> Result<()> {
    let Some((first, others)) = rows.split_first() else {
        return Ok(());
    };
    // A path already is one bundle's or one program's.
    if app.starts_with('/') || others.iter().all(|row| first.closes_with(row)) {
        return Ok(());
    }

    // Two builds can share every name, so only a path always tells them apart.
    let paths = sorted(rows.iter().filter_map(|row| row.path()).map(str::to_owned));
    let next = if paths.is_empty() {
        "Run atlas apps --all --json and choose a unique bundle file name or bundle ID.".to_owned()
    } else {
        let commands: Vec<_> = paths.iter().map(|path| close_command(path)).collect();
        format!("Close one by its path: {}", commands.join(" or "))
    };
    let named = sorted(
        rows.iter()
            .filter_map(|row| row.bundle_id())
            .filter(|id| !id.is_empty())
            .map(str::to_owned),
    );
    Err(Error::new(
        Code::Input,
        format!("{app} names more than one running app, so none was closed"),
    )
    .with("bundleIds", json!(named))
    .with("paths", json!(paths))
    .with("next", json!(next)))
}

/// No app was running and copy cleanup was incomplete or had nothing to do.
fn not_running(app: &str, removed: &handoff::Removed) -> Error {
    let mut error = Error::new(Code::Input, format!("{app} is not running in the helper"))
        .with("app", json!(app))
        .with("closed", json!(false))
        .with("removed", json!(removed.folders));
    if removed.kept_others > 0 {
        error = error.with("keptOthers", json!(removed.kept_others));
    }
    if !removed.in_use.is_empty() {
        error = error.with("inUse", json!(removed.in_use));
    }
    if !removed.unclear.is_empty() {
        error = error.with("copies", json!(removed.unclear));
    }
    if !removed.failed.is_empty() {
        return error.with("failed", json!(removed.failed)).with(
            "next",
            json!("Atlas could not remove its copies. Run the same close again."),
        );
    }
    if !removed.unclear.is_empty() {
        let commands: Vec<_> = removed
            .unclear
            .iter()
            .map(|path| close_command(path))
            .collect();
        return error.with(
            "next",
            json!(format!(
                "Atlas kept copies of different apps with that name. Remove one by its path: {}",
                commands.join(" or ")
            )),
        );
    }
    error.with(
        "next",
        json!(if !removed.in_use.is_empty() {
            "An app that may use its copies still runs. Run atlas apps --all --json to see it, then close it first."
        } else if app.starts_with('/') {
            "Atlas may have opened a copy of it. Run atlas apps --all --json to see the path each app runs from."
        } else {
            "Run atlas apps to see the names of the apps running there."
        }),
    )
}

/// Inspect bundle metadata and remove copies off the runtime. Move
/// exclusion into the worker so cancellation cannot release it mid-scan.
async fn remove_copies(
    client: &Client,
    copies: &handoff::Copies,
    ownership: Ownership,
    closed: handoff::ClosedApps,
    after: AppList,
) -> Result<handoff::Removed> {
    let client = client.clone();
    let copies = copies.clone();
    tokio::task::spawn_blocking(move || {
        let _ownership = ownership;
        let session = client.host_session.as_ref().map(|session| session.key());
        let removed = copies.remove_of_app(&closed, after.rows(), session);
        task::settle_copies_gone(&client, removed.tokens());
        removed
    })
    .await
    .map_err(|cause| {
        Error::new(
            Code::Io,
            "Atlas could not finish checking copies after close",
        )
        .with_source(cause)
    })
}

/// The reply to a close: what it closed, skipped and removed.
fn closed(
    closing: Closing<'_>,
    processes: &[Process],
    signalled: &[u64],
    removed: handoff::Removed,
) -> Value {
    let mut reply = json!({
        "ok": true,
        "closed": !processes.is_empty(),
        "removed": removed.folders,
    });
    if removed.kept_others > 0 {
        reply["keptOthers"] = json!(removed.kept_others);
    }
    if !removed.in_use.is_empty() {
        reply["inUse"] = json!(removed.in_use);
    }
    // The app closed: a copy that would not go is said, not dropped.
    if !removed.failed.is_empty() {
        reply["failed"] = json!(removed.failed);
    }

    match closing {
        Closing::App(app) => {
            reply["app"] = json!(app);
            if processes.is_empty() {
                reply["reason"] = json!(format!("{app} is not running"));
            }
        }
        Closing::All => {
            let names = names_by_quit(processes, signalled, true);
            reply["closed"] = json!(!names.is_empty());
            reply["apps"] = json!(names);
            let skipped = names_by_quit(processes, signalled, false);
            if !skipped.is_empty() {
                reply["skipped"] = json!(skipped);
            }
        }
    }

    reply
}

#[cfg(test)]
#[path = "quit_tests.rs"]
mod tests;
