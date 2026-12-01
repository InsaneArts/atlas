use super::*;
use std::sync::Mutex;

/// The system as a test scripts it.
#[derive(Default)]
pub(super) struct Fake {
    /// The job launchd has, as `job` answers it.
    pub(super) job: Mutex<Option<atlas_core::launchd::Loaded>>,
    /// The VM's keeper's job, as `job` answers it for the keeper's label.
    pub(super) keeper_job: Mutex<Option<atlas_core::launchd::Loaded>>,
    /// A keeper's job that comes at launchd's lookup of the keeper of this
    /// number, counting from one, as a late bootstrap brings one.
    pub(super) keeper_late: Mutex<Option<(usize, atlas_core::launchd::Loaded)>>,
    /// How many times launchd was looked up for the keeper.
    pub(super) keeper_lookups: Mutex<usize>,
    /// Every `launchctl` asked, its arguments joined.
    pub(super) launched: Mutex<Vec<String>>,
    /// What the runner answers; none when nothing listens.
    pub(super) reply: Mutex<Option<Value>>,
    /// Every request the runner was asked.
    pub(super) asked: Mutex<Vec<Value>>,
    /// The VM passwords the Keychain holds, by account.
    pub(super) passwords: Mutex<Vec<String>>,
    /// Whether the Keychain holds the VM's enrolment.
    pub(super) enrolment: Mutex<bool>,
    /// Whether the Keychain cannot be looked in.
    pub(super) locked: Mutex<bool>,
    /// Every program run, with its arguments, joined.
    pub(super) ran: Mutex<Vec<String>>,
    /// What Atlas VM's deletion-only entry writes when it is run, and
    /// where; nothing when none is given.
    pub(super) entry: Mutex<Option<(PathBuf, Value)>>,
    /// Whether that entry exits other than cleanly.
    pub(super) entry_fails: Mutex<bool>,
    /// The enrolments deleted, by VM.
    pub(super) enrolments: Mutex<Vec<String>>,
    /// The processes still running, by PID.
    pub(super) running: Mutex<Vec<i32>>,
    /// The framework's VM processes; none when they cannot be told.
    pub(super) machines: Mutex<Option<Vec<Instance>>>,
    /// A job that comes, as a late bootstrap brings one, at launchd's
    /// lookup of this number, counting from one.
    pub(super) late: Mutex<Option<(usize, atlas_core::launchd::Loaded)>>,
    /// How many times launchd was looked up.
    pub(super) lookups: Mutex<usize>,
    /// The file each process runs, by its PID; none told for any other.
    pub(super) images: Mutex<Vec<(u32, PathBuf)>>,
}

impl Fake {
    pub(super) fn new() -> Self {
        let fake = Self::default();
        *fake.machines.lock().unwrap() = Some(Vec::new());
        fake
    }
}

impl System for Fake {
    fn job(&self, _domain: &str, label: &str) -> Result<Job> {
        if label.starts_with("com.insanearts.atlas.station.") {
            let mut lookups = self.keeper_lookups.lock().unwrap();
            *lookups += 1;
            let mut late = self.keeper_late.lock().unwrap();
            if late.as_ref().is_some_and(|(at, _)| *at == *lookups) {
                *self.keeper_job.lock().unwrap() = late.take().map(|(_, loaded)| loaded);
            }
            let loaded = self.keeper_job.lock().unwrap().clone();
            return Ok(loaded.map_or(Job::Absent, Job::Loaded));
        }
        let mut lookups = self.lookups.lock().unwrap();
        *lookups += 1;
        let mut late = self.late.lock().unwrap();
        if late.as_ref().is_some_and(|(at, _)| *at == *lookups) {
            *self.job.lock().unwrap() = late.take().map(|(_, loaded)| loaded);
        }
        let loaded = self.job.lock().unwrap().clone();
        Ok(loaded.map_or(Job::Absent, Job::Loaded))
    }

    fn launchctl(&self, arguments: &[&str]) -> Result<bool> {
        self.launched.lock().unwrap().push(arguments.join(" "));
        if arguments.first() == Some(&"bootout") {
            if arguments
                .get(1)
                .is_some_and(|job| job.contains(".station."))
            {
                *self.keeper_job.lock().unwrap() = None;
            } else {
                *self.job.lock().unwrap() = None;
            }
        }
        Ok(true)
    }

    fn ask(&self, _socket: &Path, request: &Value) -> Result<Value> {
        self.asked.lock().unwrap().push(request.clone());
        self.reply
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| Error::new(Code::Transport, "nothing listens"))
    }

    fn password_present(&self, account: &str) -> Result<bool> {
        if *self.locked.lock().unwrap() {
            return Err(Error::new(Code::Identity, "The Keychain is locked."));
        }
        Ok(self
            .passwords
            .lock()
            .unwrap()
            .iter()
            .any(|kept| kept == account))
    }

    fn delete_enrolment(&self, desktop: &DesktopId) -> Result<bool> {
        if *self.locked.lock().unwrap() {
            return Err(Error::new(Code::Identity, "The Keychain is locked."));
        }
        self.enrolments
            .lock()
            .unwrap()
            .push(desktop.as_str().to_owned());
        Ok(true)
    }

    fn enrolment_present(&self, _desktop: &DesktopId) -> Result<bool> {
        if *self.locked.lock().unwrap() {
            return Err(Error::new(Code::Identity, "The Keychain is locked."));
        }
        Ok(*self.enrolment.lock().unwrap())
    }

    fn run(&self, program: &Path, arguments: &[&str]) -> Result<bool> {
        let mut ran = vec![program.to_string_lossy().into_owned()];
        ran.extend(arguments.iter().map(|argument| (*argument).to_owned()));
        self.ran.lock().unwrap().push(ran.join(" "));
        if let Some((path, result)) = self.entry.lock().unwrap().clone() {
            atlas_core::files::write_private(&path, result.to_string().as_bytes())?;
        }
        Ok(!*self.entry_fails.lock().unwrap())
    }

    fn ended(&self, instance: &Instance) -> Option<bool> {
        Some(!self.running.lock().unwrap().contains(&instance.pid))
    }

    fn machines(&self) -> Option<Vec<Instance>> {
        self.machines.lock().unwrap().clone()
    }

    fn program(&self) -> Result<PathBuf> {
        Ok(PathBuf::from(
            "/Applications/Atlas.app/Contents/Library/Atlas VM.app/Contents/MacOS/AtlasVM",
        ))
    }

    fn image(&self, pid: u32) -> Option<PathBuf> {
        self.images
            .lock()
            .unwrap()
            .iter()
            .find(|(of, _)| *of == pid)
            .map(|(_, image)| image.clone())
    }
}

/// A home of its own, with its VMs folder made.
pub(super) fn home() -> (tempfile::TempDir, Vms) {
    let home = tempfile::tempdir().unwrap();
    let vms = Vms::under(home.path(), nix::unistd::getuid().as_raw());
    std::fs::create_dir_all(&vms.parent).unwrap();
    (home, vms)
}

pub(super) fn desktop() -> DesktopId {
    DesktopId::parse("a7a5000000000000000000f1").unwrap()
}

#[test]
fn a_vms_lock_and_removal_record_are_kept_outside_its_folder() {
    let (_home, vms) = home();
    let folder = vms.folder(&desktop());

    assert!(!vms.lifecycle(&desktop()).starts_with(&folder));
    assert!(!vms.removal(&desktop()).starts_with(&folder));
    assert_eq!(
        vms.agent_plist(&desktop()).file_name().unwrap(),
        "com.insanearts.atlas.vm.a7a5000000000000000000f1.plist"
    );
}

#[test]
fn a_hold_is_refused_past_another_accounts_barrier_and_taken_past_its_own() {
    let (_home, vms) = home();
    let elsewhere = tempfile::tempdir().unwrap();
    let foreign = lifecycle::Lifecycle::under(elsewhere.path())
        .admit()
        .unwrap();
    let own = lifecycle::Lifecycle::under(&vms.home).admit().unwrap();

    let refused = hold_in(&vms, &desktop(), &foreign).unwrap_err();
    let held = hold_in(&vms, &desktop(), &own).unwrap();

    assert!(
        refused.error.contains("another account's"),
        "{}",
        refused.error
    );
    assert_eq!(held.unwrap().desktop(), &desktop());
}
