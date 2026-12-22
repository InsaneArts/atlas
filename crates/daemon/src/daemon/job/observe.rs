//! What the daemon reads of processes, through the kernel, and what it
//! notes of a job's descendants to say which left its group. Nothing noted
//! here ever decides a signal.
use super::record::Record;
use atlas_core::{
    error::Result,
    process::{self, Info, Instance},
    protocol::Left,
};
use nix::{errno::Errno, sys::signal::Signal, unistd::Pid};
use std::collections::{HashMap, HashSet};

/// The most descendants a job keeps note of.
pub(super) const SEEN_MAX: usize = 256;

/// The kernel as the daemon uses it: process facts, and the one way it
/// signals. Tests stand in for it.
pub(super) trait Kernel: Send + Sync {
    /// `pid` now, whoever's it is; none when there is no such process.
    fn process(&self, pid: i32) -> Result<Option<Info>>;
    /// Every process in group `pgid`, unreaped ones included.
    fn group(&self, pgid: i32) -> Result<Vec<Info>>;
    /// Every process whose effective user ID is `uid`.
    fn of_user(&self, uid: u32) -> Result<Vec<Info>>;
    /// The session `pid` belongs to, when it can be read.
    fn session(&self, pid: i32) -> Option<i32>;
    /// Send `signal` to process group `pgid`.
    fn killpg(&self, pgid: i32, signal: Signal) -> std::result::Result<(), Errno>;
}

/// The real kernel.
pub(super) struct Live;

impl Kernel for Live {
    fn process(&self, pid: i32) -> Result<Option<Info>> {
        process::info(pid)
    }

    fn group(&self, pgid: i32) -> Result<Vec<Info>> {
        process::group(pgid)
    }

    fn of_user(&self, uid: u32) -> Result<Vec<Info>> {
        process::of_user(uid)
    }

    fn session(&self, pid: i32) -> Option<i32> {
        process::session(pid)
    }

    fn killpg(&self, pgid: i32, signal: Signal) -> std::result::Result<(), Errno> {
        nix::sys::signal::killpg(Pid::from_raw(pgid), signal)
    }
}

/// Note in `seen` the descendants of `job` among `processes` (the helper
/// account's): every live member of its group, every process whose parent
/// is one of those or already seen and still the same process, and every
/// process in the job's session. Each started no earlier than the job. At
/// most [`SEEN_MAX`] are kept between passes. Return all known instances
/// for this census and the new descendants that still need a slot. A
/// process whose parent exited between two looks can be missed.
pub(super) fn observe(
    seen: &mut Vec<Instance>,
    job: &Instance,
    processes: &[Info],
    session_of: impl Fn(i32) -> Option<i32>,
) -> (HashSet<Instance>, Vec<Instance>) {
    let mut known: HashSet<_> = seen.iter().copied().collect();
    let mut overflow = Vec::new();
    let alive: HashMap<i32, &Info> = processes
        .iter()
        .map(|process| (process.instance.pid, process))
        .collect();
    let mut add = |known: &mut HashSet<Instance>, instance: Instance| {
        if instance.start < job.start || !known.insert(instance) {
            return false;
        }
        if seen.len() < SEEN_MAX {
            seen.push(instance);
        } else if instance != *job {
            // The session leader is already recorded and cannot detach.
            overflow.push(instance);
        }
        true
    };
    for member in processes
        .iter()
        .filter(|member| member.pgid == job.pid && !member.zombie)
    {
        add(&mut known, member.instance);
    }

    // A reporting pass reuses its own census. Session reads, including
    // misses, may be shared within it; later reports and all signal checks
    // still read fresh kernel facts.
    let mut sessions = HashMap::new();
    loop {
        let parents: HashSet<i32> = known
            .iter()
            .filter(|instance| {
                alive
                    .get(&instance.pid)
                    .is_some_and(|process| process.instance.start == instance.start)
            })
            .map(|instance| instance.pid)
            .collect();
        let mut grew = false;
        for process in processes.iter().filter(|process| !process.zombie) {
            let descends = parents.contains(&process.ppid)
                || (process.ppid != 1 && process.ppid == job.pid)
                || *sessions
                    .entry(process.instance.pid)
                    .or_insert_with(|| session_of(process.instance.pid))
                    == Some(job.pid);
            if descends {
                grew |= add(&mut known, process.instance);
            }
        }
        if !grew {
            return (known, overflow);
        }
    }
}

/// Whether the record changed. Only a direct PID lookup can free a slot:
/// the census can omit a live descendant. Visit each slot at most once.
pub(super) fn retain_overflow(
    record: &mut Record,
    overflow: Vec<Instance>,
    kernel: &dyn Kernel,
) -> bool {
    if overflow.is_empty() || record.history_incomplete {
        return false;
    }
    let mut slots = record.seen.iter_mut();
    for instance in overflow {
        let free = slots.find(|old| match kernel.process(old.pid) {
            Ok(None) => true,
            Ok(Some(current)) => current.zombie || current.instance != **old,
            Err(_) => false,
        });
        let Some(slot) = free else {
            record.history_incomplete = true;
            break;
        };
        *slot = instance;
    }
    true
}

/// The processes in `seen` that still run as the same process, as `uid`,
/// outside group `pgid`: they left the job's group.
pub(super) fn left(seen: &[Instance], processes: &[Info], pgid: i32, uid: u32) -> Vec<Left> {
    seen.iter()
        .filter_map(|instance| {
            processes
                .iter()
                .find(|process| process.instance == *instance)
        })
        .filter(|process| process.may_run_as(uid) && process.pgid != pgid)
        .map(as_left)
        .collect()
}

/// Keep information from the account census even when a later direct
/// check finds that the observed process has already exited.
pub(super) fn from_census(
    record: &Record,
    uid: u32,
    boot: &str,
    processes: Option<&[Info]>,
) -> Vec<Left> {
    if record.boot == boot
        && record.uid == uid
        && let (Some(processes), Some(job)) = (processes, record.identity())
    {
        return left(&record.seen, processes, job.pid, uid);
    }
    Vec::new()
}

/// A census may be stale or incomplete. Check every recorded instance
/// directly. On error keep all positive observations but refuse idleness.
pub(super) fn survivors(
    record: &Record,
    uid: u32,
    boot: &str,
    kernel: &dyn Kernel,
    live: &mut Vec<Left>,
) -> Result<()> {
    let mut result = Ok(());
    if record.boot == boot && record.uid == uid {
        for instance in &record.seen {
            match kernel.process(instance.pid) {
                Ok(Some(process)) if process.instance == *instance && process.may_run_as(uid) => {
                    include(live, [as_left(&process)]);
                }
                Ok(_) => {}
                Err(error) => result = Err(error),
            }
        }
    }
    result
}

/// Keep evidence from both observations, including any change of group.
pub(super) fn include(left: &mut Vec<Left>, additional: impl IntoIterator<Item = Left>) {
    for process in additional {
        if !includes(left, &process) {
            left.push(process);
        }
    }
}

/// Whether `left` already names `process` in the same group.
pub(super) fn includes(left: &[Left], process: &Left) -> bool {
    left.iter()
        .any(|known| known.pid == process.pid && known.pgid == process.pgid)
}

/// Whether fresh kernel reads show that the process `left` names and its
/// whole group have exited, whatever account they ran as: one of another
/// account can still switch to the helper's. A failed read proves nothing.
pub(super) fn gone(left: &Left, kernel: &dyn Kernel) -> bool {
    kernel
        .process(left.pid)
        .is_ok_and(|process| process.is_none_or(|process| process.zombie))
        && kernel
            .group(left.pgid.unwrap_or(left.pid))
            .is_ok_and(|members| members.iter().all(|member| member.zombie))
}

/// A process as a report names it.
pub(super) fn as_left(process: &Info) -> Left {
    Left {
        pid: process.instance.pid,
        name: process.name.clone(),
        pgid: Some(process.pgid),
    }
}
