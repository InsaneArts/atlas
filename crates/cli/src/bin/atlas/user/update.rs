//! An update's steps in the user desktop: checking a migration before
//! the app is replaced, and moving the helper onto the new build.
use atlas_core::error::{Code, Error, Result};
use std::{fs, os::unix::fs::MetadataExt, path::Path};

/// Only current records count. Timestamped archives from uninstall stay in place.
fn setup_record(name: &str) -> bool {
    let uid = |digits: &str| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    let name = name.to_ascii_lowercase();
    name.strip_prefix("setup-")
        .and_then(|s| s.strip_suffix(".json"))
        .is_some_and(uid)
        || name
            .strip_prefix("helper-")
            .and_then(|s| {
                s.strip_suffix(".identity.json")
                    .or_else(|| s.strip_suffix(".acceptance.json"))
            })
            .is_some_and(uid)
}

/// The refusal when `path` belongs to `owner`, neither this account nor
/// root: setting Atlas up here would not help.
fn another_accounts(path: &Path, owner: u32) -> Option<Error> {
    (owner != 0 && owner != nix::unistd::getuid().as_raw()).then(|| {
        Error::new(Code::Config, "Another account on this Mac set Atlas up.")
            .with("path", serde_json::json!(path))
            .with(
                "next",
                serde_json::json!("Run atlas update from the account that set Atlas up."),
            )
    })
}

/// Only a fresh installation can be updated without the configured controller.
/// Inspect the paths themselves so dangling links never count as absent.
pub(crate) fn before_setup(
    config: &Path,
    home: &Path,
    request: Option<&Path>,
) -> Result<Vec<atlas_core::files::LockFile>> {
    let blocked = |path: &Path| {
        Error::new(
            Code::Config,
            format!(
                "Atlas could not rule out an existing helper because of {}. Run atlas init to finish setup, then update.",
                path.display()
            ),
        )
        .with("path", serde_json::json!(path))
    };
    if config != home.join(atlas_core::config::SETTINGS) {
        return Err(blocked(config));
    }
    let folder = |path: &Path| match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Ok(info) if info.is_dir() => Ok(true),
        _ => Err(blocked(path)),
    };
    // People keep some of these elsewhere behind a link.
    let own_folder = |path: &Path| {
        if fs::metadata(path).is_ok_and(|info| info.is_dir()) {
            return Ok(true);
        }
        folder(path)
    };
    for relative in [
        ".config",
        "Library",
        "Library/Application Support",
        "Library/LaunchAgents",
        "Library/Caches",
    ] {
        own_folder(&home.join(relative))?;
    }
    let request = request.unwrap_or_else(|| Path::new(atlas_daemon::user::setup::pairing::REQUEST));
    folder(request.parent().ok_or_else(|| blocked(request))?)?;
    let agent = home
        .join("Library/LaunchAgents")
        .join(format!("{}.plist", atlas_daemon::user::setup::LABEL));
    // Terminal setup can publish the shared executable without a
    // pairing request, including setup run by another administrator.
    let shared = request.with_file_name("atlas");
    for path in [config, request, &shared, &agent] {
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Ok(info) => {
                return Err(another_accounts(path, info.uid()).unwrap_or_else(|| blocked(path)));
            }
            Err(_) => return Err(blocked(path)),
        }
    }
    let data = home.join("Library/Application Support/Atlas");
    if folder(&data)? {
        for entry in fs::read_dir(data)? {
            let entry = entry?;
            if setup_record(&entry.file_name().to_string_lossy()) {
                return Err(blocked(&entry.path()));
            }
        }
    }
    atlas_control::Controller::exclude_previous(&home.join("Library/Caches/Atlas"))
}

/// The update's check before the app is replaced, for the second login
/// `login`: a setup still being moved onto a new build checks the staged
/// app first.
pub(crate) async fn preflight_in(
    config: &std::path::Path,
    program: &std::path::Path,
    login: &atlas_core::user::User,
) -> Result<()> {
    if atlas_client::user::setup::migrate::in_effect(login.uid) {
        atlas_client::user::setup::migrate::preflight_apply(config, program).await?;
    }
    Ok(())
}

/// The `atlas` steps that move the second login `login` onto this
/// executable, when it has a helper job (`daemon`: its daemon answers);
/// none when there is nothing to move.
pub(crate) fn helper_steps_in(
    login: &atlas_core::user::User,
    daemon: bool,
) -> Option<Vec<&'static [&'static str]>> {
    if !has_helper_job(
        atlas_client::user::setup::migrate::recorded(login.uid),
        daemon,
    ) {
        return None;
    }
    // The daemon restarts first: a daemon whose app was swapped under it
    // can no longer vouch (to TCC) for a new input service it starts,
    // while the input service it already runs is cleaned up by the
    // restart itself.
    let mut steps: Vec<&[&str]> = vec![&["install"], &["restart"], &["start-input"]];

    if atlas_client::user::setup::migrate::in_effect(login.uid) {
        steps.push(&["setup", "--apply"]);
    }

    Some(steps)
}

/// Whether the helper has a job to move onto a new version: a setup is
/// recorded, or its daemon answers (setup stopped after installing it).
fn has_helper_job(recorded: bool, daemon_answers: bool) -> bool {
    recorded || daemon_answers
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
