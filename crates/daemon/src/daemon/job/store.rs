//! Where the daemon keeps its job records and logs: one record file and one
//! log a job, beside its socket. A record that cannot be written is kept in
//! memory instead, so what the daemon decided is never lost with it.
use super::{
    observe::{Kernel, from_census, gone, survivors},
    record::Record,
};
use atlas_core::{
    error::Result,
    files::Durability,
    process::Info,
    protocol::{JobId, JobState, Left},
    record_folder::{LISTED, RecordFolder, Records},
};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::Duration,
};

/// The most records kept; the oldest ended ones go first.
pub(super) const RECORDS_MAX: usize = 64;
/// How long an ended job's record and log are kept.
const KEEP: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Job records are replaced whole with kernel-level ordering for process-crash
/// recovery. This does not request an fsync or a power-loss durability guarantee.
static JOB_RECORDS: Records = Records {
    folder: "jobs",
    noun: "job",
    lock_wait: Duration::from_secs(2),
    durability: Durability::Kernel,
    bytes: 128 * 1024,
};

/// A record as read: one this build may act on, or one it never acts on.
pub(super) enum Found {
    Record(Box<Record>),
    Unreadable(JobId),
}

impl Found {
    /// The job the record is of.
    pub(super) fn id(&self) -> &JobId {
        match self {
            Self::Record(record) => &record.id,
            Self::Unreadable(id) => id,
        }
    }
}

/// The records one scan found, and whether it can account for every job:
/// one that is not complete may have left records out.
pub(super) struct Scan {
    pub(super) found: Vec<Found>,
    pub(super) complete: bool,
}

/// The records folder, and the records that could not be written to it.
pub(super) struct Store {
    folder: RecordFolder<JobId>,
    /// Records whose last write failed, by ID: they stand for the file
    /// until a write succeeds.
    unwritten: HashMap<JobId, Record>,
    /// Keep every observed ID until an explicit discard. Even an ended
    /// record can be the only evidence of a surviving process group.
    pub(super) known: HashSet<JobId>,
}

impl Store {
    /// The `jobs` folder beside the daemon's socket in `daemon`, made
    /// private when it is missing.
    pub(super) fn open(daemon: &Path) -> Result<Self> {
        let folder = RecordFolder::at(daemon, &JOB_RECORDS);
        folder.make()?;
        Ok(Self {
            folder,
            unwritten: HashMap::new(),
            known: HashSet::new(),
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn directory(&self) -> &Path {
        self.folder.directory()
    }

    /// Whether anything is where `id`'s record goes.
    pub(super) fn holds(&self, id: &JobId) -> bool {
        self.unwritten.contains_key(id) || self.folder.holds(id)
    }

    /// Every record found, as read, and whether the scan can account for
    /// all jobs.
    pub(super) fn scan(&self) -> Scan {
        let listing = self.folder.listing(LISTED);
        let mut scan = if !listing.complete {
            // The jobs' State lock precedes the folder lock taken by this bounded
            // complete pass. Neither lock crosses an async suspension. A failed
            // pass drops its partial records and retains incomplete coverage below.
            match self
                .folder
                .newest_complete(|id, bytes| Some(decode(id, bytes)))
            {
                Ok(found) => Scan {
                    found,
                    complete: true,
                },
                Err(_) => self.listed_scan(listing.keys, false),
            }
        } else {
            self.listed_scan(listing.keys, true)
        };
        for (id, record) in &self.unwritten {
            let replacement = Found::Record(Box::new(record.clone()));
            match scan.found.iter_mut().find(|found| found.id() == id) {
                Some(found) => *found = replacement,
                None => scan.found.push(replacement),
            }
        }
        scan
    }

    fn listed_scan(&self, ids: Vec<JobId>, complete: bool) -> Scan {
        let found = ids
            .into_iter()
            .map(|id| self.read(&id).unwrap_or(Found::Unreadable(id)))
            .collect();
        Scan { found, complete }
    }

    /// The record of `id`: none when there is none, unreadable when it does
    /// not parse, is of another version, never got a process, or names one
    /// whose identity is not sound.
    pub(super) fn read(&self, id: &JobId) -> Option<Found> {
        if let Some(record) = self.unwritten.get(id) {
            return Some(Found::Record(Box::new(record.clone())));
        }
        if !self.folder.holds(id) {
            return None;
        }
        Some(
            self.folder
                .read(id)
                .map_or_else(|| Found::Unreadable(id.clone()), |bytes| decode(id, &bytes)),
        )
    }

    /// Keep `record`: written whole, or held in memory when the write
    /// fails. Whether it reached the disk.
    pub(super) fn put(&mut self, record: &Record) -> bool {
        self.known.insert(record.id.clone());
        let written = self.write(record).is_ok();
        if written {
            self.unwritten.remove(&record.id);
        } else {
            self.unwritten.insert(record.id.clone(), record.clone());
        }
        written
    }

    /// A failed write must be retried even if supervision has no new facts.
    pub(super) fn retry_write(&mut self, id: &JobId) {
        if let Some(record) = self.unwritten.get(id)
            && self.write(record).is_ok()
        {
            self.unwritten.remove(id);
        }
    }

    /// Write `record` whole, or say why not; nothing is held in memory.
    pub(super) fn write(&self, record: &Record) -> Result<()> {
        let bytes = serde_json::to_vec(record)?;
        if bytes.len() as u64 > JOB_RECORDS.bytes {
            return Err(atlas_core::error::Error::new(
                atlas_core::error::Code::State,
                "The background job record is too large to read back",
            ));
        }
        self.folder.write(&record.id, &bytes)
    }

    /// Remove `id`'s record and log.
    pub(super) fn forget(&mut self, id: &JobId) {
        self.known.remove(id);
        self.unwritten.remove(id);
        self.folder.remove(id);
        let _ = fs::remove_file(self.log_path(id));
    }

    pub(super) fn log_path(&self, id: &JobId) -> PathBuf {
        self.folder.directory().join(format!("{id}.log"))
    }

    /// Empty `id`'s log once it grows past `limit`, through a handle of the
    /// daemon's own: the appends of whatever still writes it go on at the
    /// new end. Whether it was emptied.
    pub(super) fn bound_log(&self, id: &JobId, limit: u64) -> bool {
        let path = self.log_path(id);
        let over = fs::symlink_metadata(&path)
            .is_ok_and(|metadata| metadata.is_file() && metadata.len() > limit);
        over && OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)
            .and_then(|file| file.set_len(0))
            .is_ok()
    }

    /// Retain verified groups even when another lookup defers completion.
    /// Retry a previously failed write on the next observation.
    pub(super) fn remember(&mut self, record: &mut Record, live: Vec<Left>, kernel: &dyn Kernel) {
        if record.remember(live, |left| gone(left, kernel))
            || self.unwritten.contains_key(&record.id)
        {
            self.put(record);
        }
    }

    /// Before reporting or pruning an ended job check for descendants a
    /// previous supervisor missed. Whether any were observed this time.
    pub(super) fn refresh_survivors(
        &mut self,
        record: &mut Record,
        uid: u32,
        boot: &str,
        kernel: &dyn Kernel,
        processes: Option<&[Info]>,
    ) -> Result<bool> {
        let mut live = from_census(record, uid, boot, processes);
        let result = survivors(record, uid, boot, kernel, &mut live);
        let observed = !live.is_empty();
        self.remember(record, live, kernel);
        result.map(|()| observed)
    }

    /// Remove ended records older than a week, with their logs, and the
    /// oldest ended ones past [`RECORDS_MAX`]. A record of a job that may
    /// still run, cannot be read, has an unacknowledged write, or left
    /// processes that may still run as the helper is never removed. The
    /// daemon supplies the trusted UID, boot and kernel. The inventory must
    /// come from a complete scan under the same State lock.
    pub(super) fn prune_scanned(
        &mut self,
        now: u64,
        scan: Scan,
        uid: u32,
        boot: &str,
        kernel: &dyn Kernel,
    ) -> bool {
        if !scan.complete {
            return false;
        }
        let week = atlas_core::time::ms(KEEP);
        let total = scan.found.len();
        let mut ended: Vec<(u64, JobId)> = scan
            .found
            .into_iter()
            .filter_map(|read| {
                let Found::Record(mut record) = read else {
                    return None;
                };
                if record.state != JobState::Ended
                    || record.uid != uid
                    || record.unresolved(boot)
                    || self.unwritten.contains_key(&record.id)
                    || !matches!(
                        self.refresh_survivors(&mut record, uid, boot, kernel, None),
                        Ok(false)
                    )
                {
                    return None;
                }
                let previous = record.boot != boot
                    && atlas_core::process::canonical_boot(boot)
                    && record.view().ended_in(uid);
                let ended = record.ended?;
                (previous || !atlas_core::protocol::left_may_run(&ended.left, record.pgid, uid))
                    .then_some((ended.at, record.id))
            })
            .collect();
        ended.sort();
        let mut over = total.saturating_sub(RECORDS_MAX);
        for (at, id) in ended {
            if now.saturating_sub(at) > week || over > 0 {
                self.forget(&id);
                over = over.saturating_sub(1);
            }
        }
        true
    }
}

fn decode(id: &JobId, bytes: &[u8]) -> Found {
    match serde_json::from_slice::<Record>(bytes)
        .ok()
        .filter(|record| record.id == *id && record.sound())
    {
        Some(record) => Found::Record(Box::new(record)),
        None => Found::Unreadable(id.clone()),
    }
}
