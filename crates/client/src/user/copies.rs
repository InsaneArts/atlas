//! Copies of the person's apps and files for the helper to open, when the
//! helper cannot read the originals. Each copy lives in a folder of its own
//! under ROOT, private to this account apart from an inherited read-only
//! grant to the helper, and nothing there is ever replaced: a new copy gets
//! a new folder, so a running app's files never change under it.
use crate::handoff::{
    ClosedApps, Copied, Copies, CopyRemoval, Failed, Handed, Removed, Target, folder_token,
    refuse_targets, runs_from,
};
use crate::{
    app_selection::{bundle_of, close_command},
    client::{AppRow, Client, RUN_TIMEOUT, Run},
    host_session::{HostSession, Key},
    task::{Claims, Owned, State},
};
use atlas_control::Ownership;
use atlas_core::{
    error::{Code, Error, Result},
    files::Token,
    name::same_text,
    transport::run_output,
};
use nix::{
    errno::Errno,
    fcntl::{OFlag, openat},
    sys::stat::Mode,
};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Duration,
};

/// Where the copies live.
pub const ROOT: &str = "/Users/Shared/Atlas/Open";

/// How long a copy is kept once nothing of its name runs in the helper.
const KEEP: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn problem(message: impl Into<String>) -> Error {
    Error::new(Code::Io, message)
}

/// Whether `path` is a real folder (never a link) owned by this account and
/// writable by nobody else.
fn private_folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| private_metadata(&metadata))
}

fn private_metadata(metadata: &fs::Metadata) -> bool {
    metadata.is_dir()
        && metadata.uid() == nix::unistd::getuid().as_raw()
        && metadata.mode() & 0o022 == 0
}

/// ROOT, made and checked before every use: its parent and itself must be
/// this account's own folders, and only the helper is let in, read-only.
fn root(helper: u32) -> Result<PathBuf> {
    let root = PathBuf::from(ROOT);
    let parent = root.parent().unwrap_or(Path::new("/"));
    if !private_folder(parent) {
        return Err(problem(format!(
            "{} is not Atlas's own folder. Run atlas init.",
            parent.display()
        )));
    }

    match fs::DirBuilder::new().mode(0o700).create(&root) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(Error::writing(&root, error)),
    }

    if !private_folder(&root) {
        return Err(problem(format!(
            "{ROOT} is not a private folder of this account; remove it and try again"
        )));
    }

    fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;

    let not_found = || Error::new(Code::Identity, "The helper account was not found");
    let account = nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(helper))
        .map_err(|cause| not_found().with_source(cause))?
        .ok_or_else(not_found)?;

    // The grant is set once; it is replaced only when it names someone else,
    // so the helper is never shut out of copies it is using.
    if !granted(&root, &account.name) {
        let grant = format!(
            "{} allow list,search,readattr,readextattr,readsecurity,read,execute,file_inherit,directory_inherit",
            account.name
        );
        for args in [vec!["-N"], vec!["+a", grant.as_str()]] {
            quiet("/bin/chmod", &args, &root, atlas_core::bounded::FILE).map_err(|cause| {
                problem(format!("Could not let the helper into {ROOT}")).with_source(cause)
            })?;
        }
    }

    Ok(root)
}

/// Whether `folder`'s only access entry is the helper's inherited read grant.
fn granted(folder: &Path, account: &str) -> bool {
    let Ok(output) = atlas_core::bounded::output(
        Command::new("/bin/ls").arg("-lde").arg(folder),
        atlas_core::bounded::FILE,
    ) else {
        return false;
    };

    let listing = String::from_utf8_lossy(&output.stdout);
    let entries: Vec<&str> = listing
        .lines()
        .skip(1)
        .filter(|line| !line.trim().is_empty())
        .collect();

    // Exactly the read-only grant: on a folder, read and execute are listed
    // as list and search. Any other right (writing, deleting) disqualifies it.
    let expected = [
        "directory_inherit",
        "file_inherit",
        "list",
        "readattr",
        "readextattr",
        "readsecurity",
        "search",
    ];

    let Some(rights) = entries
        .first()
        .and_then(|entry| entry.split_once(&format!("user:{account} allow ")))
        .map(|(_, rights)| rights.trim())
    else {
        return false;
    };

    let mut rights: Vec<&str> = rights.split(',').map(str::trim).collect();
    rights.sort_unstable();

    entries.len() == 1 && rights == expected
}

/// Run a system tool on `path`, quietly, for `limit` at most, failing when
/// the tool does or takes longer.
fn quiet(tool: &str, args: &[&str], path: &Path, limit: Duration) -> Result<()> {
    let output = atlas_core::bounded::output(Command::new(tool).args(args).arg(path), limit)?;

    if output.status.success() {
        Ok(())
    } else {
        Err(problem(format!("{tool} failed on {}", path.display())))
    }
}

/// Which of `paths` the helper itself can open: readable, a folder it can
/// enter, and for an app, its executable too. The helper answers, so its
/// groups and access lists count, not just permission bits. It runs with a
/// run's usual limit under the ownership the caller holds.
async fn readable(client: &Client, _ownership: &Ownership, paths: &[PathBuf]) -> Result<Vec<bool>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }

    const CHECK: &str = r#"for p; do
  ok=1
  test -r "$p" || ok=0
  if [ -d "$p" ]; then
    test -x "$p" || ok=0
    case "$p" in *.app)
      exe=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$p/Contents/Info.plist" 2>/dev/null) || ok=0
      if [ -n "$exe" ]; then test -r "$p/Contents/MacOS/$exe" && test -x "$p/Contents/MacOS/$exe" || ok=0; else ok=0; fi
    esac
  fi
  echo "$ok"
done"#;

    let mut argv = vec![
        "/bin/sh".to_owned(),
        "-c".to_owned(),
        CHECK.to_owned(),
        "sh".to_owned(),
    ];
    argv.extend(paths.iter().map(|path| path.to_string_lossy().into_owned()));

    // Only reads: a failed check leaves nothing pending.
    let reply = client.run(argv, Run::inspect().within(RUN_TIMEOUT)).await?;
    let output = run_output(&reply, 65536).unwrap_or_default();
    let answers: Vec<bool> = String::from_utf8_lossy(&output)
        .lines()
        .map(|line| line.trim() == "1")
        .collect();
    if reply["exitCode"] != 0 || answers.len() != paths.len() {
        return Err(Error::new(
            Code::Input,
            "The helper could not check what it can read",
        ));
    }

    Ok(answers)
}

/// Which app the copies are opened with, by the names it may run as.
const OPENED_WITH: &str = ".opened-with";

/// The host session a copy folder was made for: its key, alone on a line.
const SESSION: &str = ".session";

/// [`crate::handoff::hand_over`] to the second login `login`, which shares this disk: it
/// opens in place what its account can read, and a copy, made in a folder
/// here that its account may read, of what it cannot.
pub(crate) async fn hand_over_to(
    client: &Client,
    login: &atlas_core::user::User,
    ownership: &Arc<Ownership>,
    targets: Vec<Target>,
    running: &[AppRow],
) -> Result<Handed> {
    let root_path = PathBuf::from(ROOT);
    let checks: Vec<PathBuf> = targets
        .iter()
        .filter_map(|target| match target {
            Target::Path(path) if !path.starts_with(&root_path) => Some(path.clone()),
            Target::Name(_) | Target::Path(_) => None,
        })
        .collect();
    let answers = readable(client, ownership, &checks).await?;

    let helper = login.uid;
    Handing {
        targets,
        answers,
        running: running.to_vec(),
        session: client.host_session.as_ref().map(HostSession::key).cloned(),
        claims: Claims::of(client),
    }
    .on_worker(ownership, move || root(helper), copy)
    .await
}

/// What [`crate::handoff::hand_over`] does here once the helper said what it can read,
/// owned so that it can go on by itself.
struct Handing {
    targets: Vec<Target>,
    /// Whether the helper can read each path outside ROOT, in order.
    answers: Vec<bool>,
    running: Vec<AppRow>,
    session: Option<Key>,
    claims: Claims,
}

impl Handing {
    /// [`Handing::locally`] on a blocking worker that holds `ownership`
    /// until the copies, their removal and their claims are all done, even
    /// when nobody waits for its answer any more.
    async fn on_worker(
        self,
        ownership: &Arc<Ownership>,
        prepare: impl FnOnce() -> Result<PathBuf> + Send + 'static,
        copy: impl FnMut(&Path, &Path, &Token) -> Result<PathBuf> + Send + 'static,
    ) -> Result<Handed> {
        let ownership = Arc::clone(ownership);
        // A dropped handle leaves the worker running: it ends, and lets
        // control go, only once everything it began is settled.
        tokio::task::spawn_blocking(move || {
            let _ownership = ownership;
            self.locally(prepare, copy)
        })
        .await
        .map_err(|cause| {
            problem(
                "Atlas stopped copying for the helper before it finished; what it copied stays \
                 claimed for this task.",
            )
            .with_source(cause)
        })?
    }

    /// Place every target, then make the copies needed under the root
    /// `prepare` readies, only when one is: claimed, made with `copy`,
    /// labelled and settled as [`handed_in`] says.
    fn locally(
        self,
        prepare: impl FnOnce() -> Result<PathBuf>,
        copy: impl FnMut(&Path, &Path, &Token) -> Result<PathBuf>,
    ) -> Result<Handed> {
        // Checked again here, after the helper was asked what it can read: a path replaced by a link to a store since
        // the first check is refused before anything is made for it.
        refuse_targets(&self.targets, &Copies::in_shared_folder())?;
        // The app the targets open with: its copies go when it is closed.
        let opened_with: Vec<String> = match self.targets.first() {
            Some(Target::Name(name)) if self.targets.len() > 1 => vec![name.clone()],
            Some(Target::Path(path))
                if self.targets.len() > 1
                    && path.extension().is_some_and(|extension| extension == "app") =>
            {
                app_names(path)
            }
            Some(Target::Name(_) | Target::Path(_)) | None => Vec::new(),
        };

        let placed = placement(self.targets, self.answers, &self.running)?;
        let root = if placed
            .iter()
            .any(|placed| matches!(placed, Placed::Copy { .. }))
        {
            prepare()?
        } else {
            PathBuf::from(ROOT)
        };
        let owner = Owner {
            session: self.session.as_ref(),
            claims: &self.claims,
            opened_with: &opened_with,
        };
        handed_in(&root, placed, &owner, copy, |folder| {
            fs::symlink_metadata(folder)
        })
    }
}

/// What one target becomes for the helper.
enum Placed {
    /// Opened as it is: a name, a URL, a path the helper can read or one of
    /// Atlas's copies.
    Given(String),
    /// Copied under the copy root first.
    Copy { path: PathBuf, token: Token },
}

/// [`crate::handoff::hand_over`]'s targets in order, given `answers` (whether the helper
/// can read each path outside ROOT): each one as it is given, or the copy
/// it needs. A folder the helper cannot read, or a file whose earlier copy
/// still runs in the helper, refuses them all before anything is copied.
fn placement(targets: Vec<Target>, answers: Vec<bool>, running: &[AppRow]) -> Result<Vec<Placed>> {
    let root_path = PathBuf::from(ROOT);
    let mut answers = answers.into_iter();
    let mut placed = Vec::new();

    for target in targets {
        let path = match target {
            Target::Name(name) => {
                placed.push(Placed::Given(name));
                continue;
            }
            Target::Path(path) if path.starts_with(&root_path) => path,
            Target::Path(path) if answers.next().unwrap_or(false) => path,
            Target::Path(path) => {
                if path.is_dir() && path.extension().is_none_or(|extension| extension != "app") {
                    // A whole folder could be any size; only apps and files are copied.
                    return Err(Error::new(
                        Code::Input,
                        format!(
                            "The helper cannot read {}. Atlas copies apps and files, not folders; share a project with atlas environment.",
                            path.display()
                        ),
                    ));
                }

                // A new copy is a new app to macOS: a second one would run
                // beside the first instead of bringing it forward.
                if let Some(earlier) = running.iter().find(|app| {
                    app.executable().unwrap_or("").starts_with(ROOT)
                        && names(&path)
                            .iter()
                            .any(|name| name == app.name().unwrap_or(""))
                }) {
                    let name = earlier.name().unwrap_or("");
                    // An installed app can share the copy's every name.
                    let command = close_command(earlier.path().unwrap_or(name));
                    return Err(Error::new(
                        Code::Input,
                        format!(
                            "An earlier copy of {name} is still running in the helper. Close it first: {command}"
                        ),
                    ));
                }

                placed.push(Placed::Copy {
                    path,
                    token: Token::new(),
                });
                continue;
            }
        };
        placed.push(Placed::Given(path.to_string_lossy().into_owned()));
    }

    Ok(placed)
}

/// Who a copy is made for: the host session its label names, if any, the
/// task whose record claims it, and the app its files are opened with.
struct Owner<'a> {
    session: Option<&'a Key>,
    claims: &'a Claims,
    opened_with: &'a [String],
}

/// What `placed` gives the helper to open, its copies made under `root`
/// with `copy`. Every copy's token is claimed for the command's task in one
/// write before any folder is made, so a crash on the way leaves each one
/// findable, and all are settled in one more once it is known how each
/// went: `made` when it is there, `gone` only once `look` finds its folder
/// absent. When a copy fails, those already made go; one whose folder
/// stays anyway is left claimed and named in the error as `leftover`. A
/// folder `look` cannot tell about is left claimed and named so too, and
/// fails a hand-over that would otherwise have opened it.
fn handed_in(
    root: &Path,
    placed: Vec<Placed>,
    owner: &Owner,
    mut copy: impl FnMut(&Path, &Path, &Token) -> Result<PathBuf>,
    look: impl Fn(&Path) -> std::io::Result<fs::Metadata>,
) -> Result<Handed> {
    let tokens: Vec<Token> = placed
        .iter()
        .filter_map(|placed| match placed {
            Placed::Copy { token, .. } => Some(token.clone()),
            Placed::Given(_) => None,
        })
        .collect();
    let owned: Vec<Owned> = tokens
        .iter()
        .map(|id| Owned::Copy { id: id.clone() })
        .collect();
    let _ = owner.claims.claim_all(&owned, State::Intent);

    let mut made = Vec::new();
    let mut paths = Vec::new();
    let result = placed.into_iter().try_for_each(|placed| -> Result<()> {
        match placed {
            Placed::Given(given) => paths.push(given),
            Placed::Copy { path, token } => {
                let copied = copy(&path, root, &token)?;
                let marked = owner.mark(&path, &copied);
                paths.push(copied.to_string_lossy().into_owned());
                made.push(Copied {
                    from: path,
                    to: copied,
                    token,
                });
                marked?;
            }
        }
        Ok(())
    });

    if result.is_err() {
        // Nothing has opened these copies yet: they go with the failure.
        for folder in made.iter().filter_map(|copy| copy.to.parent()) {
            let _ = fs::remove_dir_all(folder);
        }
    }

    let mut settled = Vec::new();
    let mut leftover = Vec::new();
    for token in tokens {
        let folder = root.join(token.as_str());
        let owned = Owned::Copy { id: token };
        match look(&folder) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                settled.push((owned, State::Gone));
            }
            Ok(_) if result.is_ok() => settled.push((owned, State::Made)),
            Ok(_) | Err(_) => leftover.push(folder.to_string_lossy().into_owned()),
        }
    }
    let _ = owner.claims.settle_all(&settled);

    match result {
        Ok(()) if leftover.is_empty() => Ok(Handed {
            paths,
            copied: made,
        }),
        Ok(()) => Err(problem(format!(
            "Atlas could not check what it copied at {}; it stays claimed for this task.",
            leftover.join(", ")
        ))
        .with("leftover", serde_json::json!(leftover))),
        Err(error) if leftover.is_empty() => Err(error),
        Err(mut error) => {
            error.error.push_str(&format!(
                " Atlas could not remove what it began copying at {}; it stays claimed for this task.",
                leftover.join(", ")
            ));
            Err(error.with("leftover", serde_json::json!(leftover)))
        }
    }
}

impl Owner<'_> {
    /// Label `copied`, a copy of `path` just made, with the host session it
    /// was made for and the app its files are opened with. A lost session
    /// label leaves the copy everyone's, like a copy made with no session.
    fn mark(&self, path: &Path, copied: &Path) -> Result<()> {
        let Some(folder) = copied.parent() else {
            return Ok(());
        };
        if let Some(session) = self.session {
            let _ = label(folder, session);
        }
        if path.extension().is_none_or(|extension| extension != "app")
            && !self.opened_with.is_empty()
        {
            fs::write(folder.join(OPENED_WITH), self.opened_with.join("\n"))?;
        }
        Ok(())
    }
}

/// Copy `path` into a new folder of its own under `root`, named `token`,
/// read-only for the helper: the copy keeps execute bits but nobody else
/// may write to it.
fn copy(path: &Path, root: &Path, token: &Token) -> Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| Error::new(Code::Input, format!("Cannot open {}", path.display())))?;
    // The last check, as close to the copy as it gets: what `ditto` reads is the real path checked now.
    let checked = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    crate::credential_files::refuse([path, checked.as_path()])?;
    let folder = root.join(token.as_str());
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&folder)
        .map_err(|error| Error::writing(&folder, error))?;

    let copy = folder.join(name);
    let made = quiet(
        "/usr/bin/ditto",
        &["--noacl", &checked.to_string_lossy()],
        &copy,
        atlas_core::bounded::COPY,
    )
    .and_then(|()| {
        quiet(
            "/bin/chmod",
            &["-R", "go-w"],
            &copy,
            atlas_core::bounded::COPY,
        )
    });
    if let Err(cause) = made {
        let _ = fs::remove_dir_all(&folder);
        return Err(
            problem(format!("Could not copy {} for the helper", path.display())).with_source(cause),
        );
    }

    Ok(copy)
}

/// Note in `folder` that host session `session` made it, readable only by
/// this account and, through the folder's grant, the helper.
fn label(folder: &Path, session: &Key) -> std::io::Result<()> {
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(folder.join(SESSION))?
        .write_all(format!("{session}\n").as_bytes())
}

/// Whose a copy folder is, by its [`SESSION`] label.
#[derive(Debug, PartialEq, Eq)]
enum Label {
    /// No label: made before sessions were recorded, or by a command
    /// without one.
    None,
    Session(Key),
    /// A label that is not a plain file of this account holding one key
    /// on one line: taken for another session's.
    Unreadable,
}

/// The label of the copy folder `folder`, read as every removal reads it:
/// relative to the folder held open.
#[cfg(test)]
fn labelled(folder: &Path) -> Label {
    let folder = open_folder(folder).unwrap();
    let metadata = folder.metadata().unwrap();
    OpenCopy { folder, metadata }.label()
}

/// The token of the copy folder `path` lies in, when it lies in one under
/// `copies`: the folder's own name, never the copy's.
pub(crate) fn token_of(path: &str, copies: &Path) -> Option<Token> {
    let rest = Path::new(path).strip_prefix(copies).ok()?;
    Token::parse(rest.components().next()?.as_os_str().to_str()?)
}

/// Whether the copy folder `token` names is still there, under `root`.
pub(crate) fn copy_exists(root: &Path, token: &Token) -> bool {
    private_folder(&root.join(token.as_str()))
}

/// The app the copy folder `token` names is for: the app its files were
/// opened with, else the app it holds. Never a copied file's name.
pub(crate) fn copy_app(root: &Path, token: &Token) -> Option<String> {
    let folder = root.join(token.as_str());
    if !private_folder(&folder) {
        return None;
    }
    let with = fs::read_to_string(folder.join(OPENED_WITH)).unwrap_or_default();
    with.lines()
        .map(str::trim)
        .find(|name| !name.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            entries(&folder).iter().find_map(|copy| {
                copy.extension()
                    .is_some_and(|extension| extension == "app")
                    .then(|| copy.file_stem()?.to_str().map(str::to_owned))?
            })
        })
        .map(|app| atlas_core::name::bounded(&app))
}

/// The recorded opener plus the names of each copy: the wide set that keeps
/// a folder in use.
fn folder_names(folder: &Path) -> Vec<String> {
    let with = fs::read_to_string(folder.join(OPENED_WITH)).unwrap_or_default();
    with.lines()
        .map(str::to_owned)
        .chain(entries(folder).iter().flat_map(|copy| names(copy)))
        .filter(|name| !name.is_empty())
        .collect()
}

/// Whether a copy folder may be in use: an app of one of its names is among
/// `running` (the helper's apps, from a list it gave), or one runs from an
/// executable inside it, whatever it is called. Such a folder is never
/// removed. The name used to open a file may differ from the app's display
/// name, so check every alias it answers to.
fn in_use(folder: &Path, running: &[AppRow]) -> bool {
    let names = folder_names(folder);
    running.iter().any(|app| {
        runs_from(app.executable().unwrap_or(""), folder)
            || names.iter().any(|own| app.answers_to(own))
    })
}

/// The copied app `folder` holds; none for a folder of documents.
fn copied_bundle(folder: &Path) -> Option<PathBuf> {
    let [copy] = <[PathBuf; 1]>::try_from(entries(folder)).ok()?;
    copy.extension()
        .is_some_and(|extension| extension == "app")
        .then_some(copy)
}

/// Whether the copied app at `copy` goes with `row`: the copy it ran from
/// or, unless `by_path` chose that one, another build of the same app by its
/// file name and bundle ID.
fn goes_with(row: &AppRow, copy: &Path, by_path: bool) -> bool {
    row.bundle().is_some_and(|bundle| {
        bundle == copy
            || (!by_path
                && bundle.file_name() == copy.file_name()
                && row.bundle_id().is_some_and(|id| {
                    bundle_value(copy, "CFBundleIdentifier")
                        .is_some_and(|own| own.eq_ignore_ascii_case(id))
                }))
    })
}

/// The copy folders `closed` means. A running app only owns copies of
/// itself. Its documents may identify it by any recorded alias. On a retry
/// without a running app, the name may be the path of a copy or of its main
/// program, its app's name, or its bundle ID, compared literally apart from ASCII case. A
/// document's own name is never taken for an app's.
fn copies_of(root: &Path, closed: &ClosedApps) -> Vec<PathBuf> {
    if matches!(closed, ClosedApps::Running { apps, .. } if apps.is_empty()) {
        return Vec::new();
    }
    let mut documents = Vec::new();
    let mut bundles = Vec::new();
    for folder in folders(root) {
        if let Some(copy) = copied_bundle(&folder) {
            let matches = match closed {
                ClosedApps::Running { apps, by_path } => {
                    apps.iter().any(|row| goes_with(row, &copy, *by_path))
                }
                ClosedApps::Named(name) if name.starts_with('/') => copy == bundle_at(name),
                ClosedApps::Named(name) => {
                    app_names(&copy).iter().any(|own| same_text(own, name))
                        || bundle_value(&copy, "CFBundleIdentifier")
                            .is_some_and(|id| id.eq_ignore_ascii_case(name))
                }
            };
            if matches {
                bundles.push(folder);
            }
        } else if let Ok(with) = fs::read_to_string(folder.join(OPENED_WITH))
            && opened_by(&with, closed)
        {
            documents.push(folder);
        }
    }
    documents.extend(bundles);
    documents
}

/// The bundle the path `name` means: itself, or the one it is the main
/// program of.
fn bundle_at(name: &str) -> &Path {
    bundle_of(name).unwrap_or(Path::new(name))
}

/// The copied apps among `folders` that a name alone cannot choose between:
/// this session's own, when they are not all builds of one app.
fn unclear(folders: &[PathBuf], session: Option<&Key>) -> Vec<PathBuf> {
    let own: Vec<(PathBuf, Option<String>)> = folders
        .iter()
        .filter(|folder| takes(folder, session))
        .filter_map(|folder| {
            let copy = copied_bundle(folder)?;
            let id = bundle_value(&copy, "CFBundleIdentifier").map(|id| id.to_ascii_lowercase());
            Some((copy, id))
        })
        .collect();
    let one = own
        .first()
        .is_none_or(|(_, first)| first.is_some() && own.iter().all(|(_, id)| id == first));
    if one || own.len() == 1 {
        return Vec::new();
    }
    own.into_iter().map(|(copy, _)| copy).collect()
}

/// Whether a command of host session `session` may remove `folder`.
fn takes(folder: &Path, session: Option<&Key>) -> bool {
    open_folder(folder).is_ok_and(|folder| {
        folder
            .metadata()
            .is_ok_and(|metadata| OpenCopy { folder, metadata }.may_take(session).is_ok())
    })
}

/// A named opener records one line. A bundle opened by path records its
/// file stem first, then possible display names for conservative in-use
/// checks. A shared display name cannot override a different bundle stem
/// while the app that ran says which it was; a retry has only the name.
fn opened_by(with: &str, closed: &ClosedApps) -> bool {
    let mut lines = with.lines();
    let Some(first) = lines.next().filter(|name| !name.is_empty()) else {
        return false;
    };
    let by_path = lines.next().is_some();
    match closed {
        ClosedApps::Named(name) if name.starts_with('/') => {
            let bundle = bundle_at(name);
            bundle
                .extension()
                .is_some_and(|extension| extension == "app")
                && bundle
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(|stem| same_text(stem, first))
        }
        ClosedApps::Named(name) => {
            with.lines().any(|alias| same_text(alias, name))
                || (by_path && same_text(&format!("{first}.app"), name))
        }
        ClosedApps::Running { apps, .. } => apps.iter().any(|row| {
            if by_path {
                row.bundle()
                    .and_then(Path::file_stem)
                    .and_then(|stem| stem.to_str())
                    .is_some_and(|stem| same_text(stem, first))
            } else {
                row.answers_to(first)
            }
        }),
    }
}

/// The copy folders under `root`, when it is Atlas's own private folder.
fn folders(root: &Path) -> Vec<PathBuf> {
    if root_if_owned_in(root).is_none() {
        return Vec::new();
    }

    entries(root)
        .into_iter()
        .filter(|folder| private_folder(folder))
        .collect()
}

/// A folder's copies (its own records, starting with a dot, left out).
fn entries(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default()
}

/// The file and bundle aliases of an app. An executable alone cannot
/// authorize removing a copy of another app that uses the same program.
fn app_names(copy: &Path) -> Vec<String> {
    if copy.extension().is_none_or(|extension| extension != "app") || !copy.is_dir() {
        return Vec::new();
    }
    [copy.file_stem(), copy.file_name()]
        .into_iter()
        .flatten()
        .filter_map(|name| name.to_str().map(str::to_owned))
        .chain(
            ["CFBundleDisplayName", "CFBundleName"]
                .into_iter()
                .filter_map(|key| bundle_value(copy, key)),
        )
        .collect()
}

/// Keep the broader set for deciding when a copy might still be in use.
fn names(copy: &Path) -> Vec<String> {
    let mut names = app_names(copy);
    if names.is_empty() {
        names.extend(
            copy.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned()),
        );
    } else {
        names.extend(bundle_value(copy, "CFBundleExecutable"));
        names.extend(bundle_value(copy, "CFBundleIdentifier"));
    }
    names
}

/// One string from a bundle's Info.plist.
fn bundle_value(bundle: &Path, key: &str) -> Option<String> {
    let output = atlas_core::bounded::output(
        Command::new("/usr/libexec/PlistBuddy")
            .arg("-c")
            .arg(format!("Print :{key}"))
            .arg(bundle.join("Contents/Info.plist")),
        atlas_core::bounded::FILE,
    )
    .ok()?;

    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Remove the copies of `closed` under `root` (ROOT, but in
/// tests), by the rule every removal of a copy follows ([`remove_copy`]):
/// except any in use by an app in `running` (from a list the helper gave
/// once the apps were gone) and, for a command of host `session`, any another
/// session made or whose label cannot be read. Without a session, every
/// copy not in use goes: a session only ever keeps more. A bare name that
/// means different copied apps removes none of those.
pub(crate) fn remove_copies_in(
    root: &Path,
    closed: &ClosedApps,
    running: &[AppRow],
    session: Option<&Key>,
) -> Removed {
    let mut removed = Removed::default();
    let folders = copies_of(root, closed);
    let unclear = match closed {
        ClosedApps::Named(_) => unclear(&folders, session),
        ClosedApps::Running { .. } => Vec::new(),
    };
    for folder in folders {
        let Some(name) = folder.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if let Some(copy) = unclear.iter().find(|copy| copy.starts_with(&folder)) {
            removed.unclear.push(copy.to_string_lossy().into_owned());
            continue;
        }
        let path = folder.to_string_lossy().into_owned();
        match take_copy(root, name, session, running) {
            CopyRemoval::Removed => removed.folders.push(path),
            CopyRemoval::AnotherSession | CopyRemoval::Unreadable => removed.kept_others += 1,
            CopyRemoval::Failed(error) => removed.failed.push(Failed { path, error }),
            CopyRemoval::InUse => removed.in_use.push(path),
            CopyRemoval::AlreadyGone => {}
        }
    }

    removed
}

/// A copy folder held open once, with what that one descriptor says of
/// it: whatever is judged of it is judged of the same folder.
struct OpenCopy {
    folder: fs::File,
    metadata: fs::Metadata,
}

impl OpenCopy {
    /// The copy folder called `name` in the copy root held open as
    /// `root`, opened without following a link; none when nothing is
    /// there.
    fn open(root: &fs::File, name: &str) -> std::result::Result<Option<Self>, CopyRemoval> {
        let opened = openat(
            root,
            name,
            OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::empty(),
        );
        let folder = match opened {
            Ok(fd) => fs::File::from(fd),
            Err(Errno::ENOENT) => return Ok(None),
            Err(_) => return Err(CopyRemoval::Unreadable),
        };
        let metadata = folder.metadata().map_err(|_| CopyRemoval::Unreadable)?;
        Ok(Some(Self { folder, metadata }))
    }

    /// Whether a command of host session `session` may take this folder
    /// for its own, judged from this one descriptor: a private folder of
    /// this account, and for a command with a session one labelled for it
    /// or not at all. An unlabelled copy is one a command without a
    /// session made, or one whose label was lost: `close` removes it as it
    /// always did, and a cleanup reaches it only when its own task's
    /// record claims its token.
    fn may_take(&self, session: Option<&Key>) -> std::result::Result<(), CopyRemoval> {
        if !private_metadata(&self.metadata) {
            return Err(CopyRemoval::Unreadable);
        }
        let Some(session) = session else {
            return Ok(());
        };
        match self.label() {
            Label::Unreadable => Err(CopyRemoval::Unreadable),
            Label::Session(made) if made != *session => Err(CopyRemoval::AnotherSession),
            Label::Session(_) | Label::None => Ok(()),
        }
    }

    /// The folder's label, read from a file opened relative to it.
    fn label(&self) -> Label {
        let opened = openat(
            &self.folder,
            SESSION,
            OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_CLOEXEC,
            Mode::empty(),
        );
        let mut file = match opened {
            Ok(fd) => fs::File::from(fd),
            Err(Errno::ENOENT) => return Label::None,
            Err(_) => return Label::Unreadable,
        };
        let plain = file.metadata().is_ok_and(|metadata| {
            metadata.is_file() && metadata.uid() == nix::unistd::getuid().as_raw()
        });
        let mut text = String::new();
        let read = Read::by_ref(&mut file).take(64).read_to_string(&mut text);
        if !plain || read.is_err() {
            return Label::Unreadable;
        }
        let line = text.strip_suffix('\n').unwrap_or(&text);
        Key::parse(line).map_or(Label::Unreadable, Label::Session)
    }

    /// The folder's node, as `DEVICE:INODE`.
    fn node(&self) -> String {
        format!("{}:{}", self.metadata.dev(), self.metadata.ino())
    }

    /// Whether `path` still names the folder this descriptor holds.
    fn still_at(&self, path: &Path) -> bool {
        fs::symlink_metadata(path)
            .is_ok_and(|now| now.dev() == self.metadata.dev() && now.ino() == self.metadata.ino())
    }

    /// Whether the folder last changed longer than KEEP before `now`.
    fn expired(&self, now: std::time::SystemTime) -> bool {
        self.metadata
            .modified()
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > KEEP)
    }

    /// Delete the folder at `path` where it is, once `path` is seen to name
    /// this folder still; one swapped meanwhile is kept.
    fn remove_at(&self, path: &Path) -> CopyRemoval {
        if !self.still_at(path) {
            return CopyRemoval::Unreadable;
        }
        match fs::remove_dir_all(path) {
            Ok(()) => CopyRemoval::Removed,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => CopyRemoval::AlreadyGone,
            Err(error) => CopyRemoval::Failed(error.to_string()),
        }
    }
}

/// The node (`DEVICE:INODE`) of the copy folder `token` names under
/// `root`, when a cleanup of host session `session`'s work may treat it as
/// its own, judged from one descriptor: what quitting what runs from it is
/// checked against.
pub(crate) fn copy_node(root: &Path, token: &Token, session: &Key) -> Option<String> {
    root_if_owned_in(root)?;
    let held = open_folder(root).ok()?;
    let copy = OpenCopy::open(&held, token.as_str()).ok()??;
    copy.may_take(Some(session)).ok()?;
    Some(copy.node())
}

/// Remove the copy folder `token` names under `root` (ROOT, but in tests),
/// for a cleanup of host session `session`'s work, by the rule every
/// removal of a copy follows: only when it is a private folder of this
/// account, labelled for that session or not at all, all judged from one
/// descriptor, and not in use by an app in `running` (from a list the
/// helper gave once the apps running from it were quit). Copies are
/// Atlas's own duplicates of the person's files, so it is deleted where it
/// is, once its path is seen to name that same folder still; one swapped
/// meanwhile is kept. Only that one folder is looked at.
pub(crate) fn remove_copy(
    root: &Path,
    token: &Token,
    session: &Key,
    running: &[AppRow],
) -> CopyRemoval {
    take_copy(root, token.as_str(), Some(session), running)
}

/// [`remove_copy`], for a command of host `session` or none.
fn take_copy(root: &Path, name: &str, session: Option<&Key>, running: &[AppRow]) -> CopyRemoval {
    if root_if_owned_in(root).is_none() {
        return CopyRemoval::Unreadable;
    }
    let Ok(parent) = open_folder(root) else {
        return CopyRemoval::Unreadable;
    };
    let copy = match OpenCopy::open(&parent, name) {
        Ok(Some(copy)) => copy,
        Ok(None) => return CopyRemoval::AlreadyGone,
        Err(kept) => return kept,
    };
    if let Err(kept) = copy.may_take(session) {
        return kept;
    }
    let folder = root.join(name);
    if in_use(&folder, running) {
        return CopyRemoval::InUse;
    }
    copy.remove_at(&folder)
}

/// `path`, a folder, held open without following a link.
fn open_folder(path: &Path) -> std::io::Result<fs::File> {
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(path)
}

/// Where the copy folder `token` names is, under `root`.
pub(crate) fn copy_folder(root: &Path, token: &Token) -> PathBuf {
    root.join(token.as_str())
}

/// Remove copies under `root` (ROOT, but in tests) older than KEEP that are
/// not in use by an app in `running` (the helper's apps), so a copy nobody
/// closed does not stay forever. The tokens of the folders removed come
/// back, so their claims can be settled.
pub(crate) fn prune_in(root: &Path, running: &[AppRow]) -> Vec<Token> {
    prune_at(root, running, std::time::SystemTime::now(), |_| ())
}

/// [`prune_in`], as it stands at `now`, calling `judged` with each folder
/// found expired and unused just before it is removed. Each folder is held
/// open without following a link, judged private and expired from that
/// one descriptor, and removed by the rule [`take_copy`] follows: only
/// once its path is seen to name that same folder still.
fn prune_at(
    root: &Path,
    running: &[AppRow],
    now: std::time::SystemTime,
    mut judged: impl FnMut(&Path),
) -> Vec<Token> {
    if root_if_owned_in(root).is_none() {
        return Vec::new();
    }
    let Ok(parent) = open_folder(root) else {
        return Vec::new();
    };
    let mut removed = Vec::new();
    for folder in entries(root) {
        let Some(name) = folder.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Ok(Some(copy)) = OpenCopy::open(&parent, name) else {
            continue;
        };
        if copy.may_take(None).is_err() || !copy.expired(now) || in_use(&folder, running) {
            continue;
        }
        judged(&folder);
        if copy.remove_at(&folder) == CopyRemoval::Removed
            && let Some(token) = folder_token(&folder)
        {
            removed.push(token);
        }
    }
    removed
}

/// ROOT itself, for uninstall, when it and its parent are Atlas's own folders.
pub fn root_if_owned() -> Option<PathBuf> {
    root_if_owned_in(Path::new(ROOT))
}

fn root_if_owned_in(root: &Path) -> Option<PathBuf> {
    (root.parent().is_some_and(private_folder) && private_folder(root)).then(|| root.to_path_buf())
}

#[cfg(test)]
#[path = "copies_tests.rs"]
mod tests;
