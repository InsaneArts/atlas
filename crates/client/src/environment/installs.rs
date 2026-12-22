//! Apps installed into the helper's `~/Applications` for a task, run inside
//! the helper by the environment worker. An install goes only where
//! nothing is, and is taken away only when it is still the exact copy
//! Atlas made: its recorded destination, its folder's node, mode and
//! owner, and a print of every entry inside it. Taking it away does not
//! delete it at once: it is moved, never over anything and never by
//! copying, into a holding folder of the install store's own, so a wrong
//! judgement can be undone by the person for [`HELD_FOR`]. Only then is it
//! deleted, while it is still the folder Atlas placed. A placed install is
//! registered with LaunchServices, so it opens by its name. A bundle
//! identifier or a name alone never selects anything, and files the app
//! writes outside its bundle are reported, never touched. Every record
//! change is written before the step it announces, so a worker cut short
//! is finished by the next request. A record this build cannot read is
//! never acted on: its install is kept as it is, and said to be
//! unreadable.
mod print;
mod processes;
#[cfg(test)]
#[path = "installs_tests.rs"]
mod tests;

use super::{
    reply::{
        InstallSeen, InstallState, Installed, InstalledApp, KeptReason, Outcome, Placed, Removal,
        RunningFrom, SideEffect, SideEffects, Unfinished,
    },
    *,
};
use atlas_core::{
    files::{Held, Lock, LockFile, lock_within},
    fs_move::{FileName, Moved, move_between},
    lenient::Lenient,
    time::now_ms,
};
pub(super) use print::{BundlePrint, Limits};
use print::{Unprinted, print_at};
pub(super) use processes::Looks;
use processes::{Runs, running_from};
use std::{cell::Cell, process::Command, time::Instant};

/// Where install records live in the helper's home.
const INSTALLS: &str = ".config/atlas/installs";
/// Where installs go, in the helper's home.
const APPLICATIONS: &str = "Applications";
/// Where installs taken away are held, in the install store: each in a
/// private folder of its own, named by its install ID.
const HELD: &str = "held";
/// The file of an install's folder that keeps its other names.
const NAMES: &str = "names.json";
/// Only a move to the extensionless holding layout needs a new record
/// version. Earlier builds must leave such moves and their pruning alone.
const BUNDLE_LAYOUT: u32 = 2;
/// How many days an install taken away is held before it is deleted.
pub const HELD_DAYS: u64 = 7;
/// [`HELD_DAYS`], as a duration.
const HELD_FOR: Duration = Duration::from_secs(HELD_DAYS * 24 * 60 * 60);
/// LaunchServices' own tool, which registers an app for the account that
/// runs it: the helper, here. No safe binding of `LSRegisterURL` exists.
const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/\
                          LaunchServices.framework/Support/lsregister";
/// How long the store's lock that looks held is tried again, as
/// [`lock_within`] says.
const LOCK_PATIENCE: Duration = Duration::from_millis(250);
/// How long registering one install with LaunchServices may take.
const REGISTERING: Duration = Duration::from_secs(10);
/// The most installs one read asks about.
pub(crate) const ASKED: usize = 64;
/// How long one read may spend printing installs to say whether each is
/// unchanged; past it, the rest are said to be unknown.
const READ_PRINTS: Duration = Duration::from_secs(10);
/// Where an app keeps what it writes outside its bundle, by its bundle
/// identifier: each folder, and what follows the identifier in its name.
const SIDE_EFFECTS: [(&str, &str); 6] = [
    ("Library/Preferences", ".plist"),
    ("Library/Application Support", ""),
    ("Library/Caches", ""),
    ("Library/Containers", ""),
    ("Library/HTTPStorages", ""),
    ("Library/Saved Application State", ".savedState"),
];

/// One install Atlas made, as the helper keeps it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Install {
    pub(crate) version: u32,
    pub(crate) id: String,
    /// The bundle's file name, under [`APPLICATIONS`].
    pub(crate) name: String,
    pub(crate) phase: InstallPhase,
    /// Whether anything was at the destination before. Atlas refuses to
    /// install over anything, so an install it made always says false.
    pub(crate) existed: bool,
    pub(crate) bundle_id: Option<String>,
    pub(crate) version_string: Option<String>,
    /// The main executable's file name, as the bundle said when installed.
    #[serde(default)]
    pub(crate) executable: Option<String>,
    pub(crate) print: Option<BundlePrint>,
    /// Whether [`APPLICATIONS`] was made for this install; it is never
    /// removed.
    pub(crate) made_folder: bool,
    /// Which files keyed by the bundle identifier existed at install time.
    pub(crate) before: BTreeMap<String, bool>,
    /// Why it was kept, once it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) kept: Option<KeptReason>,
    /// When it was held, in milliseconds since 1970, once it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) held_at: Option<u64>,
}

impl Install {
    fn app(&self) -> &str {
        self.name.strip_suffix(".app").unwrap_or(&self.name)
    }

    /// A new move records its layout before touching the bundle. Finishing
    /// an interrupted move retains the layout chosen by its original writer.
    fn set_phase(&mut self, phase: InstallPhase) {
        self.version = match phase {
            InstallPhase::Holding => BUNDLE_LAYOUT,
            InstallPhase::Held => self.version,
            InstallPhase::Copying
            | InstallPhase::Placing
            | InstallPhase::Installed
            | InstallPhase::Kept
            | InstallPhase::Removed => 1,
        };
        self.phase = phase;
    }

    /// Launch Services can register a moved .app again after an explicit
    /// unregister. Keep the original name in the record, away from discovery.
    /// Recover and prune older moves at their original .app paths.
    fn held_name(&self) -> &str {
        if self.version == BUNDLE_LAYOUT {
            "bundle"
        } else {
            &self.name
        }
    }

    /// Both the helper's Applications and our bundle must still be the
    /// real, protected directories. A symlink can lead to the same inode.
    fn in_applications(&self, home: &Path) -> Option<fs::File> {
        let parent = home.join(APPLICATIONS);
        installation_parent(&directory(&parent, false).ok()??).ok()?;
        let folder = directory(&parent.join(&self.name), false).ok()??;
        self.owns(&folder.metadata().ok()?).then_some(folder)
    }

    fn owns(&self, metadata: &fs::Metadata) -> bool {
        metadata.is_dir()
            && self
                .print
                .as_ref()
                .is_some_and(|print| node(metadata) == print.root)
    }
}

/// How far an install, or taking it away, got.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum InstallPhase {
    /// Being copied into the store's staging folder.
    Copying,
    /// Printed, and being moved into place.
    Placing,
    Installed,
    /// Checked to be the copy Atlas made, and being moved into its folder
    /// among the held installs.
    Holding,
    /// Among the held installs, until it has been held for [`HELD_FOR`].
    Held,
    /// Nothing of it is left: it was never placed, or it was deleted once
    /// it had been held long enough.
    Removed,
    /// Left in place on purpose: it changed, something else is there, or
    /// it could not be moved aside without copying.
    Kept,
}

impl InstallPhase {
    /// Whether the bundle may stand at its destination.
    fn placed(self) -> bool {
        match self {
            Self::Placing | Self::Installed | Self::Holding => true,
            Self::Copying | Self::Held | Self::Removed | Self::Kept => false,
        }
    }
}

/// Remove only the optional final app extension.
pub(crate) fn stem(app: &str) -> &str {
    match app.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("app") => stem,
        _ => app,
    }
}

impl InstallState {
    pub(crate) fn matches(&self, name: &str) -> bool {
        use atlas_core::name::same_text;
        let named = |label: &str| same_text(name, label) || same_text(stem(name), label);
        self.recorded.as_ref().is_some_and(|app| {
            named(&app.app)
                || app
                    .bundle_id
                    .as_deref()
                    .is_some_and(|id| id.eq_ignore_ascii_case(name))
        }) || self.aliases.iter().flatten().any(|alias| named(alias))
    }

    /// A task label alone is never launch authority. Check the original
    /// folder, program and contents under the verified helper home.
    pub(crate) fn launch_path(&self, home: &Path) -> Option<&str> {
        let recorded = &self.recorded.as_ref()?.app;
        let placed = self.placed.as_ref()?;
        let file = format!("{recorded}.app");
        if self.phase != Lenient::Known(InstallSeen::Recorded(InstallPhase::Installed))
            || !self.verified()
            || !placed.present
            || placed.unchanged != Some(true)
            || !placed.unproven().is_empty()
            || !bundle_name(&file)
            || !home.is_absolute()
            || placed.path.as_os_str() != home.join(APPLICATIONS).join(file).as_os_str()
        {
            return None;
        }
        FileName::new(placed.executable.as_deref()?)?;
        placed.path.to_str()
    }
}

/// What the store holds for one install ID.
enum Found {
    Missing,
    /// A record this build cannot read: never acted on.
    Unreadable,
    Record(Box<Install>),
}

/// The install store in `home`, locked: exclusively to change it, shared
/// to read it. None when reading a store that was never made.
struct Store {
    path: PathBuf,
    _lock: Option<LockFile>,
    /// Whether this request has written a record yet, so a failure after
    /// it is said as one to finish, never as a refusal.
    changed: Cell<bool>,
}

impl Store {
    fn open(home: &Path, lock: Lock) -> Result<Option<Self>> {
        let path = home.join(INSTALLS);
        let opened = open_store(&path, lock, |file| {
            lock_within(file, lock, LOCK_PATIENCE).map_err(|Held(cause)| {
                problem("Another install in the helper is running").with_source(cause)
            })
        })?;
        Ok(opened.map(|lock| Self {
            path,
            _lock: lock,
            changed: Cell::new(false),
        }))
    }

    fn folder(&self, id: &str) -> PathBuf {
        self.path.join(format!("install-{id}"))
    }

    /// The record of install `id`. One that is there but does not read as
    /// this build writes it, of any version, is unreadable, and is left
    /// exactly as it is.
    fn load(&self, id: &str) -> Found {
        if validate_id(id).is_err() {
            return Found::Unreadable;
        }
        let path = self.folder(id).join("record.json");
        if fs::symlink_metadata(&path)
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
        {
            return Found::Missing;
        }
        let install = read_limited(&path, MAX_RECORD)
            .and_then(|bytes| decode::<Install>(&bytes))
            .ok()
            .filter(|install| {
                install.id == id
                    && bundle_name(&install.name)
                    && (install.version == 1
                        || (install.version == BUNDLE_LAYOUT
                            && matches!(install.phase, InstallPhase::Holding | InstallPhase::Held)))
            });
        match install {
            Some(install) => Found::Record(Box::new(install)),
            None => Found::Unreadable,
        }
    }

    fn save(&self, install: &Install) -> Result<()> {
        let folder = self.folder(&install.id);
        private_directory(&folder)?;
        self.changed.set(true);
        atomic_write(
            &folder.join("record.json"),
            &serde_json::to_vec(install)?,
            0o600,
        )
    }

    /// Keep the bundle and display names install `id` came with that its
    /// file name does not say, so it is still known by them once moved or
    /// changed. Beside the record, which earlier builds must still read.
    fn save_names(&self, id: &str, names: &[String]) -> Result<()> {
        if names.is_empty() {
            return Ok(());
        }
        let path = self.folder(id).join(NAMES);
        atomic_write(&path, &serde_json::to_vec(names)?, 0o600)
    }

    /// The names [`Self::save_names`] kept, when there are any that read.
    fn names(&self, id: &str) -> Option<Vec<String>> {
        let bytes = read_limited(&self.folder(id).join(NAMES), MAX_RECORD).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// The install's own staging folder, made when missing.
    fn staging(&self, id: &str) -> Result<(PathBuf, fs::File)> {
        let path = self.folder(id).join("staging");
        let folder = private_directory(&path)?;
        Ok((path, folder))
    }

    /// The folder every held install is in, private to the helper and made
    /// when missing.
    fn holding(&self) -> Result<fs::File> {
        private_directory(&self.path.join(HELD))
    }

    /// Install `id`'s own folder among the held ones, private to the
    /// helper and made when missing.
    fn hold_folder(&self, id: &str) -> Result<fs::File> {
        private_directory(&self.path.join(HELD).join(id))
    }

    /// Where install `record` is once held.
    fn held_path(&self, record: &Install) -> PathBuf {
        self.path
            .join(HELD)
            .join(&record.id)
            .join(record.held_name())
    }

    /// A recovery may infer absence only through real private directories.
    fn held_entry(&self, record: &Install) -> Result<Option<fs::Metadata>> {
        let holding = self.path.join(HELD);
        for path in [&holding, &holding.join(&record.id)] {
            let Some(folder) = directory(path, false)? else {
                return Ok(None);
            };
            validate_private(&folder, true)?;
        }
        bundle_entry(&self.held_path(record))
    }

    /// Delete each install this store's records say was held at least
    /// [`HELD_FOR`] before `now` (milliseconds since 1970). Only an entry of
    /// the private holding folder that a record names as held is looked
    /// at, and it is deleted only while it is still the folder Atlas placed,
    /// by its recorded node; anything else there is left as it is. Best
    /// effort: what cannot be deleted now is tried again next time.
    fn prune(&self, now: u64) {
        let held_for = atlas_core::time::ms(HELD_FOR);
        let private = directory(&self.path.join(HELD), false)
            .ok()
            .flatten()
            .is_some_and(|folder| validate_private(&folder, true).is_ok());
        if !private {
            return;
        }
        let Ok(entries) = fs::read_dir(&self.path) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(|name| name.strip_prefix("install-")) else {
                continue;
            };
            let Found::Record(mut record) = self.load(id) else {
                continue;
            };
            let due = record
                .held_at
                .is_some_and(|held_at| now.saturating_sub(held_at) >= held_for);
            if record.phase == InstallPhase::Held && due {
                let _ = self.delete_held(&mut record);
            }
        }
    }

    /// Delete held install `record` while its folder among the held ones
    /// is still the one Atlas placed, and say it is removed once nothing of
    /// it is left there.
    fn delete_held(&self, record: &mut Install) -> Result<()> {
        if record.print.is_none() {
            return Ok(());
        }
        let folder = self.path.join(HELD).join(&record.id);
        let Some(own) = directory(&folder, false)? else {
            return self.removed(record);
        };
        validate_private(&own, true)?;
        let held = self.held_path(record);
        match fs::symlink_metadata(&held) {
            Ok(metadata) if record.owns(&metadata) => delete(&held)?,
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let _ = fs::remove_dir(&folder);
        self.removed(record)
    }

    /// Say nothing of install `record` is left.
    fn removed(&self, record: &mut Install) -> Result<()> {
        record.set_phase(InstallPhase::Removed);
        self.save(record)
    }
}

/// Only genuine absence can settle an interrupted move.
fn bundle_entry(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Register the app at `path` with LaunchServices for the account this
/// runs as, so it opens by its name at once. Whether it was.
fn register(path: &Path) -> bool {
    launch_services(path, "-f")
}

/// Unregister the app at `path` from LaunchServices for the account this
/// runs as. This is best effort. macOS can rediscover a moved .app.
fn unregister(path: &Path) -> bool {
    launch_services(path, "-u")
}

/// Run LaunchServices' own tool with `flag` on the app at `path`, and say
/// whether it succeeded in time.
fn launch_services(path: &Path, flag: &str) -> bool {
    let mut command = Command::new(LSREGISTER);
    command.arg(flag).arg(path);
    atlas_core::bounded::output(&mut command, REGISTERING)
        .is_ok_and(|output| output.status.success())
}

/// Whether `name` is a bundle's plain file name: `NAME.app`, not hidden.
fn bundle_name(name: &str) -> bool {
    name.len() > 4
        && name.len() <= 255
        && name.ends_with(".app")
        && !name.starts_with('.')
        && FileName::new(name).is_some()
        && !name.contains('\n')
}

/// Refuse an install before anything changes, as the person reads it.
fn refused(message: impl Into<String>) -> Error {
    Error::new(Code::Input, message)
}

/// `name` as a file name, which every recorded name is.
fn file_name(name: &str) -> Result<FileName> {
    FileName::new(name).ok_or_else(|| problem("Invalid file name"))
}

/// Remove `path` and everything in it; absence is success, any other
/// failure is said, so nothing is taken for gone that is not.
fn delete(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// Install the bundle at `source` (a path the helper can read) as
/// `~/Applications/NAME` for install `id`: copied into the store, printed,
/// then moved into place only where nothing is, and registered with
/// LaunchServices. A refusal before anything changed is an error; a
/// failure after is a reply that says the install must be finished, which
/// removing it by its ID does.
pub(super) fn install(
    home: &Path,
    id: &str,
    source: &Path,
    name: &str,
    guard: &impl Fn() -> Result<()>,
) -> Result<Value> {
    install_moving(home, id, source, name, guard, &move_between, &register)
}

/// What registers a placed app with LaunchServices, or unregisters a held
/// one, saying whether it did; tests stand in for it, so nothing they make
/// is registered or unregistered.
type Registrar<'a> = &'a dyn Fn(&Path) -> bool;

/// [`install`], moving with `mover` and registering with `registrar`.
fn install_moving(
    home: &Path,
    id: &str,
    source: &Path,
    name: &str,
    guard: &impl Fn() -> Result<()>,
    mover: Mover,
    registrar: Registrar,
) -> Result<Value> {
    validate_id(id)?;
    if !bundle_name(name) || !source.is_absolute() {
        return Err(refused(
            "Atlas installs an app bundle, NAME.app, by its path",
        ));
    }
    guard()?;

    let store =
        Store::open(home, Lock::Exclusive)?.ok_or_else(|| problem("Missing install store"))?;
    if !matches!(store.load(id), Found::Missing) {
        return Err(refused("An install with this ID was already made"));
    }
    let applications = home.join(APPLICATIONS);
    let folder = directory(&applications, false)
        .map_err(|_| refused("The helper's Applications is not a folder Atlas may install into"))?;
    if let Some(folder) = &folder {
        installation_parent(folder).map_err(|_| {
            refused("The helper's Applications is not a folder only the helper can change")
        })?;
    }
    let destination = applications.join(name);
    if fs::symlink_metadata(&destination).is_ok() {
        return Err(refused(format!(
            "The helper already has Applications/{name}. Atlas never installs over an app it \
             did not install; open that one, or ask the person."
        )));
    }
    if !fs::symlink_metadata(source).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(refused(
            "The app to install is not a folder the helper can read",
        ));
    }

    let mut record = Install {
        version: 1,
        id: id.to_owned(),
        name: name.to_owned(),
        phase: InstallPhase::Copying,
        existed: false,
        bundle_id: None,
        version_string: None,
        executable: None,
        print: None,
        made_folder: false,
        before: BTreeMap::new(),
        kept: None,
        held_at: None,
    };
    store.save(&record)?;

    let placed = place(home, &store, &mut record, source, guard, mover);
    if guard().is_ok() {
        store.prune(now_ms());
    }
    match placed {
        // Registered so `open --app NAME` finds it; one LaunchServices did
        // not take is still installed, and opens by its path.
        Ok(Placing::Installed) => Ok(json!(Installed {
            ok: true,
            installed: true,
            install_id: id.to_owned(),
            app: record.app().to_owned(),
            registered: record.in_applications(home).is_some()
                && guard().is_ok()
                && registrar(&destination),
            path: destination,
            bundle_id: record.bundle_id,
            version: record.version_string,
        })),
        Ok(Placing::Refused(error)) => Err(error),
        Err(error) => Ok(unfinished(id, &record, &error)),
    }
}

/// The reply to a request that changed the helper and then failed: one to
/// finish, never a refusal.
fn unfinished(id: &str, record: &Install, error: &Error) -> Value {
    json!(Unfinished {
        ok: false,
        install_id: id.to_owned(),
        phase: record.phase,
        error: error.error.clone(),
    })
}

/// How placing an install ended.
enum Placing {
    Installed,
    /// Refused, with nothing left of it but its record, which says removed.
    Refused(Error),
}

fn place(
    home: &Path,
    store: &Store,
    record: &mut Install,
    source: &Path,
    guard: &impl Fn() -> Result<()>,
    mover: Mover,
) -> Result<Placing> {
    let (staging, staging_folder) = store.staging(&record.id)?;
    let staged = staging.join(&record.name);
    let give_up = |record: &mut Install, error: Error| -> Result<Placing> {
        delete(&staging)?;
        store.removed(record)?;
        Ok(Placing::Refused(error))
    };

    guard()?;
    let copied = atlas_core::bounded::output(
        Command::new("/usr/bin/ditto")
            .arg("--noacl")
            .arg(source)
            .arg(&staged),
        atlas_core::bounded::COPY,
    );
    match copied {
        // ditto can skip a folder it cannot read, report it and still exit 0.
        Ok(copied) if copied.status.success() && copied.stderr.is_empty() => {}
        Ok(_) => {
            return give_up(
                record,
                refused("The helper could not copy that app; check it can be read"),
            );
        }
        // A copy cut short at its deadline leaves part of the app staged.
        Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
            return give_up(
                record,
                refused("The helper could not copy that app in time"),
            );
        }
        Err(error) => return Err(error.into()),
    }

    note_bundle(record, &staged);
    let staged_folder = directory(&staged, false)?.ok_or_else(|| problem("The copy is missing"))?;
    let print = match print_at(
        &staged_folder,
        record.executable.as_deref(),
        Limits::default(),
    ) {
        Ok(print) => print,
        Err(unprinted) => return give_up(record, print::refusal(unprinted)),
    };
    if let Some(bundle_id) = &record.bundle_id {
        record.before = side_effects(home, bundle_id).into_iter().collect();
    }
    let mut names = print::aliases(&staged_folder).unwrap_or_default();
    names.retain(|name| !atlas_core::name::same_text(name, record.app()));
    store.save_names(&record.id, &names)?;
    record.print = Some(print);
    record.set_phase(InstallPhase::Placing);
    store.save(record)?;

    let applications = home.join(APPLICATIONS);
    let folder = match directory(&applications, false)? {
        Some(folder) => folder,
        None => {
            let folder = create_private_directory(&applications)?;
            record.made_folder = true;
            store.save(record)?;
            folder
        }
    };
    installation_parent(&folder)?;

    guard()?;
    let name = file_name(&record.name)?;
    match mover(&staging_folder, &name, &folder, &name) {
        Ok(Moved::Synced) => {}
        // Moved, but not written through: the record stays placing, with
        // the print that proves the bundle at the destination is this one,
        // until a removal finds it there and takes it away.
        Ok(Moved::Unsynced(error)) => return Err(error.into()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            return give_up(
                record,
                refused(format!(
                    "Something arrived at the helper's Applications/{} while Atlas was \
                     installing; it was left alone",
                    record.name
                )),
            );
        }
        Err(error) => return Err(error.into()),
    }

    record.set_phase(InstallPhase::Installed);
    store.save(record)?;
    delete(&staging)?;
    Ok(Placing::Installed)
}

/// Note in `record` what the bundle `staged` says of itself.
fn note_bundle(record: &mut Install, staged: &Path) {
    let plist = staged.join("Contents/Info.plist");
    let value = |key: &str| bundle_value(&plist, key);
    record.bundle_id = value("CFBundleIdentifier").filter(|id| plain_identifier(id));
    record.version_string = match (
        value("CFBundleShortVersionString"),
        value("CFBundleVersion"),
    ) {
        (Some(short), Some(build)) if short != build => Some(format!("{short} ({build})")),
        (Some(short), _) => Some(short),
        (None, build) => build,
    };
    record.executable = value("CFBundleExecutable").filter(|name| FileName::new(name).is_some());
}

/// Whether `id` is a bundle identifier of `A-Z a-z 0-9 . -` only, as files
/// keyed by it may be looked for.
fn plain_identifier(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 255
        && !id.starts_with('.')
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
}

/// One string `plist` holds at `key`, by plutil.
fn bundle_value(plist: &Path, key: &str) -> Option<String> {
    let output = atlas_core::bounded::output(
        Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(plist),
        atlas_core::bounded::FILE,
    )
    .ok()?;
    let value = String::from_utf8(output.stdout).ok()?;
    let value = value.trim();
    (output.status.success() && !value.is_empty() && value.len() <= 255).then(|| value.to_owned())
}

/// Which of the files an app with bundle identifier `id` keeps outside its
/// bundle exist now, each by its path in `home`. Each is looked at without
/// following a link, and none is opened.
fn side_effects(home: &Path, id: &str) -> Vec<(String, bool)> {
    SIDE_EFFECTS
        .iter()
        .map(|(folder, suffix)| {
            let path = format!("{folder}/{id}{suffix}");
            let exists = fs::symlink_metadata(home.join(&path)).is_ok();
            (path, exists)
        })
        .collect()
}

/// Take install `id` away, into its own folder among the held installs,
/// when it is still the exact copy Atlas made and nothing in the helper
/// runs from it, and unregister it there from LaunchServices. Anything
/// else is kept and said. One cut short is finished, every check made
/// again first; a failure after anything changed is a reply to finish,
/// never a refusal. Installs held for [`HELD_FOR`] are deleted after.
pub(super) fn remove(
    home: &Path,
    id: &str,
    guard: &impl Fn() -> Result<()>,
    looks: &Looks,
) -> Result<Value> {
    remove_moving(home, id, guard, looks, &move_between, &volume, &unregister)
}

/// What moves an entry between two folders; tests stand in for it to cut
/// a move short.
type Mover<'a> = &'a dyn Fn(&fs::File, &FileName, &fs::File, &FileName) -> std::io::Result<Moved>;

/// What says which volume a folder is on; tests stand in for it to put
/// the holding folder on another.
type Volume<'a> = &'a dyn Fn(&fs::File) -> std::io::Result<u64>;

/// The volume the open `folder` is on.
fn volume(folder: &fs::File) -> std::io::Result<u64> {
    Ok(folder.metadata()?.dev())
}

/// [`remove`], moving with `mover`, telling volumes apart by `volume` and
/// unregistering with `unregistrar`.
fn remove_moving(
    home: &Path,
    id: &str,
    guard: &impl Fn() -> Result<()>,
    looks: &Looks,
    mover: Mover,
    volume: Volume,
    unregistrar: Registrar,
) -> Result<Value> {
    validate_id(id)?;
    guard()?;
    if directory(&home.join(INSTALLS), false)?.is_none() {
        return Ok(removal(id, &Outcome::AlreadyGone, None, home));
    }
    let store =
        Store::open(home, Lock::Exclusive)?.ok_or_else(|| problem("Missing install store"))?;
    let removing = Removing {
        home,
        store: &store,
        guard,
        looks,
        mover,
        volume,
        unregistrar,
    };
    let reply = removing.by_id(id);
    if guard().is_ok() {
        store.prune(now_ms());
    }
    reply
}

/// One removal: where, through which store, under which guard, seeing the
/// helper's processes through `looks`, moving with `mover`, telling
/// volumes apart by `volume` and unregistering with `unregistrar`.
struct Removing<'a, G> {
    home: &'a Path,
    store: &'a Store,
    guard: &'a G,
    looks: &'a Looks<'a>,
    mover: Mover<'a>,
    volume: Volume<'a>,
    unregistrar: Registrar<'a>,
}

impl<G: Fn() -> Result<()>> Removing<'_, G> {
    /// Take install `id` away as its record says, and the reply.
    fn by_id(&self, id: &str) -> Result<Value> {
        let mut record = match self.store.load(id) {
            Found::Missing => return Ok(removal(id, &Outcome::AlreadyGone, None, self.home)),
            Found::Unreadable => {
                let unreadable = Outcome::Kept {
                    reason: KeptReason::Unreadable,
                };
                return Ok(removal(id, &unreadable, None, self.home));
            }
            Found::Record(record) => *record,
        };
        match self.recorded(&mut record) {
            Ok(outcome) => Ok(removal(id, &outcome, Some(&record), self.home)),
            Err(error) if self.store.changed.get() => Ok(unfinished(id, &record, &error)),
            Err(error) => Err(error),
        }
    }

    fn destination(&self, record: &Install) -> PathBuf {
        self.home.join(APPLICATIONS).join(&record.name)
    }

    fn recorded(&self, record: &mut Install) -> Result<Outcome> {
        match record.phase {
            InstallPhase::Removed => Ok(Outcome::AlreadyGone),
            InstallPhase::Held => self.held(record),
            InstallPhase::Kept => Ok(Outcome::Kept {
                reason: match record.kept {
                    Some(reason @ (KeptReason::Replaced | KeptReason::OtherVolume)) => reason,
                    Some(KeptReason::Unreadable | KeptReason::Changed) | None => {
                        KeptReason::Changed
                    }
                },
            }),
            InstallPhase::Copying => self.unplaced(record),
            InstallPhase::Holding => self.finish_holding(record),
            InstallPhase::Placing | InstallPhase::Installed => self.in_place(record),
        }
    }

    /// An install never placed: what it staged (Atlas's own copy, made
    /// for this install alone) goes, and it is removed.
    fn unplaced(&self, record: &mut Install) -> Result<Outcome> {
        delete(&self.store.folder(&record.id).join("staging"))?;
        self.store.removed(record)?;
        Ok(Outcome::AlreadyGone)
    }

    /// The bundle at its destination: checked to be the copy Atlas made
    /// and in use by nothing, then moved into its own folder among the held
    /// installs, which must be on the same volume as Applications.
    fn in_place(&self, record: &mut Install) -> Result<Outcome> {
        let destination = self.destination(record);
        let Some(print) = record.print.clone() else {
            return self.keep(record, KeptReason::Changed);
        };
        let metadata = if let Some(parent) = directory(&self.home.join(APPLICATIONS), false)? {
            installation_parent(&parent)?;
            bundle_entry(&destination)?
        } else {
            None
        };
        if record.phase == InstallPhase::Placing
            && metadata.as_ref().is_none_or(|entry| !record.owns(entry))
        {
            return self.unplaced(record);
        }
        let Some(metadata) = metadata else {
            self.store.removed(record)?;
            return Ok(Outcome::AlreadyGone);
        };
        if !record.owns(&metadata) {
            return self.keep(record, KeptReason::Replaced);
        }
        if !same_print(&destination, record, &print) {
            return self.keep(record, KeptReason::Changed);
        }
        let processes = (self.looks.processes)()?;
        if !running_from(
            self.looks,
            &processes,
            &destination,
            record.bundle_id.as_deref(),
        )
        .is_empty()
        {
            return Ok(Outcome::InUse);
        }

        let applications = self.applications()?;
        if (self.volume)(&self.store.holding()?)? != (self.volume)(&applications)? {
            return self.keep(record, KeptReason::OtherVolume);
        }
        record.set_phase(InstallPhase::Holding);
        self.store.save(record)?;
        (self.guard)()?;
        let folder = self.store.hold_folder(&record.id)?;
        let name = file_name(&record.name)?;
        let held = file_name(record.held_name())?;
        match (self.mover)(&applications, &name, &folder, &held) {
            Ok(Moved::Synced) => self.held(record),
            // Moved, but not written through: the record says holding, so
            // the next removal finds it held and is done.
            Ok(Moved::Unsynced(error)) => Err(error.into()),
            Err(error) => {
                // Nothing moved: the bundle is where it was.
                record.set_phase(InstallPhase::Installed);
                self.store.save(record)?;
                if error.raw_os_error() == Some(libc::EXDEV) {
                    return self.keep(record, KeptReason::OtherVolume);
                }
                Err(error.into())
            }
        }
    }

    /// A move aside cut short: done when the install's folder among the
    /// held ones holds the folder Atlas placed; never begun when it does
    /// not, and the bundle is then checked again from the start where it
    /// was placed, and is already gone when it is not there either.
    fn finish_holding(&self, record: &mut Install) -> Result<Outcome> {
        if self
            .store
            .held_entry(record)?
            .is_some_and(|metadata| record.owns(&metadata))
        {
            return self.held(record);
        }
        record.set_phase(InstallPhase::Installed);
        self.store.save(record)?;
        self.in_place(record)
    }

    /// LaunchServices follows a moved bundle. Ask it to forget the held
    /// copy on every removal, verifying the private folder and bundle
    /// again before doing so. A retry never extends the retention period.
    fn held(&self, record: &mut Install) -> Result<Outcome> {
        let held_path = self.store.held_path(record);
        match self.store.held_entry(record)? {
            Some(metadata) if record.owns(&metadata) => {}
            Some(_) => return self.keep(record, KeptReason::Replaced),
            None => {
                self.store.removed(record)?;
                return Ok(Outcome::AlreadyGone);
            }
        }
        (self.guard)()?;
        // The move is complete even if LaunchServices is unavailable.
        let _ = (self.unregistrar)(&held_path);
        if record.phase != InstallPhase::Held {
            record.set_phase(InstallPhase::Held);
            record.held_at = Some(now_ms());
            self.store.save(record)?;
        }
        Ok(Outcome::Held { held_path })
    }

    fn applications(&self) -> Result<fs::File> {
        let folder = directory(&self.home.join(APPLICATIONS), false)?
            .ok_or_else(|| problem("The helper's Applications disappeared"))?;
        installation_parent(&folder)?;
        Ok(folder)
    }

    /// Keep the install for `reason`, and say so from now on.
    fn keep(&self, record: &mut Install, reason: KeptReason) -> Result<Outcome> {
        record.set_phase(InstallPhase::Kept);
        record.kept = Some(reason);
        self.store.save(record)?;
        Ok(Outcome::Kept { reason })
    }
}

/// Whether the bundle at `path` prints as `print`; one that cannot be
/// printed in full is never taken for unchanged.
fn same_print(path: &Path, record: &Install, print: &BundlePrint) -> bool {
    directory(path, false)
        .ok()
        .flatten()
        .and_then(|folder| print_at(&folder, record.executable.as_deref(), Limits::default()).ok())
        .is_some_and(|now| now == *print)
}

/// The reply to taking an install away: what became of the bundle, and,
/// apart from it, which files keyed by its identifier exist now and
/// whether each existed when it was installed. Those are never touched.
fn removal(id: &str, outcome: &Outcome, record: Option<&Install>, home: &Path) -> Value {
    let side_effects = record.and_then(|record| {
        let bundle_id = record.bundle_id.as_ref()?;
        let kept = side_effects(home, bundle_id)
            .into_iter()
            .filter(|(_, exists)| *exists)
            .map(|(path, _)| SideEffect {
                existed_before: record.before.get(&path).copied().unwrap_or(false),
                path,
            })
            .collect();
        Some(SideEffects { kept })
    });
    let removal = Removal {
        ok: true,
        install_id: id.to_owned(),
        outcome: outcome.clone(),
        app: record.map(|record| record.app().to_owned()),
        side_effects,
    };
    json!(removal)
}

/// How each of `ids` stands, read only. Where an install is, and what
/// runs from it, is said only while its destination holds the exact folder
/// Atlas placed there; whether it is unchanged is said while printing it
/// fits in [`READ_PRINTS`], else it is unknown. A process running from a
/// translocated copy macOS cannot trace to it is said apart, as one that
/// may be its own.
pub(super) fn states(
    home: &Path,
    ids: &[String],
    launch: Option<&str>,
    guard: &impl Fn() -> Result<()>,
    looks: &Looks,
) -> Result<Value> {
    guard()?;
    if ids.len() > ASKED {
        return Err(problem("Too many installs were asked about"));
    }
    for id in ids {
        validate_id(id)?;
    }
    let store = Store::open(home, Lock::Shared)?;
    let running = if ids.is_empty() {
        Vec::new()
    } else {
        (looks.processes)()?
    };
    let until = Instant::now() + READ_PRINTS;

    let listed: Vec<InstallState> = ids
        .iter()
        .map(|id| state_of(home, store.as_ref(), id, looks, &running, until, launch))
        .collect();
    Ok(json!({"ok": true, "installs": listed}))
}

/// How install `id` stands: what its record says and, while its destination
/// holds the exact folder Atlas placed, what [`states`] says of it there.
fn state_of(
    home: &Path,
    store: Option<&Store>,
    id: &str,
    looks: &Looks,
    running: &[(u32, String)],
    until: Instant,
    launch: Option<&str>,
) -> InstallState {
    let record = match store.map(|store| store.load(id)) {
        None | Some(Found::Missing) => return InstallState::of(id, InstallSeen::Missing, None),
        Some(Found::Unreadable) => {
            return InstallState::of(id, InstallSeen::Unreadable, Some(false));
        }
        Some(Found::Record(record)) => *record,
    };
    let mut said = InstallState {
        recorded: Some(InstalledApp {
            app: record.app().to_owned(),
            bundle_id: record.bundle_id.clone(),
        }),
        ..InstallState::of(id, InstallSeen::Recorded(record.phase), Some(false))
    };
    if launch.is_some() {
        said.aliases = store.and_then(|store| store.names(id));
    }
    let destination = home.join(APPLICATIONS).join(&record.name);
    let Some(print) = record.print.as_ref().filter(|_| record.phase.placed()) else {
        return said;
    };
    let Some(folder) = record.in_applications(home) else {
        return said;
    };
    if let Some(name) = launch {
        if let Some(now) = print::aliases(&folder) {
            said.aliases.get_or_insert_default().extend(now);
        }
        if !said.matches(name) {
            return said;
        }
    }

    let limits = Limits {
        until: Some(until),
        ..Limits::default()
    };
    let unchanged = match print_at(&folder, record.executable.as_deref(), limits) {
        Ok(now) => Some(now == *print),
        Err(Unprinted::TooSlow) => None,
        Err(Unprinted::TooLarge | Unprinted::Unreadable(_)) => Some(false),
    };
    let (mut processes, mut unproven) = (Vec::new(), Vec::new());
    for (pid, executable, runs) in
        running_from(looks, running, &destination, record.bundle_id.as_deref())
    {
        let listed = match runs {
            Runs::From => &mut processes,
            Runs::Maybe => &mut unproven,
        };
        listed.push(RunningFrom { pid, executable });
    }
    said.verified = Some(true);
    said.placed = Some(Placed {
        executable: print.executable.as_ref().and(record.executable.clone()),
        path: destination,
        root: print.root.clone(),
        present: true,
        unchanged,
        processes: Some(processes),
        unproven: Some(unproven),
    });
    said
}
