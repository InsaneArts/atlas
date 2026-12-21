//! Shared application-selection policy for close-all and held logout.
use crate::client::{AppList, AppRow};
use atlas_core::desktop::{Desktop, Kind};
use atlas_core::name::same_text;
use serde_json::{Value, json};
use std::path::Path;

/// Whether a running app (as `apps` lists it) belongs to macOS or to Atlas
/// itself; neither is ever closed. Atlas is known by its bundle identifier
/// too, so a development build never closes the installed app.
fn protected(running: &AppRow, atlas: Option<&str>) -> bool {
    let executable = running.executable().unwrap_or("");
    (["/System/Library/", "/usr/", "/Library/Apple/"]
        .iter()
        .any(|system| executable.starts_with(system))
        && !executable.starts_with("/usr/local/"))
        || atlas.is_some_and(|bundle| executable.starts_with(bundle))
        || running.bundle_id().is_some_and(|id| {
            id == atlas_core::app_bundle::IDENTIFIER
                || id
                    .strip_prefix(atlas_core::app_bundle::IDENTIFIER)
                    .is_some_and(|rest| rest.starts_with('.'))
        })
}

/// Whether `executable` is the main program of an app someone can open:
/// `/Applications/Notes.app/Contents/MacOS/Notes`, or an app shipped inside
/// another (Simulator in Xcode), but not a helper app, framework program or
/// XPC service inside an app.
fn app_program(executable: &str) -> bool {
    let Some((bundle, program)) = executable.rsplit_once(".app/Contents/MacOS/") else {
        return false;
    };

    executable.starts_with('/')
        && !program.is_empty()
        && !program.contains('/')
        && ![
            "/Contents/Frameworks/",
            "/Contents/XPCServices/",
            "/Contents/Library/",
            "/Contents/Helpers/",
            "/Contents/PlugIns/",
            ".xpc/",
        ]
        .iter()
        .any(|inside| bundle.contains(inside))
}

impl AppRow {
    /// Only a bundle's own main program can go by that bundle's file name.
    pub(crate) fn bundle(&self) -> Option<&Path> {
        let executable = self.executable().filter(|path| app_program(path))?;
        Path::new(executable).ancestors().nth(3)
    }

    /// Names under which a copy can be opened, including the localized
    /// display name and the bundle's file name with or without `.app`.
    /// An executable's name alone can be shared by unrelated apps.
    fn names(&self) -> impl Iterator<Item = &str> {
        let bundle = self.bundle();
        self.name()
            .into_iter()
            .chain(bundle.and_then(|path| path.file_stem()?.to_str()))
            .chain(bundle.and_then(|path| path.file_name()?.to_str()))
            .filter(|name| !name.is_empty())
    }

    /// Match a complete name or bundle identifier, whatever its case.
    pub(crate) fn answers_to(&self, name: &str) -> bool {
        self.names().any(|own| same_text(own, name))
            || self
                .bundle_id()
                .is_some_and(|id| !id.is_empty() && id.eq_ignore_ascii_case(name))
    }

    /// Processes of one app share a bundle ID. Without an ID on either
    /// process, only the same executable path identifies them as one app.
    pub(crate) fn same_app(&self, other: &Self) -> bool {
        let a = self.bundle_id().filter(|id| !id.is_empty());
        let b = other.bundle_id().filter(|id| !id.is_empty());
        match (a, b) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            (None, None) => self
                .executable()
                .is_some_and(|path| !path.is_empty() && other.executable() == Some(path)),
            _ => false,
        }
    }
}

/// Atlas's own app bundle in `desktop`, whose processes `close` leaves
/// alone.
pub(crate) fn atlas_bundle_in(desktop: &Desktop) -> Option<String> {
    match desktop.kind() {
        Kind::User(login) => crate::user::shared::atlas_bundle(login),
    }
}

/// Whether the app `name` is installed in `desktop`'s Applications folder.
/// Apps elsewhere are not looked for.
pub fn installed(desktop: &Desktop, name: &str) -> bool {
    match desktop.kind() {
        Kind::User(login) => crate::user::shared::in_applications(login, name),
    }
}

/// Which running apps `close` quits.
#[derive(Debug, Clone, Copy)]
pub enum Closing<'a> {
    /// Every process of the app this name names: any name `open --app`
    /// takes for it, or its bundle identifier.
    App(&'a str),
    /// Every app that is not part of macOS or of Atlas: what earlier
    /// sessions left open.
    All,
}

/// A running app's process that `close` selected.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Process {
    pub(crate) pid: u64,
    pub(crate) executable: String,
    pub(crate) name: String,
    /// Part of macOS or of Atlas, so never closed.
    pub(crate) protected: bool,
    /// The folder it must still run from when it is signalled, by the node
    /// that folder had when it was proven to be the one a cleanup owns;
    /// none for a process chosen by name.
    pub(crate) within: Option<Within>,
}

/// A folder by its path and the node (`DEVICE:INODE`) it was proven to
/// have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Within {
    pub(crate) folder: String,
    pub(crate) node: String,
}

/// The running apps `closing` selects.
pub(crate) fn selected(apps: &AppList, closing: Closing, atlas: Option<&str>) -> Vec<Process> {
    apps.rows()
        .iter()
        .filter(|running| match closing {
            Closing::App(app) => running.answers_to(app),
            // An app someone opened: the main program of an app bundle (not
            // a helper or service inside one), with a Dock icon, or a menu
            // bar app that is not part of macOS (its own, such as Siri,
            // start with the session). Background-only processes are
            // services, not apps left open.
            Closing::All => {
                let executable = running.executable().unwrap_or("");
                let apple = running
                    .bundle_id()
                    .is_some_and(|id| id.starts_with("com.apple."));

                app_program(executable)
                    && !protected(running, atlas)
                    && match running.policy() {
                        Some("regular") => true,
                        Some("accessory") => !apple && !executable.starts_with("/System/"),
                        _ => false,
                    }
            }
        })
        .map(|running| Process {
            pid: running.pid(),
            executable: running.executable().unwrap_or("").to_owned(),
            name: running.name().unwrap_or("").to_owned(),
            protected: protected(running, atlas),
            within: None,
        })
        .collect()
}

/// The apps someone opened in `desktop` and left open, by name: what
/// `close --all` would quit.
pub(crate) fn left_open(apps: &AppList, desktop: &Desktop) -> Vec<String> {
    selected(apps, Closing::All, atlas_bundle_in(desktop).as_deref())
        .into_iter()
        .filter(|process| !process.protected)
        .map(|process| process.name)
        .collect()
}

/// The helper's `apps` reply as `atlas apps` shows it: apps with a Dock
/// icon and menu bar apps that are not part of macOS, unless `all`, with
/// `more` saying how many processes were left out.
pub fn listed(mut reply: Value, all: bool) -> Value {
    let Some(apps) = reply.get_mut("apps").and_then(Value::as_array_mut) else {
        return reply;
    };
    let before = apps.len();

    if !all {
        apps.retain(|app| {
            let executable = app["executable"].as_str().unwrap_or("");
            match app["policy"].as_str() {
                Some("regular") => true,
                Some("accessory") => {
                    !executable.is_empty()
                        && !executable.starts_with("/System/")
                        && !executable.starts_with("/usr/")
                }
                _ => false,
            }
        });
    }

    let more = before - apps.len();
    reply["more"] = json!(more);
    reply
}

#[cfg(test)]
#[path = "app_selection_tests.rs"]
mod tests;
