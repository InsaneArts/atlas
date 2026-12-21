use super::{
    observe::{left, observe},
    record::{Ended, Record, VERSION},
    reply::unconfirmed,
    verdict::{Observation, verdict},
    *,
};
use atlas_core::{
    host::Key,
    process::{Info, Instance, Start},
    protocol::Left,
};
use nix::errno::Errno;
use serde_json::json;
use std::{
    sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering},
    task::Poll,
};

const UID: u32 = 502;
const BOOT: &str = "6A1E0000-0000-0000-0000-000000000000";
const PREVIOUS_BOOT: &str = "098F248B-4BB0-414E-AC56-2735B6E7BEA3";
const START: Start = [1_761_650_000, 123_456];
const ID: &str = "7c2e91a04b3f";

impl Store {
    fn prune(&mut self, now: u64) -> bool {
        self.prune_as(now, UID)
    }

    fn prune_as(&mut self, now: u64, uid: u32) -> bool {
        self.prune_scanned(now, self.scan(), uid, BOOT, &Live)
    }
}

fn record() -> Record {
    Record {
        version: VERSION,
        id: JobId::parse(ID).unwrap(),
        name: "nc".into(),
        task: None,
        session: None,
        uid: UID,
        boot: BOOT.into(),
        pid: Some(4312),
        start: Some(START),
        pgid: Some(4312),
        state: JobState::Running,
        started_at: 1,
        ends_at: u64::MAX,
        adopted: false,
        seen: Vec::new(),
        pending_left: Vec::new(),
        history_incomplete: false,
        stopping: None,
        ended: None,
        log_resets: 0,
    }
}

fn process(pid: i32, start: Start, pgid: i32, ppid: i32) -> Info {
    Info {
        instance: Instance { pid, start },
        ppid,
        pgid,
        uid: UID,
        ruid: UID,
        svuid: UID,
        zombie: false,
        stopped: false,
        name: "sleep".into(),
    }
}

fn leader() -> Info {
    process(4312, START, 4312, 1)
}

fn later(by: u64) -> Start {
    [START[0] + by, START[1]]
}

fn seen(leader: Option<Info>, members: &[Info]) -> Observation {
    Observation {
        leader,
        members: members.to_vec(),
        own_child: false,
    }
}

fn judged(expect: Option<&Expected>, leader: Option<Info>, members: &[Info]) -> Verdict {
    verdict(&record(), expect, BOOT, UID, Some(&seen(leader, members)))
}

#[test]
fn a_descendant_report_reads_each_process_session_once_and_refreshes_it_next_time() {
    let job = leader().instance;
    let processes = vec![
        process(9000, later(4), 9000, 1),
        process(4315, later(3), 9000, 4314),
        process(4314, later(2), 9000, 4313),
        process(4313, later(1), 4312, 4312),
        leader(),
    ];
    let calls = std::cell::RefCell::new(std::collections::HashMap::<i32, usize>::new());
    let mut noted = Vec::new();
    let read = |pid| {
        *calls.borrow_mut().entry(pid).or_default() += 1;
        None
    };
    observe(&mut noted, &job, &processes, read);
    assert_eq!(noted.len(), 4);
    assert!(
        calls.borrow().values().all(|count| *count == 1),
        "{:?}",
        calls.borrow()
    );
    observe(&mut noted, &job, &processes, read);
    assert_eq!(
        calls.borrow()[&9000],
        2,
        "a later report reads fresh session facts"
    );
}

#[test]
fn a_matching_job_is_signalled_only_through_its_own_group() {
    let members = [leader(), process(4313, later(1), 4312, 4312)];
    let expected = record().expected().unwrap();
    assert_eq!(
        judged(Some(&expected), Some(leader()), &members),
        Verdict::Signal { pgid: 4312 }
    );
    assert_eq!(
        judged(None, Some(leader()), &members),
        Verdict::Signal { pgid: 4312 }
    );
}

#[test]
fn a_leader_this_daemon_has_not_reaped_counts_as_live_and_any_other_zombie_leader_counts_as_gone() {
    let member = process(4313, later(1), 4312, 4312);
    assert_eq!(
        judged(None, None, std::slice::from_ref(&member)),
        Verdict::LeaderGone {
            remaining: vec![member.clone()]
        }
    );
    // A leader that exited and is not this daemon's to collect is gone too.
    let mut zombie = leader();
    zombie.zombie = true;
    assert_eq!(
        judged(
            None,
            Some(zombie.clone()),
            &[zombie.clone(), member.clone()]
        ),
        Verdict::LeaderGone {
            remaining: vec![member.clone()]
        }
    );
    // This daemon's own unreaped leader still holds the group's ID.
    let own = Observation {
        own_child: true,
        ..seen(Some(zombie.clone()), &[zombie, member])
    };
    assert_eq!(
        verdict(&record(), None, BOOT, UID, Some(&own)),
        Verdict::Signal { pgid: 4312 }
    );
}

#[test]
fn a_reused_pid_in_a_leaderless_group_is_never_signalled() {
    let stranger = process(4312, later(60), 4312, 1);
    let his = process(4400, later(61), 4312, 4312);
    assert_eq!(
        judged(None, Some(stranger.clone()), &[stranger, his.clone()]),
        Verdict::Reused
    );
    // Even a stranger's group that outlived its own leader is not the job's.
    assert!(matches!(
        judged(None, None, &[his]),
        Verdict::LeaderGone { .. }
    ));
}

#[test]
fn a_record_that_disagrees_with_the_person_is_never_signalled() {
    let known = record().expected().unwrap();
    let changes: [fn(&mut Expected); 4] = [
        |expect| expect.boot = "another".into(),
        |expect| expect.pid += 1,
        |expect| expect.start[1] += 1,
        |expect| expect.pgid += 1,
    ];
    for change in changes {
        let mut expect = known.clone();
        change(&mut expect);
        assert_eq!(
            judged(Some(&expect), Some(leader()), &[leader()]),
            Verdict::Identity
        );
    }
}

#[test]
fn ownership_follows_the_kernels_own_rule() {
    // Another account's process: neither its real nor its saved ID is ours.
    let mut theirs = process(4313, later(1), 4312, 4312);
    (theirs.uid, theirs.ruid, theirs.svuid) = (501, 501, 501);
    assert_eq!(
        judged(None, Some(leader()), &[leader(), theirs]),
        Verdict::OtherAccount
    );

    // A set-user-ID-root program the helper started is still the helper's.
    let mut setuid = process(4313, later(1), 4312, 4312);
    (setuid.uid, setuid.svuid) = (0, 0);
    assert_eq!(
        judged(None, Some(leader()), &[leader(), setuid]),
        Verdict::Signal { pgid: 4312 }
    );

    // A process that exited belongs to no account.
    let mut gone = process(4314, later(1), 4312, 4312);
    (gone.uid, gone.ruid, gone.svuid, gone.zombie) = (0, 0, 0, true);
    assert_eq!(
        judged(None, Some(leader()), &[leader(), gone]),
        Verdict::Signal { pgid: 4312 }
    );

    let mut record = record();
    record.uid = 501;
    assert_eq!(
        verdict(&record, None, BOOT, UID, Some(&seen(Some(leader()), &[]))),
        Verdict::OtherAccount
    );
}

#[test]
fn a_leader_in_another_group_is_refused() {
    let moved = process(4312, START, 9999, 1);
    assert_eq!(judged(None, Some(moved), &[]), Verdict::Identity);
}

#[test]
fn a_job_from_another_boot_has_ended() {
    let mut record = record();
    record.boot = PREVIOUS_BOOT.into();
    assert_eq!(
        verdict(
            &record,
            None,
            BOOT,
            UID,
            Some(&seen(Some(leader()), &[leader()]))
        ),
        Verdict::Restarted
    );
}

#[test]
fn a_group_with_no_live_member_has_ended() {
    assert_eq!(judged(None, None, &[]), Verdict::Ended);
    let mut zombie = leader();
    zombie.zombie = true;
    let own = Observation {
        own_child: true,
        ..seen(Some(zombie.clone()), &[zombie])
    };
    assert_eq!(
        verdict(&record(), None, BOOT, UID, Some(&own)),
        Verdict::Ended
    );
}

#[test]
fn processes_that_could_not_be_read_end_nothing() {
    assert_eq!(verdict(&record(), None, BOOT, UID, None), Verdict::Unknown);
}

#[test]
fn a_job_identity_is_bounded_and_led_by_its_own_group() {
    assert_eq!(record().identity(), Some(Instance::new(4312, START)));
    for (pid, start, pgid) in [
        (4312, START, 4313),
        (0, START, 0),
        (1, START, 1),
        (100_000, START, 100_000),
        (-5, START, -5),
        (4312, [0, 1], 4312),
        (4312, [1, 1_000_000], 4312),
    ] {
        let mut unsound = record();
        (unsound.pid, unsound.start, unsound.pgid) = (Some(pid), Some(start), Some(pgid));
        assert!(unsound.identity().is_none(), "{pid} {pgid}");
    }
    let mut unnamed = record();
    unnamed.boot = String::new();
    assert!(unnamed.identity().is_none());

    let mut corrupt = record();
    corrupt.pgid = Some(4400);
    assert!(!corrupt.sound(), "a record whose group is not its leader's");
    assert_eq!(
        verdict(
            &corrupt,
            None,
            BOOT,
            UID,
            Some(&seen(Some(leader()), &[leader()]))
        ),
        Verdict::Identity
    );
}

#[test]
fn descendants_that_left_the_group_are_reported_not_signalled() {
    let job = Instance {
        pid: 4312,
        start: START,
    };
    let child = process(4313, later(1), 4312, 4312);
    let escaped = process(4400, later(2), 4400, 4313);
    let grandchild = process(4401, later(3), 4400, 4400);
    let unrelated = process(5000, later(1), 5000, 1);
    let processes = [
        leader(),
        child.clone(),
        escaped.clone(),
        grandchild,
        unrelated,
    ];
    let mut noted = Vec::new();
    observe(&mut noted, &job, &processes, |_| None);
    assert!(noted.contains(&escaped.instance));
    assert!(noted.iter().any(|instance| instance.pid == 4401));
    assert!(!noted.iter().any(|instance| instance.pid == 5000));

    let reused = process(4401, later(30), 4401, 1);
    let now = [leader(), escaped, reused];
    assert_eq!(
        left(&noted, &now, 4312, UID),
        vec![Left {
            pid: 4400,
            name: "sleep".into(),
            pgid: Some(4400),
        }]
    );
}

#[test]
fn what_was_seen_stays_within_its_bound() {
    let job = Instance {
        pid: 4312,
        start: START,
    };
    let mut processes = vec![leader()];
    processes.extend((0..300).map(|n| process(5000 + n, later(1), 4312, 4312)));
    let mut noted = Vec::new();
    observe(&mut noted, &job, &processes, |_| None);
    assert_eq!(noted.len(), observe::SEEN_MAX);
}

#[test]
fn a_job_record_reads_back_as_it_was_written() {
    let mut record = record();
    record.state = JobState::Ended;
    record.ended = Some(Ended {
        how: How::LeaderGone,
        at: 5,
        signal: Some("SIGTERM".into()),
        exit_code: None,
        exit_signal: None,
        left: vec![Left {
            pid: 9,
            name: "sleep".into(),
            pgid: None,
        }],
    });
    let text = serde_json::to_string(&record).unwrap();
    assert!(text.contains("\"how\":\"leader-gone\""), "{text}");
    assert_eq!(serde_json::from_str::<Record>(&text).unwrap(), record);
    let view = json!(record.view());
    assert_eq!(view["how"], "leader-gone");
    assert_eq!(view["remaining"], 1);
    assert!(view.get("argv").is_none(), "arguments are never kept");
}

#[test]
fn job_history_with_record_and_log_pairs_is_read_completely_and_pruned() {
    for count in [127, 128, 129, 512] {
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::open(directory.path()).unwrap();
        write_job_history(&store, count, 5);
        let scan = store.scan();
        assert!(scan.complete, "{count} ended record/log pairs");
        assert_eq!(scan.found.len(), count);
        assert!(store.prune(5));
        let remaining = store.scan();
        assert!(remaining.complete);
        assert_eq!(
            remaining.found.len(),
            64,
            "{count} pairs must prune in one pass"
        );
    }
}

fn write_job_history(store: &Store, count: usize, at: u64) -> Vec<Record> {
    (0..count)
        .map(|number| {
            let mut ended = ended_record(at);
            ended.id = JobId::parse(&format!("{number:012x}")).unwrap();
            store.write(&ended).unwrap();
            std::fs::write(store.log_path(&ended.id), b"").unwrap();
            ended
        })
        .collect()
}

#[test]
fn job_history_pressure_is_pruned_before_the_hourly_sweep_is_due() {
    let table = Table::with(Vec::new());
    let mut ended = record();
    ended.state = JobState::Ended;
    ended.adopted = true;
    ended.ended = Some(Ended {
        how: How::Exited,
        at: now_ms(),
        signal: None,
        exit_code: None,
        exit_signal: None,
        left: Vec::new(),
    });
    let (_directory, jobs) = jobs_with(&ended, &table);
    {
        let mut state = jobs.state().unwrap();
        state.store.forget(&ended.id);
        write_job_history(&state.store, 65, now_ms());
        state.pruned = Some(Instant::now());
    }
    jobs.watch_once(None).unwrap();
    let state = jobs.state().unwrap();
    assert!(state.complete);
    assert_eq!(state.store.scan().found.len(), 64);
    assert!(table.signals().is_empty());
}

#[test]
fn job_history_with_an_adopted_unknown_exit_is_complete() {
    let table = Table::with(Vec::new());
    let mut ended = record();
    ended.state = JobState::Ended;
    ended.adopted = true;
    ended.ended = Some(Ended {
        how: How::Exited,
        at: now_ms(),
        signal: None,
        exit_code: None,
        exit_signal: None,
        left: Vec::new(),
    });
    let (_directory, jobs) = jobs_with(&ended, &table);
    assert_eq!(shown(&jobs)["state"], "ended");
    assert_eq!(shown(&jobs)["exitCode"], Value::Null);
    assert_eq!(
        json!(jobs.census().unwrap()),
        json!({"running": 0, "launching": 0, "unresolved": 0})
    );
}

#[test]
fn job_history_small_scans_do_not_create_a_lock_file() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path()).unwrap();
    write_job_history(&store, 127, 5);
    assert!(store.scan().complete);
    assert!(!store.directory().join(".lock").exists());
}

#[test]
fn job_history_probes_the_complete_entry_bound_and_preserves_an_overflow() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = Store::open(directory.path()).unwrap();
    write_job_history(&store, 129, 5);
    assert!(store.scan().complete);
    assert_scan_lock(store.directory());
    let existing = std::fs::read_dir(store.directory()).unwrap().count();
    for index in existing..atlas_core::record_folder::CLEANUP_ENTRIES {
        std::fs::write(store.directory().join(format!("unrelated-{index}")), b"").unwrap();
    }
    assert_eq!(
        std::fs::read_dir(store.directory()).unwrap().count(),
        atlas_core::record_folder::CLEANUP_ENTRIES
    );
    assert!(
        store.scan().complete,
        "EOF at exactly the complete-pass budget"
    );
    std::fs::write(store.directory().join("one-more-entry"), b"").unwrap();
    let before = raw_job_files(directory.path());
    assert!(!store.scan().complete);
    assert!(!store.prune(u64::MAX));
    assert_eq!(raw_job_files(directory.path()), before);
}

#[test]
fn job_history_retains_unreadable_live_and_unwritten_records_during_recovery() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = Store::open(directory.path()).unwrap();
    write_job_history(&store, 129, 5);
    let live = record();
    store.write(&live).unwrap();
    std::fs::write(store.log_path(&live.id), b"live log").unwrap();
    let future = Record {
        id: JobId::parse("abcdef123456").unwrap(),
        version: VERSION + 1,
        ..record()
    };
    store.write(&future).unwrap();
    std::fs::write(store.log_path(&future.id), b"future log").unwrap();
    let unreadable = JobId::parse("fedcba654321").unwrap();
    std::fs::write(store.directory().join(format!("{unreadable}.json")), b"{").unwrap();
    std::fs::write(store.log_path(&unreadable), b"unknown log").unwrap();
    let mut unwritten = Record {
        id: JobId::parse("ffffff123456").unwrap(),
        ..record()
    };
    store.write(&unwritten).unwrap();
    std::fs::write(store.log_path(&unwritten.id), b"unwritten log").unwrap();
    let path = store.directory().join(format!("{}.json", unwritten.id));
    let saved = path.with_extension("saved");
    std::fs::rename(&path, &saved).unwrap();
    std::fs::create_dir(&path).unwrap();
    unwritten.state = JobState::Ended;
    unwritten.ended = Some(Ended {
        how: How::Exited,
        at: 5,
        signal: None,
        exit_code: None,
        exit_signal: None,
        left: Vec::new(),
    });
    assert!(!store.put(&unwritten));
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(saved, &path).unwrap();
    let ids = [&live.id, &future.id, &unreadable, &unwritten.id];
    let before = raw_job_files(directory.path());
    let scan = store.scan();
    assert!(scan.complete);
    assert!(
        scan.found
            .iter()
            .any(|found| matches!(found, Found::Record(record) if **record == unwritten))
    );
    assert_eq!(
        scan.found
            .iter()
            .filter(|found| matches!(found, Found::Unreadable(_)))
            .count(),
        2
    );
    assert!(store.prune(u64::MAX));
    assert_eq!(store.scan().found.len(), ids.len());
    let after = raw_job_files(directory.path());
    for id in ids {
        for extension in ["json", "log"] {
            let path = store.directory().join(format!("{id}.{extension}"));
            assert_eq!(after.get(&path), before.get(&path), "{path:?}");
        }
    }
    assert!(store.put(&unwritten));
    assert!(store.prune(u64::MAX));
    assert!(!store.holds(&unwritten.id));
    assert!(!store.log_path(&unwritten.id).exists());
}

#[test]
fn job_history_failed_expanded_reads_preserve_records_and_incomplete_coverage() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = Store::open(directory.path()).unwrap();
    write_job_history(&store, 129, 5);
    // A recognized file larger than this store's bound cannot be silently skipped.
    let path = store.directory().join("abcdef123456.json");
    std::fs::write(path, vec![b' '; 128 * 1024 + 1]).unwrap();
    let before = raw_job_files(directory.path());
    assert!(!store.scan().complete);
    assert!(!store.prune(u64::MAX));
    assert_job_files_unchanged_except_scan_lock(directory.path(), &before);
}

#[test]
fn job_history_complete_pass_byte_exhaustion_never_authorizes_retention() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = Store::open(directory.path()).unwrap();
    let mut ended = record();
    ended.state = JobState::Ended;
    ended.name = "x".repeat(128 * 1024 - 1024);
    ended.ended = Some(Ended {
        how: How::Exited,
        at: 5,
        signal: None,
        exit_code: Some(0),
        exit_signal: None,
        left: Vec::new(),
    });
    let mut encoded = 0;
    for number in 0..258 {
        ended.id = JobId::parse(&format!("{number:012x}")).unwrap();
        let bytes = serde_json::to_vec(&ended).unwrap();
        assert!(
            bytes.len() < 128 * 1024,
            "each individual record is within its bound"
        );
        encoded += bytes.len();
        store.write(&ended).unwrap();
        std::fs::write(store.log_path(&ended.id), b"").unwrap();
    }
    assert!(encoded > 128 * 1024 * atlas_core::record_folder::LISTED);
    let before = raw_job_files(directory.path());
    assert!(!store.scan().complete);
    assert!(!store.prune(u64::MAX));
    assert_job_files_unchanged_except_scan_lock(directory.path(), &before);
}

#[test]
fn job_history_beyond_the_cheap_scan_is_adopted_and_still_supervised() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path()).unwrap();
    let history = write_job_history(&store, 512, now_ms());
    let cheap_names = || {
        std::fs::read_dir(store.directory())
            .unwrap()
            .take(atlas_core::record_folder::LISTED)
            .map(|entry| entry.unwrap().file_name())
            .collect::<std::collections::HashSet<_>>()
    };
    let prefix = cheap_names();
    let omitted = history
        .iter()
        .find(|record| !prefix.contains(&std::ffi::OsString::from(format!("{}.json", record.id))))
        .expect("512 record IDs cannot all fit in a 256-entry prefix");
    let mut live = record();
    live.id = omitted.id.clone();
    live.ends_at = 0;
    // Update this existing fixture entry in place so its directory name is retained.
    std::fs::write(
        store.directory().join(format!("{}.json", live.id)),
        serde_json::to_vec(&live).unwrap(),
    )
    .unwrap();
    assert!(!cheap_names().contains(&std::ffi::OsString::from(format!("{}.json", live.id))));
    let table = Table::with(vec![leader()]);
    let jobs = Jobs::open_in(
        directory.path(),
        PathBuf::from("/nonexistent"),
        UID,
        LOG_LIMIT,
        Box::new(Shared(table.clone())),
        BOOT.into(),
    )
    .unwrap();
    // Showing a job also supervises it. Inspect the saved state so a slow
    // scan cannot turn either assertion into an extra escalation pass.
    let saved = || {
        let Some(Found::Record(record)) = jobs.state().unwrap().store.read(&live.id) else {
            panic!("missing adopted job");
        };
        record.view()
    };
    let adopted = saved();
    assert!(adopted.adopted);
    assert_eq!(adopted.state, JobState::Running);
    assert!(table.signals().is_empty());
    assert_eq!(jobs.census().unwrap().running, 1);
    jobs.watch_once(None).unwrap();
    let stopping = saved();
    assert!(stopping.adopted);
    assert_eq!(stopping.state, JobState::Stopping);
    assert_eq!(json!(stopping)["signal"], "SIGTERM");
    assert_eq!(table.signals(), [(4312, Signal::SIGTERM)]);
    assert!(jobs.state().unwrap().store.holds(&live.id));
}

#[test]
fn age_retention_keeps_a_job_completion_until_its_write_is_acknowledged() {
    assert_unwritten_job_survives_retention(u64::MAX, 0);
}

#[test]
fn record_pressure_keeps_a_job_completion_until_its_write_is_acknowledged() {
    assert_unwritten_job_survives_retention(5, 65);
}

fn assert_unwritten_job_survives_retention(now: u64, pressure: usize) {
    let directory = tempfile::tempdir().unwrap();
    let mut store = Store::open(directory.path()).unwrap();
    let mut job = record();
    store.write(&job).unwrap();
    let path = store.directory().join(format!("{}.json", job.id));
    let saved = path.with_extension("saved");
    let previous = std::fs::read(&path).unwrap();
    let log = store.log_path(&job.id);
    std::fs::write(&log, b"requested command output\n").unwrap();

    // Make the replacement fail independently of process privilege or umask.
    // Restore the durable running record before testing retention decisions.
    std::fs::rename(&path, &saved).unwrap();
    std::fs::create_dir(&path).unwrap();
    job.state = JobState::Ended;
    job.ended = Some(Ended {
        how: How::Exited,
        at: 5,
        signal: None,
        exit_code: None,
        exit_signal: None,
        left: Vec::new(),
    });
    assert!(!store.put(&job));
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(&saved, &path).unwrap();

    for number in 0..pressure {
        let mut newer = job.clone();
        newer.id = JobId::parse(&format!("{number:012x}")).unwrap();
        newer.ended.as_mut().unwrap().at = 6;
        store.write(&newer).unwrap();
    }
    store.prune(now);
    if pressure > 0 {
        assert_eq!(store.scan().found.len(), 64);
    }
    assert!(matches!(store.read(&job.id), Some(Found::Record(found)) if *found == job));
    assert_eq!(std::fs::read(&path).unwrap(), previous);
    assert_eq!(std::fs::read(&log).unwrap(), b"requested command output\n");

    assert!(store.put(&job));
    store.prune(u64::MAX);
    assert!(!store.holds(&job.id));
    assert!(!path.exists());
    assert!(!log.exists());
}

#[test]
fn job_log_pruning_keeps_unreadable_and_possibly_live_records() {
    for now in [0, u64::MAX] {
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::open(directory.path()).unwrap();
        let running = record();
        store.write(&running).unwrap();
        let mut future = running.clone();
        future.id = JobId::parse("abcdef123456").unwrap();
        future.version += 1;
        store.write(&future).unwrap();
        let unreadable = JobId::parse("fedcba654321").unwrap();
        std::fs::write(
            store.directory().join(format!("{unreadable}.json")),
            b"{unreadable-recovery-record",
        )
        .unwrap();
        let unrelated = store.directory().join("future-version.evidence");
        std::fs::write(&unrelated, b"unknown recovery evidence").unwrap();
        let mut evidence = Vec::new();
        for id in [&running.id, &future.id, &unreadable] {
            let path = store.directory().join(format!("{id}.json"));
            evidence.push((path.clone(), std::fs::read(path).unwrap()));
            let log = store.log_path(id);
            std::fs::write(&log, b"explicitly requested output\n").unwrap();
            evidence.push((log, b"explicitly requested output\n".to_vec()));
        }
        for number in 0..65 {
            let mut ended = running.clone();
            ended.id = JobId::parse(&format!("{number:012x}")).unwrap();
            ended.state = JobState::Ended;
            ended.ended = Some(Ended {
                how: How::Exited,
                at: 5,
                signal: None,
                exit_code: None,
                exit_signal: None,
                left: Vec::new(),
            });
            store.write(&ended).unwrap();
        }

        store.prune(now);
        assert_eq!(store.scan().found.len(), if now == 0 { 64 } else { 3 });
        assert!(matches!(store.read(&running.id), Some(Found::Record(found)) if *found == running));
        assert!(matches!(store.read(&future.id), Some(Found::Unreadable(id)) if id == future.id));
        assert!(matches!(store.read(&unreadable), Some(Found::Unreadable(id)) if id == unreadable));
        for (path, bytes) in evidence {
            assert_eq!(std::fs::read(path).unwrap(), bytes);
        }
        assert_eq!(
            std::fs::read(unrelated).unwrap(),
            b"unknown recovery evidence"
        );
    }
}

#[test]
fn a_settled_job_is_retained_at_the_seven_day_boundary() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = Store::open(directory.path()).unwrap();
    let mut ended = record();
    ended.state = JobState::Ended;
    ended.ended = Some(Ended {
        how: How::Exited,
        at: 5,
        signal: None,
        exit_code: None,
        exit_signal: None,
        left: Vec::new(),
    });
    store.write(&ended).unwrap();
    let week = atlas_core::time::ms(Duration::from_secs(7 * 24 * 60 * 60));
    store.prune(5 + week);
    assert!(matches!(store.read(&ended.id), Some(Found::Record(found)) if *found == ended));
    store.prune(6 + week);
    assert!(!store.holds(&ended.id));
}

#[test]
fn log_reset_preserves_the_writers_append_handle_and_only_resets_above_the_threshold() {
    use std::io::Write;

    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path()).unwrap();
    let id = record().id;
    let path = store.log_path(&id);
    std::fs::write(&path, b"12345").unwrap();
    let mut writer = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    assert!(!store.bound_log(&id, 5));
    assert_eq!(std::fs::read(&path).unwrap(), b"12345");
    writer.write_all(b"6").unwrap();
    assert!(store.bound_log(&id, 5));
    assert!(std::fs::read(&path).unwrap().is_empty());
    writer.write_all(b"next").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"next");
    drop(writer);

    std::fs::remove_file(&path).unwrap();
    let elsewhere = directory.path().join("unrelated-output");
    std::fs::write(&elsewhere, b"must survive").unwrap();
    std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
    assert!(!store.bound_log(&id, 5));
    assert_eq!(std::fs::read(elsewhere).unwrap(), b"must survive");
}

/// A stand-in kernel: a process table the test changes, every signal kept.
#[derive(Default)]
struct Table {
    processes: Mutex<Vec<Info>>,
    /// A stale or failed census, independent of group and PID reads.
    next_census: Mutex<Option<Result<Vec<Info>>>>,
    unreadable_pid: AtomicI32,
    /// Whether reads of the table fail.
    failing: AtomicBool,
    /// After this many reads of one process, its PID is another process's.
    reused_after: AtomicUsize,
    /// Whether the table's leader is replaced, with a group of its own,
    /// while a group is being listed.
    replace_during_group: AtomicBool,
    reads: AtomicUsize,
    panic_on_read: AtomicBool,
    watching: Mutex<
        Option<(
            tokio::sync::oneshot::Sender<()>,
            std::sync::mpsc::Receiver<()>,
        )>,
    >,
    signals: Mutex<Vec<(i32, Signal)>>,
}

impl Table {
    fn with(processes: Vec<Info>) -> Arc<Self> {
        Arc::new(Self {
            processes: Mutex::new(processes),
            reused_after: AtomicUsize::new(usize::MAX),
            ..Self::default()
        })
    }

    fn signals(&self) -> Vec<(i32, Signal)> {
        self.signals.lock().unwrap().clone()
    }

    fn read(&self) -> Result<Vec<Info>> {
        let watching = self.watching.lock().unwrap().take();
        if let Some((entered, release)) = watching {
            entered.send(()).unwrap();
            release.recv_timeout(Duration::from_secs(10)).unwrap();
        }
        assert!(
            !self.panic_on_read.load(Ordering::SeqCst),
            "private worker cause"
        );
        if self.failing.load(Ordering::SeqCst) {
            return Err(Error::new(Code::State, "The process list is unavailable"));
        }
        Ok(self.processes.lock().unwrap().clone())
    }
}

/// The table as a kernel, shared with the test.
struct Shared(Arc<Table>);

impl Kernel for Shared {
    fn process(&self, pid: i32) -> Result<Option<Info>> {
        if self.0.unreadable_pid.load(Ordering::SeqCst) == pid {
            return Err(Error::new(Code::State, "Process unavailable"));
        }
        let reads = self.0.reads.fetch_add(1, Ordering::SeqCst) + 1;
        let mut found = self
            .0
            .read()?
            .into_iter()
            .find(|info| info.instance.pid == pid);
        if reads >= self.0.reused_after.load(Ordering::SeqCst)
            && let Some(found) = found.as_mut()
        {
            found.instance.start = later(600);
        }
        Ok(found)
    }

    fn group(&self, pgid: i32) -> Result<Vec<Info>> {
        let listed = self
            .0
            .read()?
            .into_iter()
            .filter(|info| info.pgid == pgid)
            .collect();
        if self.0.replace_during_group.swap(false, Ordering::SeqCst) {
            *self.0.processes.lock().unwrap() = vec![
                process(4312, later(90), 4312, 1),
                process(4500, later(91), 4312, 4312),
            ];
        }
        Ok(listed)
    }

    fn of_user(&self, _: u32) -> Result<Vec<Info>> {
        self.0
            .next_census
            .lock()
            .unwrap()
            .take()
            .unwrap_or_else(|| self.0.read())
    }

    fn session(&self, _: i32) -> Option<i32> {
        None
    }

    fn killpg(&self, pgid: i32, signal: Signal) -> std::result::Result<(), Errno> {
        self.0.signals.lock().unwrap().push((pgid, signal));
        let live = self
            .0
            .processes
            .lock()
            .unwrap()
            .iter()
            .any(|info| info.pgid == pgid && !info.zombie);
        if live { Ok(()) } else { Err(Errno::ESRCH) }
    }
}

/// Jobs in a folder of their own, with `record` already kept there, over
/// the stand-in `table`.
fn jobs_with(record: &Record, table: &Arc<Table>) -> (tempfile::TempDir, Jobs) {
    let folder = tempfile::tempdir().unwrap();
    let jobs = folder.path().join("jobs");
    std::fs::create_dir(&jobs).unwrap();
    std::fs::write(
        jobs.join(format!("{}.json", record.id)),
        serde_json::to_vec(record).unwrap(),
    )
    .unwrap();
    let opened = Jobs::open_in(
        folder.path(),
        PathBuf::from("/nonexistent"),
        UID,
        1 << 20,
        Box::new(Shared(table.clone())),
        BOOT.into(),
    )
    .unwrap();
    (folder, opened)
}

fn shown(jobs: &Jobs) -> Value {
    jobs.show(Some(&JobId::parse(ID).unwrap()))["job"].clone()
}

#[test]
fn ending_a_job_checks_seen_descendants_even_when_the_census_missed_them() {
    let escaped = process(4400, later(2), 4400, 1);
    let earlier = process(4500, later(3), 4500, 1);
    let mut job = record();
    job.seen = vec![escaped.instance, earlier.instance];
    for census in [
        Err(Error::new(Code::State, "Unavailable")),
        Ok(vec![earlier.clone()]),
    ] {
        let mut expected = census
            .as_ref()
            .ok()
            .map_or_else(Vec::new, |seen| left(&job.seen, seen, 4312, UID));
        expected.push(observe::as_left(&escaped));
        let table = Table::with(vec![escaped.clone()]);
        *table.next_census.lock().unwrap() = Some(census);
        let (directory, jobs) = jobs_with(&job, &table);
        let stored: Record = serde_json::from_slice(
            &std::fs::read(directory.path().join(format!("jobs/{ID}.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(stored.ended.unwrap().left, expected);
        assert_eq!(jobs.show(None)["jobs"][0]["left"], json!(expected));
        assert!(table.signals().is_empty());
    }
}

fn ended_record(at: u64) -> Record {
    let mut job = record();
    job.state = JobState::Ended;
    job.ended = Some(Ended {
        how: How::Exited,
        at,
        signal: None,
        exit_code: Some(0),
        exit_signal: None,
        left: Vec::new(),
    });
    job
}

#[test]
fn an_ended_job_with_an_unreported_live_descendant_is_visible_and_retained() {
    let escaped = process(4400, later(2), 4400, 1);
    let mut job = ended_record(5);
    job.seen.push(escaped.instance);
    for prune_first in [true, false] {
        let table = Table::with(vec![escaped.clone()]);
        let (_directory, jobs) = jobs_with(&job, &table);
        if prune_first {
            jobs.watch_once(None).unwrap();
        } else {
            assert_eq!(jobs.show(None)["jobs"][0]["left"][0]["pid"], 4400);
        }
        // Keep the group even after the observed process exits.
        table.processes.lock().unwrap().clear();
        let reply = jobs.show(None);
        assert_eq!(
            reply["jobs"][0]["left"],
            json!([observe::as_left(&escaped)]),
            "{reply}"
        );
        assert!(table.signals().is_empty());
    }
}

#[test]
fn a_census_can_preserve_an_ended_jobs_last_known_group() {
    let escaped = process(4400, later(2), 4400, 1);
    let mut job = ended_record(u64::MAX);
    job.seen.push(escaped.instance);
    for when in ["adopt", "stop all", "watch", "show"] {
        let table = Table::with(vec![]);
        let observe = || {
            *table.next_census.lock().unwrap() = Some(Ok(vec![escaped.clone()]));
        };
        if when == "adopt" {
            observe();
        }
        let (_directory, jobs) = jobs_with(&job, &table);
        if when != "adopt" {
            observe();
        }
        match when {
            "stop all" => assert_eq!(jobs.stop_all(StopReason::Person)["stopping"], 0),
            "watch" => jobs.watch_once(None).unwrap(),
            "show" => assert_eq!(jobs.show(None)["jobs"][0]["left"][0]["pgid"], 4400),
            "adopt" => {}
            _ => unreachable!(),
        }
        assert_eq!(
            jobs.show(None)["jobs"][0]["left"][0]["pgid"],
            4400,
            "{when}"
        );
        assert!(table.signals().is_empty());
    }
}

#[test]
fn a_failed_job_listing_keeps_census_evidence_for_every_job() {
    let table = Table::with(vec![]);
    let first = process(4400, later(2), 4400, 1);
    let second = process(4500, later(3), 4500, 1);
    let missing = process(4600, later(4), 4600, 1);
    let mut job = ended_record(u64::MAX);
    job.seen = vec![first.instance, missing.instance];
    let (_directory, jobs) = jobs_with(&job, &table);
    let mut other = job.clone();
    other.id = JobId::parse("0123456789ab").unwrap();
    other.seen = vec![second.instance, missing.instance];
    assert!(jobs.state().unwrap().store.put(&other));
    *table.next_census.lock().unwrap() = Some(Ok(vec![first, second]));
    table.unreadable_pid.store(4600, Ordering::SeqCst);
    assert_eq!(jobs.show(None)["reason"], "unobserved");
    table.unreadable_pid.store(0, Ordering::SeqCst);
    assert_eq!(jobs.show(Some(&job.id))["job"]["left"][0]["pgid"], 4400);
    assert_eq!(jobs.show(Some(&other.id))["job"]["left"][0]["pgid"], 4500);
    assert!(table.signals().is_empty());
}

#[test]
fn live_observations_preserve_an_escaped_group_even_after_its_parent_exits() {
    let escaped = process(4400, later(2), 4400, 4312);
    for when in ["watch", "stop", "grace"] {
        let job = record();
        let table = Table::with(vec![leader()]);
        let (directory, jobs) = jobs_with(&job, &table);
        let stop = || {
            let reply = jobs.stop(&job.id, &job.expected().unwrap(), Duration::from_secs(60));
            assert_eq!(reply["signalled"], "SIGTERM");
        };
        if when == "grace" {
            stop();
        }
        table.processes.lock().unwrap().push(escaped.clone());
        if when == "stop" {
            stop();
        } else {
            jobs.watch_once(None).unwrap();
        }
        let path = directory
            .path()
            .join("jobs")
            .join(format!("{}.json", job.id));
        let saved: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(saved["pendingLeft"][0]["pgid"], 4400, "{when}");
        table.processes.lock().unwrap().clear();
        assert_eq!(shown(&jobs)["left"][0]["pgid"], 4400, "{when}");
        assert!(table.signals().iter().all(|(group, _)| *group == 4312));
    }
}

#[test]
fn a_full_history_does_not_hide_a_newly_observed_escaped_group() {
    let mut job = record();
    job.seen = (0..observe::SEEN_MAX as i32)
        .map(|index| process(5000 + index, later(1), job.pid.unwrap(), 4312).instance)
        .collect();
    let table = Table::with(vec![leader()]);
    let (_directory, jobs) = jobs_with(&job, &table);
    let escaped = process(4400, later(2), 4400, 4312);
    table.processes.lock().unwrap().push(escaped.clone());
    jobs.watch_once(None).unwrap();
    *table.processes.lock().unwrap() = vec![escaped.clone()];
    assert_eq!(shown(&jobs)["left"], json!([observe::as_left(&escaped)]));
    let Some(Found::Record(saved)) = jobs.state().unwrap().store.read(&job.id) else {
        panic!("missing job");
    };
    assert_eq!(saved.seen.len(), observe::SEEN_MAX);
    assert!(table.signals().is_empty());
}

fn full_group() -> Vec<Info> {
    let mut group = vec![leader()];
    group.extend((1..observe::SEEN_MAX as i32).map(|n| process(5000 + n, later(1), 4312, 4312)));
    group
}

#[test]
fn a_full_history_reuses_only_a_proven_vacancy_before_a_new_child_detaches() {
    let child = process(4400, later(2), 4312, 4312);
    let escaped = process(4400, later(2), 4400, 1);
    for vacancy in ["gone", "reused", "zombie"] {
        let mut group = full_group();
        let table = Table::with(group.clone());
        let (directory, jobs) = jobs_with(&record(), &table);
        let mut old = group.pop().unwrap();
        if vacancy == "reused" {
            group.push(process(old.instance.pid, later(3), 9000, 1));
        } else if vacancy == "zombie" {
            old.zombie = true;
            group.push(old.clone());
        }
        group.push(child.clone());
        *table.processes.lock().unwrap() = group;
        jobs.watch_once(None).unwrap();
        let path = directory.path().join(format!("jobs/{ID}.json"));
        let saved: Record = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        *table.processes.lock().unwrap() = vec![escaped.clone()];
        assert_eq!(shown(&jobs)["left"], json!([observe::as_left(&escaped)]));
        assert_eq!(saved.seen.len(), observe::SEEN_MAX);
        assert!(saved.seen.contains(&child.instance), "{vacancy}");
        assert!(!saved.seen.contains(&old.instance));
        assert!(!saved.history_incomplete);
        assert!(saved.pending_left.is_empty());
        assert!(table.signals().is_empty());
    }
}

#[test]
fn a_full_history_with_no_proven_vacancy_keeps_control_and_refuses_idleness() {
    let job = record();
    for unreadable in [false, true] {
        let mut group = full_group();
        let seen: Vec<_> = group.iter().map(|p| p.instance).collect();
        let table = Table::with(group.clone());
        let (directory, jobs) = jobs_with(&job, &table);
        if unreadable {
            let missing = group.pop().unwrap();
            table
                .unreadable_pid
                .store(missing.instance.pid, Ordering::SeqCst);
        }
        group.push(process(4400, later(2), 4312, 4312));
        *table.processes.lock().unwrap() = group;
        jobs.watch_once(None).unwrap();
        let path = directory.path().join(format!("jobs/{ID}.json"));
        let saved: Record = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(saved.seen, seen);
        table.unreadable_pid.store(0, Ordering::SeqCst);
        let reply = jobs.stop(&job.id, &job.expected().unwrap(), Duration::from_secs(5));
        assert_eq!(reply["signalled"], "SIGTERM");
        *table.processes.lock().unwrap() = vec![process(4400, later(2), 4400, 1)];
        jobs.watch_once(None).unwrap();
        assert_eq!(jobs.show(None)["reason"], "unobserved");
        assert_eq!(jobs.census().unwrap().unresolved, 1);
        assert!(saved.history_incomplete, "unreadable: {unreadable}");
        assert_eq!(table.signals(), [(4312, Signal::SIGTERM)]);
    }
}

#[test]
fn an_overflowing_job_keeps_the_remaining_group_when_its_leader_exits() {
    let job = record();
    let mut group = full_group();
    let table = Table::with(group.clone());
    let (_directory, jobs) = jobs_with(&job, &table);
    let child = process(4400, later(2), 4312, 4312);
    group.push(child.clone());
    *table.processes.lock().unwrap() = group;
    jobs.watch_once(None).unwrap();
    *table.processes.lock().unwrap() = vec![child.clone()];
    jobs.watch_once(None).unwrap();
    let Some(Found::Record(saved)) = jobs.state().unwrap().store.read(&job.id) else {
        panic!("an incomplete history must remain readable");
    };
    assert!(saved.sound());
    assert!(saved.unresolved(BOOT));
    assert!(!saved.unresolved(PREVIOUS_BOOT));
    assert_eq!(saved.ended.unwrap().left, vec![observe::as_left(&child)]);
    assert!(table.signals().is_empty());
}

#[test]
fn a_job_with_more_groups_than_fit_stays_supervised_but_cannot_prove_idleness() {
    let job = record();
    let table = Table::with(vec![leader()]);
    let (directory, jobs) = jobs_with(&job, &table);
    let path = directory
        .path()
        .join("jobs")
        .join(format!("{}.json", job.id));
    let mut running = vec![leader()];
    for batch in 0..6 {
        running.extend((0..100).map(|n| {
            let pid = 5000 + 100 * batch + n;
            process(pid, later(1), pid, 4312)
        }));
        *table.processes.lock().unwrap() = running.clone();
        jobs.watch_once(None).unwrap();
        assert!(
            std::fs::metadata(&path).unwrap().len() < 128 * 1024,
            "{batch}"
        );
    }
    drop(jobs);
    *table.processes.lock().unwrap() = vec![leader()];
    let reopen = |boot: &str| {
        Jobs::open_in(
            directory.path(),
            PathBuf::from("/nonexistent"),
            UID,
            1 << 20,
            Box::new(Shared(table.clone())),
            boot.into(),
        )
        .unwrap()
    };
    let jobs = reopen(BOOT);
    assert_eq!(shown(&jobs)["state"], "running");
    let reply = jobs.stop(&job.id, &job.expected().unwrap(), Duration::from_secs(5));
    assert_eq!(reply["signalled"], "SIGTERM");
    assert_eq!(table.signals(), [(4312, Signal::SIGTERM)]);
    table.processes.lock().unwrap().clear();
    jobs.watch_once(None).unwrap();
    assert_eq!(jobs.census().unwrap().unresolved, 1);
    assert_eq!(jobs.show(None)["reason"], "unobserved");
    drop(jobs);
    let jobs = reopen(BOOT);
    let listed = jobs.show(None);
    assert_eq!(listed["reason"], "unobserved");
    assert_eq!(listed["error"], HISTORY_FULL);
    let reply = jobs.stop(&job.id, &job.expected().unwrap(), Duration::ZERO);
    assert_eq!(reply["reason"], "unobserved");
    assert_eq!(reply["error"], HISTORY_FULL);
    let stopped = jobs.stop_all(StopReason::Person);
    assert_eq!(stopped["unknown"], json!([{"id": job.id}]));
    let mut store = Store::open(directory.path()).unwrap();
    store.prune_as(u64::MAX, UID);
    assert!(store.holds(&job.id));
    drop(jobs);
    let rebooted = reopen(PREVIOUS_BOOT);
    assert_eq!(rebooted.census().unwrap().unresolved, 0);
    assert_eq!(shown(&rebooted)["state"], "ended");
    assert_eq!(table.signals(), [(4312, Signal::SIGTERM)]);
}

#[test]
fn a_history_full_of_groups_that_may_still_act_is_cut_and_marked_incomplete() {
    let job = record();
    let table = Table::with(vec![leader()]);
    let (_directory, jobs) = jobs_with(&job, &table);
    // Each group outlives its first process in one Atlas never followed,
    // here of another account, which could still switch to the helper's.
    let mut hidden = Vec::new();
    for batch in 0..6 {
        let pids: Vec<i32> = (0..100).map(|n| 5000 + 100 * batch + n).collect();
        let mut running = vec![leader()];
        running.extend(hidden.iter().cloned());
        running.extend(pids.iter().map(|&pid| process(pid, later(1), pid, 4312)));
        *table.processes.lock().unwrap() = running;
        jobs.watch_once(None).unwrap();
        hidden.extend(pids.iter().map(|&pid| {
            let mut member = process(pid + 5000, later(2), pid, 1);
            (member.uid, member.ruid, member.svuid) = (0, 0, 0);
            member
        }));
    }
    let Some(Found::Record(saved)) = jobs.state().unwrap().store.read(&job.id) else {
        panic!("the record must remain readable");
    };
    assert!(saved.history_incomplete);
    assert_eq!(saved.pending_left.len(), 512);
}

#[test]
fn a_long_job_whose_earlier_groups_ended_still_lists_every_job_once_it_ends() {
    let job = record();
    let table = Table::with(vec![leader()]);
    let (_directory, jobs) = jobs_with(&job, &table);
    for batch in 0..40 {
        let mut running = vec![leader()];
        running.extend((0..100).map(|n| {
            let pid = 5000 + 100 * batch + n;
            process(pid, later(1), pid, 4312)
        }));
        *table.processes.lock().unwrap() = running;
        jobs.watch_once(None).unwrap();
    }
    table.processes.lock().unwrap().clear();
    jobs.watch_once(None).unwrap();
    assert_eq!(jobs.census().unwrap().unresolved, 0);
    assert_eq!(shown(&jobs)["state"], "ended");
    assert_eq!(jobs.show(None)["jobs"][0]["state"], "ended");
    assert!(table.signals().is_empty());
}

#[test]
fn a_group_that_outlived_its_first_process_is_never_dropped_from_a_full_history() {
    let job = record();
    let table = Table::with(vec![leader()]);
    let (_directory, jobs) = jobs_with(&job, &table);
    // Its parent is gone and it started a process Atlas never followed.
    let hidden = process(4401, later(2), 4400, 1);
    for batch in 0..8 {
        let mut running = vec![leader(), hidden.clone()];
        if batch == 0 {
            running.push(process(4400, later(1), 4400, 4312));
        }
        running.extend((0..100).map(|n| {
            let pid = 5000 + 100 * batch + n;
            process(pid, later(1), pid, 4312)
        }));
        *table.processes.lock().unwrap() = running;
        jobs.watch_once(None).unwrap();
    }
    let Some(Found::Record(saved)) = jobs.state().unwrap().store.read(&job.id) else {
        panic!("the record must remain readable");
    };
    assert!(!saved.history_incomplete);
    assert!(
        saved
            .pending_left
            .iter()
            .any(|left| left.pgid == Some(4400))
    );
}

#[test]
fn an_unchanged_running_job_retries_its_latest_unwritten_group_observation() {
    let mut job = record();
    let escaped = process(4400, later(2), 4400, 4312);
    let table = Table::with(vec![leader()]);
    let (directory, jobs) = jobs_with(&job, &table);
    let path = directory
        .path()
        .join("jobs")
        .join(format!("{}.json", job.id));
    let saved = path.with_extension("saved");
    job.adopted = true;
    job.seen = vec![leader().instance, escaped.instance];
    job.pending_left.push(observe::as_left(&escaped));
    std::fs::rename(&path, &saved).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert!(!jobs.state().unwrap().store.put(&job));
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(&saved, &path).unwrap();
    jobs.watch_once(None).unwrap();
    let written: Record = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(written, job);
    drop(jobs);
    table.processes.lock().unwrap().clear();
    let reopened = Jobs::open_in(
        directory.path(),
        PathBuf::from("/nonexistent"),
        UID,
        1 << 20,
        Box::new(Shared(table)),
        BOOT.into(),
    )
    .unwrap();
    assert_eq!(shown(&reopened)["left"], json!(job.pending_left));
}

#[test]
fn a_failed_lookup_preserves_other_confirmed_groups_across_restart() {
    let escaped = process(4400, later(2), 4400, 1);
    let missing = process(4500, later(3), 4500, 1);
    for mut job in [record(), ended_record(u64::MAX)] {
        job.seen = vec![missing.instance, escaped.instance];
        let table = Table::with(vec![escaped.clone()]);
        table.unreadable_pid.store(4500, Ordering::SeqCst);
        *table.next_census.lock().unwrap() = Some(Ok(vec![]));
        let (directory, jobs) = jobs_with(&job, &table);
        *table.next_census.lock().unwrap() = Some(Ok(vec![]));
        let reply = jobs.show(None);
        assert!(reply["reason"] == "unobserved" || reply["jobs"][0]["state"] == "running");
        drop(jobs);
        table.unreadable_pid.store(0, Ordering::SeqCst);
        table.processes.lock().unwrap().clear();
        let reopened = Jobs::open_in(
            directory.path(),
            PathBuf::from("/nonexistent"),
            UID,
            1 << 20,
            Box::new(Shared(table.clone())),
            BOOT.into(),
        )
        .unwrap();
        let reply = reopened.show(None);
        assert_eq!(
            reply["jobs"][0]["left"],
            json!([observe::as_left(&escaped)]),
            "{reply}"
        );
        assert!(table.signals().is_empty());
    }
}

#[test]
fn an_ended_jobs_new_group_is_saved_after_storage_recovers() {
    let escaped = process(4400, later(2), 4400, 1);
    let mut job = ended_record(u64::MAX);
    job.seen.push(escaped.instance);
    let table = Table::with(vec![escaped.clone()]);
    let (directory, jobs) = jobs_with(&job, &table);
    let path = directory
        .path()
        .join("jobs")
        .join(format!("{}.json", job.id));
    let saved = path.with_extension("saved");
    // Force a failed write after a successful read of this job.
    let mut state = jobs.state().unwrap();
    std::fs::rename(&path, &saved).unwrap();
    std::fs::create_dir(&path).unwrap();
    job.ended
        .as_mut()
        .unwrap()
        .left
        .push(observe::as_left(&escaped));
    assert!(!state.store.put(&job));
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(&saved, &path).unwrap();
    drop(state);
    table.processes.lock().unwrap().clear();
    jobs.watch_once(None).unwrap();
    drop(jobs);
    let store = Store::open(directory.path()).unwrap();
    assert!(matches!(store.read(&job.id), Some(Found::Record(found)) if *found == job));
}

#[test]
fn an_old_identity_cannot_acknowledge_an_ended_or_stopping_job() {
    for ended in [true, false] {
        let table = Table::with(vec![leader()]);
        let job = if ended { ended_record(5) } else { record() };
        let (_folder, jobs) = jobs_with(&job, &table);
        let mut expected = job.expected().unwrap();
        if !ended {
            let first = jobs.stop(&job.id, &expected, Duration::from_secs(5));
            assert_eq!(first["signalled"], "SIGTERM");
        }
        let sent = table.signals();
        expected.start = later(2);
        let reply = jobs.stop(&job.id, &expected, Duration::ZERO);
        assert_eq!(reply["reason"], "identity", "{reply}");
        assert_eq!(reply["uncertain"], false);
        assert_eq!(table.signals(), sent);
    }
}

#[test]
fn a_direct_stop_refreshes_descendants_of_an_ended_job_before_answering() {
    let escaped = process(4400, later(2), 4400, 1);
    let mut job = ended_record(5);
    job.seen.push(escaped.instance);
    let table = Table::with(vec![escaped.clone()]);
    let (_directory, jobs) = jobs_with(&job, &table);
    let stop = || jobs.stop(&job.id, &job.expected().unwrap(), Duration::ZERO);
    table.unreadable_pid.store(4400, Ordering::SeqCst);
    assert_eq!(stop()["reason"], "unobserved");
    table.unreadable_pid.store(0, Ordering::SeqCst);
    let reply = stop();
    assert_eq!(reply["alreadyEnded"], true);
    assert_eq!(reply["job"]["left"], json!([observe::as_left(&escaped)]));
    table.processes.lock().unwrap().clear();
    assert_eq!(stop()["job"]["left"], reply["job"]["left"]);
    assert!(table.signals().is_empty());
}

#[test]
fn an_unreadable_descendant_defers_completion_until_a_fresh_check_succeeds() {
    let escaped = process(4400, later(2), 4400, 1);
    let mut job = record();
    job.seen.push(escaped.instance);
    let table = Table::with(vec![escaped]);
    table.unreadable_pid.store(4400, Ordering::SeqCst);
    let (_directory, jobs) = jobs_with(&job, &table);
    let stop = jobs.stop(&job.id, &job.expected().unwrap(), Duration::ZERO);
    assert_eq!(stop["reason"], "unobserved");
    assert_eq!(jobs.show(None)["jobs"][0]["state"], "running");
    let all = jobs.stop_all(StopReason::Person);
    assert_eq!(all["stopping"], 0, "{all}");
    assert_eq!(all["ended"], 0);
    assert_eq!(all["unknown"], json!([{"id": job.id}]));
    table.unreadable_pid.store(0, Ordering::SeqCst);
    assert_eq!(jobs.show(None)["jobs"][0]["left"][0]["pid"], 4400);
    assert!(table.signals().is_empty());
}

#[test]
fn an_unreadable_seen_identity_blocks_idle_and_retention_until_it_can_be_checked() {
    let mut job = ended_record(5);
    job.seen.push(process(4400, later(2), 4400, 1).instance);
    let table = Table::with(vec![]);
    table.failing.store(true, Ordering::SeqCst);
    let (_directory, jobs) = jobs_with(&job, &table);
    jobs.watch_once(None).unwrap();
    assert_eq!(jobs.show(None)["reason"], "unobserved");
    table.failing.store(false, Ordering::SeqCst);
    assert_eq!(jobs.show(None)["jobs"][0]["left"], json!([]));
    assert!(table.signals().is_empty());
}

#[test]
fn reused_pids_and_previous_boot_descendants_never_become_survivors() {
    let escaped = process(4400, later(2), 4400, 1);
    for old_boot in [true, false] {
        let mut job = record();
        let mut seen = escaped.instance;
        if old_boot {
            job.boot = PREVIOUS_BOOT.into();
        } else {
            seen.start = later(1);
        }
        job.seen.push(seen);
        let table = Table::with(vec![escaped.clone()]);
        let (_directory, jobs) = jobs_with(&job, &table);
        assert_eq!(jobs.show(None)["jobs"][0]["left"], json!([]));
        assert!(table.signals().is_empty());
    }
}

#[test]
fn a_damaged_boot_never_proves_a_restart_or_permits_pruning() {
    let escaped = process(4400, later(2), 4400, 1);
    for boot in [
        BOOT[..35].to_owned(),
        BOOT.to_ascii_lowercase(),
        BOOT.replace('A', "G"),
        BOOT.replacen("0-", "-0", 1),
    ] {
        let mut without_leader = ended_record(5);
        (
            without_leader.pid,
            without_leader.start,
            without_leader.pgid,
        ) = (None, None, None);
        for mut job in [record(), ended_record(5), without_leader] {
            job.boot.clone_from(&boot);
            job.seen.push(escaped.instance);
            let table = Table::with(vec![escaped.clone()]);
            let (directory, jobs) = jobs_with(&job, &table);
            assert_eq!(jobs.show(None)["jobs"][0]["state"], "unknown", "{boot}");
            jobs.watch_once(Some(How::Person)).unwrap();
            let path = directory.path().join(format!("jobs/{ID}.json"));
            assert_eq!(
                std::fs::read(path).unwrap(),
                serde_json::to_vec(&job).unwrap()
            );
            assert!(table.signals().is_empty());
        }
    }
}

#[test]
fn a_foreign_uid_never_authorizes_pruning_a_helpers_survivor() {
    let escaped = process(4400, later(2), 4400, 1);
    let mut job = ended_record(5);
    job.uid = UID + 1;
    job.ended.as_mut().unwrap().left = vec![observe::as_left(&escaped)];
    let table = Table::with(vec![escaped]);
    let (directory, jobs) = jobs_with(&job, &table);
    let before = raw_job_files(directory.path());
    for _ in 0..2 {
        jobs.watch_once(None).unwrap();
        assert_eq!(raw_job_files(directory.path()), before);
        assert_eq!(jobs.show(None)["jobs"][0]["uid"], job.uid);
    }
    assert!(table.signals().is_empty());
}

#[test]
fn listing_jobs_refuses_when_the_bounded_scan_cannot_account_for_every_record() {
    let table = Table::with(vec![leader()]);
    let (directory, jobs) = jobs_with(&record(), &table);
    let folder = directory.path().join("jobs");
    for index in 0..atlas_core::record_folder::CLEANUP_ENTRIES {
        std::fs::write(folder.join(format!("unrelated-{index}")), "").unwrap();
    }
    let reply = jobs.show(None);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["reason"], "unobserved");
    assert!(
        reply["error"]
            .as_str()
            .unwrap()
            .contains("may still be running")
    );
    assert_eq!(jobs.show(Some(&record().id))["job"]["state"], "running");
}

#[test]
fn listing_jobs_refuses_when_the_records_folder_cannot_be_scanned() {
    let table = Table::with(vec![leader()]);
    let (directory, jobs) = jobs_with(&record(), &table);
    let folder = directory.path().join("jobs");
    std::fs::rename(&folder, directory.path().join("kept-jobs")).unwrap();
    std::fs::write(folder, "not a folder").unwrap();
    let reply = jobs.show(None);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["reason"], "unobserved");
}

/// Ways a scan of the records folder cannot account for every record.
#[derive(Clone, Copy, Debug)]
enum Incomplete {
    /// More entries than one scan reads.
    Bounded,
    /// A folder whose entries cannot be listed, though each record can
    /// still be read and written by its name.
    Unlistable,
}

impl Incomplete {
    fn apply(self, folder: &Path) {
        use std::os::unix::fs::PermissionsExt;
        match self {
            Self::Bounded => {
                for index in 0..atlas_core::record_folder::CLEANUP_ENTRIES {
                    std::fs::write(folder.join(format!("unrelated-{index}")), "").unwrap();
                }
            }
            Self::Unlistable => {
                std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o300)).unwrap();
            }
        }
    }

    fn restore(self, folder: &Path) {
        use std::os::unix::fs::PermissionsExt;
        match self {
            Self::Bounded => {
                for index in 0..atlas_core::record_folder::CLEANUP_ENTRIES {
                    std::fs::remove_file(folder.join(format!("unrelated-{index}"))).unwrap();
                }
            }
            Self::Unlistable => {
                std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)).unwrap();
            }
        }
    }
}

const INCOMPLETE: [Incomplete; 2] = [Incomplete::Bounded, Incomplete::Unlistable];

#[test]
fn an_incomplete_job_scan_never_becomes_a_complete_census() {
    for incomplete in INCOMPLETE {
        let table = Table::with(vec![leader()]);
        let (directory, jobs) = jobs_with(&record(), &table);
        let folder = directory.path().join("jobs");
        incomplete.apply(&folder);
        jobs.watch_once(None).unwrap();
        let census = jobs.census().unwrap();
        incomplete.restore(&folder);
        // The job known before is still counted, and the count says it may
        // not be every job.
        assert_eq!(
            json!(census),
            json!({"running": 1, "launching": 0, "unresolved": 0, "incomplete": true}),
            "{incomplete:?}"
        );
    }
}

#[tokio::test]
async fn an_incomplete_job_scan_refuses_a_new_launch_before_spawning() {
    for incomplete in INCOMPLETE {
        let (directory, jobs, table, start) =
            launching("#!/bin/sh\ntouch \"$0.ran\"\nread -r -t 20 go\n");
        let folder = directory.path().join("jobs");
        let before = raw_job_files(directory.path());
        incomplete.apply(&folder);
        let reply = jobs.start(start).await;
        incomplete.restore(&folder);
        assert_eq!(reply["ok"], false, "{incomplete:?}: {reply}");
        assert_eq!(reply["reason"], "unobserved", "{incomplete:?}: {reply}");
        assert_eq!(reply["uncertain"], false, "{incomplete:?}: {reply}");
        assert!(
            !directory.path().join("launcher.ran").exists(),
            "{incomplete:?}: the launcher ran"
        );
        assert_job_files_unchanged_except_scan_lock(directory.path(), &before);
        assert!(jobs.state().unwrap().launching.is_empty());
        assert!(table.signals().is_empty());
    }
}

#[test]
fn a_pid_reused_after_a_verified_reboot_does_not_prevent_retention_cleanup() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = Store::open(directory.path()).unwrap();
    let mut job = ended_record(1);
    job.uid = nix::unistd::getuid().as_raw();
    job.boot = atlas_core::process::boot().unwrap();
    job.ended.as_mut().unwrap().left.push(Left {
        pid: nix::unistd::getpid().as_raw(),
        pgid: Some(nix::unistd::getpgrp().as_raw()),
        name: "fixture".into(),
    });
    store.write(&job).unwrap();
    store.prune_scanned(u64::MAX, store.scan(), job.uid, &job.boot, &Live);
    assert!(store.holds(&job.id));
    job.boot = PREVIOUS_BOOT.to_owned();
    store.write(&job).unwrap();
    let current = atlas_core::process::boot().unwrap();
    store.prune_scanned(u64::MAX, store.scan(), job.uid, &current, &Live);
    assert!(!store.holds(&job.id));
}

#[test]
fn stopping_every_job_never_acknowledges_an_incomplete_inventory() {
    for incomplete in INCOMPLETE {
        let table = Table::with(vec![leader()]);
        let (directory, jobs) = jobs_with(&record(), &table);
        let folder = directory.path().join("jobs");
        incomplete.apply(&folder);
        let reply = jobs.stop_all(StopReason::Person);
        incomplete.restore(&folder);
        assert_eq!(reply["ok"], false, "{incomplete:?}: {reply}");
        assert_eq!(reply["uncertain"], true, "{incomplete:?}: {reply}");
        assert!(
            reply["error"]
                .as_str()
                .unwrap()
                .contains("may still be running"),
            "{reply}"
        );
        assert!(!reply.to_string().contains("nothing was signalled"));
        // The job known before the scan is still stopped.
        assert_eq!(table.signals(), [(4312, Signal::SIGTERM)], "{incomplete:?}");
        assert_eq!(shown(&jobs)["state"], "stopping");
    }
}

#[test]
fn a_temporary_scan_failure_does_not_end_job_supervision() {
    let table = Table::with(vec![leader()]);
    let (directory, jobs) = jobs_with(&record(), &table);
    let folder = directory.path().join("jobs");
    Incomplete::Unlistable.apply(&folder);
    let outcome = jobs.worker_outcome(Ok(jobs.watch_once(None)));
    let census = jobs.census().unwrap();
    Incomplete::Unlistable.restore(&folder);
    assert!(outcome.is_ok(), "{outcome:?}");
    assert!(census.incomplete, "{census:?}");
    assert!(!jobs.unavailable.load(Ordering::SeqCst));

    jobs.worker_outcome(Ok(jobs.watch_once(None))).unwrap();
    assert_eq!(
        json!(jobs.census().unwrap()),
        json!({"running": 1, "launching": 0, "unresolved": 0})
    );
    assert_eq!(shown(&jobs)["state"], "running");
    assert!(table.signals().is_empty());
}

#[test]
fn a_truncated_scan_does_not_abandon_a_previously_known_job() {
    for incomplete in INCOMPLETE {
        let table = Table::with(vec![leader()]);
        let mut due = record();
        due.ends_at = 0;
        let (directory, jobs) = jobs_with(&due, &table);
        let folder = directory.path().join("jobs");
        incomplete.apply(&folder);
        jobs.watch_once(None).unwrap();
        let stopped = jobs.stop(&due.id, &due.expected().unwrap(), Duration::ZERO);
        incomplete.restore(&folder);
        assert_eq!(table.signals(), [(4312, Signal::SIGTERM)], "{incomplete:?}");
        assert_eq!(
            stopped["alreadyStopping"], true,
            "{incomplete:?}: {stopped}"
        );
        // Inspect the stop saved by this pass. Showing the job would supervise it
        // again, possibly after the grace period while restoring a large folder.
        let Some(Found::Record(saved)) = jobs.state().unwrap().store.read(&due.id) else {
            panic!("missing stopped record for {incomplete:?}");
        };
        let job = json!(saved.view());
        assert_eq!(job["state"], "stopping", "{incomplete:?}: {job}");
        assert_eq!(job["signal"], "SIGTERM");
    }
}

#[test]
fn retention_does_not_delete_records_using_an_incomplete_inventory() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = Store::open(directory.path()).unwrap();
    let mut written = Vec::new();
    for number in 0..65 {
        let mut ended = record();
        ended.id = JobId::parse(&format!("{number:012x}")).unwrap();
        ended.state = JobState::Ended;
        ended.ended = Some(Ended {
            how: How::Exited,
            at: 5,
            signal: None,
            exit_code: None,
            exit_signal: None,
            left: Vec::new(),
        });
        store.write(&ended).unwrap();
        written.push(ended.id);
    }
    let folder = store.directory().to_owned();
    Incomplete::Bounded.apply(&folder);
    store.prune(u64::MAX);
    Incomplete::Bounded.restore(&folder);
    for id in &written {
        assert!(store.holds(id), "{id} was removed");
    }
    store.prune(u64::MAX);
    assert!(written.iter().all(|id| !store.holds(id)));
}

#[test]
fn an_identity_refusal_followed_by_a_stop_never_signals() {
    // The PID's group is another's now: its leader moved to a group whose
    // ID is not its own PID.
    let moved = process(4312, START, 9999, 1);
    let table = Table::with(vec![moved, process(4313, later(1), 9999, 4312)]);
    let (_folder, jobs) = jobs_with(&record(), &table);
    for _ in 0..3 {
        jobs.watch_once(Some(How::Person)).unwrap();
    }
    assert_eq!(shown(&jobs)["refused"], "identity");
    let refused = jobs.stop(
        &JobId::parse(ID).unwrap(),
        &record().expected().unwrap(),
        Duration::from_secs(1),
    );
    assert!(refused.get("signalled").is_none(), "{refused}");
    for _ in 0..3 {
        jobs.watch_once(Some(How::Person)).unwrap();
    }
    assert!(table.signals().is_empty(), "{:?}", table.signals());
}

#[test]
fn an_adopted_group_without_its_leader_is_reported_never_signalled() {
    let member = process(4313, later(1), 4312, 1);
    let table = Table::with(vec![member]);
    let (_folder, jobs) = jobs_with(&record(), &table);
    let job = shown(&jobs);
    assert_eq!(job["state"], "ended", "{job}");
    assert_eq!(job["how"], "leader-gone");
    assert_eq!(job["left"][0]["pid"], 4313);
    jobs.stop_all(StopReason::Person);
    jobs.watch_once(Some(How::OnConsole)).unwrap();
    assert!(table.signals().is_empty());
}

#[test]
fn a_record_whose_group_is_not_its_leaders_is_refused_on_load() {
    let mut corrupt = record();
    corrupt.pgid = Some(4313);
    let table = Table::with(vec![leader(), process(4313, later(1), 4313, 4312)]);
    let (_folder, jobs) = jobs_with(&corrupt, &table);
    assert_eq!(shown(&jobs)["state"], "unknown");
    jobs.stop_all(StopReason::Person);
    jobs.watch_once(Some(How::Person)).unwrap();
    assert!(table.signals().is_empty());
}

#[test]
fn an_invalid_stopping_record_remains_unknown_and_is_never_acknowledged_as_stopping() {
    let mut invalid = record();
    invalid.state = JobState::Stopping;
    invalid.ends_at = 0;
    let table = Table::with(vec![leader(), process(4313, later(1), 4312, 4312)]);
    let (folder, jobs) = jobs_with(&invalid, &table);
    std::fs::write(folder.path().join(format!("jobs/{ID}.log")), b"output\n").unwrap();
    let before = raw_job_files(folder.path());

    let job = shown(&jobs);
    assert_eq!(job["state"], "unknown", "{job}");
    assert_eq!(job["error"], UNREADABLE);
    for forced in [None, Some(How::Person), None, Some(How::OnConsole), None] {
        jobs.watch_once(forced).unwrap();
    }
    assert_eq!(
        json!(jobs.census().unwrap()),
        json!({"running": 0, "launching": 0, "unresolved": 1})
    );
    let stopped = jobs.stop(&record().id, &record().expected().unwrap(), Duration::ZERO);
    assert_eq!(stopped["ok"], false, "{stopped}");
    assert_eq!(stopped["reason"], "unknown");
    assert!(stopped.get("alreadyStopping").is_none(), "{stopped}");
    let all = jobs.stop_all(StopReason::Person);
    assert_eq!(all["stopping"], 0, "{all}");
    assert_eq!(all["unresolved"], json!([{"id": ID}]));
    jobs.watch_once(None).unwrap();
    assert!(table.signals().is_empty(), "{:?}", table.signals());
    assert_eq!(raw_job_files(folder.path()), before);
}

#[test]
fn a_failed_process_query_ends_nothing_and_is_tried_again() {
    let table = Table::with(vec![leader()]);
    let mut due = record();
    due.ends_at = 0;
    let (_folder, jobs) = jobs_with(&due, &table);
    table.failing.store(true, Ordering::SeqCst);
    jobs.watch_once(None).unwrap();
    jobs.watch_once(None).unwrap();
    let job = shown(&jobs);
    assert_eq!(job["state"], "stopping", "{job}");
    assert_eq!(job["refused"], "unobserved");
    assert!(table.signals().is_empty());

    table.failing.store(false, Ordering::SeqCst);
    table
        .processes
        .lock()
        .unwrap()
        .push(process(4400, later(2), 4400, 4312));
    jobs.watch_once(None).unwrap();
    assert_eq!(table.signals(), [(4312, Signal::SIGTERM)]);
    table.processes.lock().unwrap().clear();
    assert_eq!(shown(&jobs)["left"][0]["pgid"], 4400);
}

#[test]
fn a_failed_leader_check_keeps_known_group_changes_without_claiming_new_processes() {
    for stop in [false, true] {
        let job = record();
        let child = process(4400, later(2), 4312, 4312);
        let table = Table::with(vec![leader(), child]);
        let (_folder, jobs) = jobs_with(&job, &table);
        jobs.watch_once(None).unwrap();
        table.unreadable_pid.store(4312, Ordering::SeqCst);
        let escaped = process(4400, later(2), 4400, 4312);
        *table.processes.lock().unwrap() = vec![
            leader(),
            escaped.clone(),
            process(4500, later(3), 4500, 4312),
        ];
        if stop {
            let reply = jobs.stop(&job.id, &job.expected().unwrap(), Duration::ZERO);
            assert_eq!(reply["reason"], "unobserved");
        } else {
            assert_eq!(shown(&jobs)["state"], "running");
        }
        table.processes.lock().unwrap().clear();
        table.unreadable_pid.store(0, Ordering::SeqCst);
        assert_eq!(shown(&jobs)["left"], json!([observe::as_left(&escaped)]));
        assert!(table.signals().is_empty());
    }
}

#[test]
fn every_signal_is_decided_by_a_look_taken_right_before_it() {
    // The stop's own look finds the job; by the look right before TERM its
    // PID is another process's.
    let table = Table::with(vec![leader()]);
    let (_folder, jobs) = jobs_with(&record(), &table);
    table.reads.store(0, Ordering::SeqCst);
    table.reused_after.store(2, Ordering::SeqCst);
    let reply = jobs.stop(
        &JobId::parse(ID).unwrap(),
        &record().expected().unwrap(),
        Duration::from_secs(1),
    );
    assert!(reply.get("signalled").is_none(), "{reply}");
    assert!(table.signals().is_empty());
}

#[test]
fn a_stop_is_sent_even_when_its_record_cannot_be_written() {
    use std::os::unix::fs::PermissionsExt;

    let table = Table::with(vec![leader()]);
    let (folder, jobs) = jobs_with(&record(), &table);
    let records = folder.path().join("jobs");
    std::fs::set_permissions(&records, std::fs::Permissions::from_mode(0o500)).unwrap();
    jobs.watch_once(Some(How::Person)).unwrap();
    let job = shown(&jobs);
    std::fs::set_permissions(&records, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(table.signals(), [(4312, Signal::SIGTERM)]);
    assert_eq!(job["state"], "stopping", "kept in memory: {job}");
    assert_eq!(jobs.running().unwrap(), 1);
}

#[test]
fn the_log_of_an_ended_job_whose_processes_still_write_is_kept_in_bounds() {
    let table = Table::with(Vec::new());
    let mut ended = record();
    ended.state = JobState::Ended;
    ended.ended = Some(Ended {
        how: How::LeaderGone,
        at: now_ms(),
        signal: None,
        exit_code: None,
        exit_signal: None,
        left: vec![Left {
            pid: 4313,
            name: "sleep".into(),
            pgid: None,
        }],
    });
    let (folder, jobs) = jobs_with(&ended, &table);
    let log = folder.path().join(format!("jobs/{ID}.log"));
    std::fs::write(&log, vec![b'x'; 2 << 20]).unwrap();
    jobs.watch_once(None).unwrap();
    assert_eq!(std::fs::metadata(&log).unwrap().len(), 0);
    assert_eq!(shown(&jobs)["logResets"], 1);
}

#[test]
fn every_job_is_counted_from_the_records() {
    let table = Table::with(vec![leader()]);
    let (_folder, jobs) = jobs_with(&record(), &table);
    assert_eq!(jobs.running().unwrap(), 1);
    table.processes.lock().unwrap().clear();
    jobs.watch_once(None).unwrap();
    assert_eq!(jobs.running().unwrap(), 0);
    assert_eq!(shown(&jobs)["how"], "exited");
}

#[test]
fn two_reads_that_disagree_on_the_leader_say_nothing_about_the_group() {
    let listed = leader();
    let mut read_after = leader();
    read_after.instance.start = later(90);
    let seen = Observation {
        leader: Some(read_after),
        members: vec![listed],
        own_child: false,
    };
    assert_eq!(
        verdict(&record(), None, BOOT, UID, Some(&seen)),
        Verdict::Unknown
    );

    let mut owner = leader();
    owner.ruid = 501;
    owner.svuid = 501;
    let seen = Observation {
        leader: Some(owner),
        members: vec![leader()],
        own_child: false,
    };
    assert_eq!(
        verdict(&record(), None, BOOT, UID, Some(&seen)),
        Verdict::Unknown
    );

    // Read alive after a listing of its group that lacked it.
    let seen = Observation {
        leader: Some(leader()),
        members: vec![process(4313, later(1), 4312, 4312)],
        own_child: false,
    };
    assert_eq!(
        verdict(&record(), None, BOOT, UID, Some(&seen)),
        Verdict::Unknown
    );
}

#[test]
fn a_leader_replaced_while_its_group_is_listed_is_never_signalled() {
    let table = Table::with(vec![leader(), process(4313, later(1), 4312, 4312)]);
    let (_folder, jobs) = jobs_with(&record(), &table);
    table.replace_during_group.store(true, Ordering::SeqCst);
    let reply = jobs.stop(
        &JobId::parse(ID).unwrap(),
        &record().expected().unwrap(),
        Duration::from_secs(1),
    );
    assert!(reply.get("signalled").is_none(), "{reply}");
    for _ in 0..3 {
        jobs.watch_once(Some(How::Person)).unwrap();
    }
    assert!(table.signals().is_empty(), "{:?}", table.signals());
}

#[test]
fn a_record_that_cannot_be_read_is_counted_unresolved_and_named_by_a_stop_of_every_job() {
    let table = Table::with(vec![leader()]);
    let (folder, jobs) = jobs_with(&record(), &table);
    let other = JobId::parse("0123456789ab").unwrap();
    std::fs::write(folder.path().join(format!("jobs/{other}.json")), b"{").unwrap();
    jobs.watch_once(None).unwrap();
    assert_eq!(
        json!(jobs.census().unwrap()),
        json!({"running": 1, "launching": 0, "unresolved": 1})
    );
    let reply = jobs.stop_all(StopReason::Person);
    assert_eq!(reply["unresolved"], json!([{"id": other}]), "{reply}");
    assert_eq!(table.signals(), [(4312, Signal::SIGTERM)]);
}

/// Every reply as it goes on the wire: Atlas.app and older builds read
/// these keys and values.
#[test]
fn the_replies_keep_their_wire_shape() {
    let id = JobId::parse(ID).unwrap();
    let expect = record().expected().unwrap();
    let mut out = Vec::new();
    let table = Table::with(vec![leader()]);
    let (_f, jobs) = jobs_with(&record(), &table);
    out.push(("show-one", jobs.show(Some(&id))));
    out.push(("show-all", jobs.show(None)));
    out.push(("census", json!(jobs.census().unwrap())));
    out.push(("log-missing", jobs.log(&id, 10)));
    out.push((
        "show-unknown",
        jobs.show(Some(&JobId::parse("0123456789ab").unwrap())),
    ));
    out.push((
        "stop-unknown",
        jobs.stop(
            &JobId::parse("0123456789ab").unwrap(),
            &expect,
            Duration::from_secs(1),
        ),
    ));
    let mut wrong = expect.clone();
    wrong.pid += 1;
    out.push((
        "stop-identity",
        jobs.stop(&id, &wrong, Duration::from_secs(1)),
    ));
    out.push((
        "stop-signalled",
        jobs.stop(&id, &expect, Duration::from_secs(1)),
    ));
    out.push(("show-stopping", jobs.show(Some(&id))));
    out.push((
        "stop-already-stopping",
        jobs.stop(&id, &expect, Duration::from_secs(1)),
    ));
    out.push(("stop-all", jobs.stop_all(StopReason::Person)));
    let mut ended = record();
    ended.state = JobState::Ended;
    ended.adopted = true;
    ended.task = Key::parse("0123456789ab");
    ended.ended = Some(Ended {
        how: How::LeaderGone,
        at: 7,
        signal: Some("SIGTERM".into()),
        exit_code: Some(3),
        exit_signal: Some("SIGKILL".into()),
        left: vec![Left {
            pid: 4313,
            name: "sleep".into(),
            pgid: None,
        }],
    });
    let table = Table::with(vec![]);
    let (f, jobs) = jobs_with(&ended, &table);
    std::fs::write(f.path().join(format!("jobs/{ID}.log")), b"hello").unwrap();
    out.push(("show-ended", jobs.show(Some(&id))));
    out.push((
        "stop-ended",
        jobs.stop(&id, &expect, Duration::from_secs(1)),
    ));
    out.push(("log", jobs.log(&id, 3)));
    let table = Table::with(vec![leader()]);
    let mut due = record();
    due.ends_at = 0;
    let (_f, jobs) = jobs_with(&due, &table);
    table.failing.store(true, Ordering::SeqCst);
    jobs.watch_once(None).unwrap();
    jobs.watch_once(None).unwrap();
    out.push(("show-refused", jobs.show(Some(&id))));
    out.push(("stop-all-unobserved", jobs.stop_all(StopReason::OnConsole)));
    let t2 = Table::with(vec![leader()]);
    let (_g, j2) = jobs_with(&record(), &t2);
    t2.failing.store(true, Ordering::SeqCst);
    out.push((
        "stop-unobserved",
        j2.stop(&id, &expect, Duration::from_secs(1)),
    ));
    let table = Table::with(vec![leader()]);
    let (folder, jobs) = jobs_with(&record(), &table);
    let other = JobId::parse("0123456789ab").unwrap();
    std::fs::write(folder.path().join(format!("jobs/{other}.json")), b"{").unwrap();
    out.push(("show-all-unreadable", jobs.show(None)));
    out.push((
        "stop-unreadable",
        jobs.stop(&other, &expect, Duration::from_secs(1)),
    ));
    out.push(("stop-all-unreadable", jobs.stop_all(StopReason::Stopped)));
    let mut held = record();
    held.state = JobState::Stopping;
    held.stopping = Some(Stopping {
        refused: Some(JobRefusal::OtherAccount),
        stuck: Some(2),
        ..Stopping::new(How::Timeout, 1, 5)
    });
    let mut stranger = leader();
    stranger.uid = 501;
    stranger.ruid = 501;
    stranger.svuid = 501;
    let table = Table::with(vec![stranger]);
    let (_h, jobs) = jobs_with(&held, &table);
    out.push(("show-held", jobs.show(Some(&id))));
    out.push(("stop-all-held", jobs.stop_all(StopReason::Person)));
    out.push(("unconfirmed", unconfirmed(&record(), "said")));
    out.push((
        "limit",
        JobFailure::new(JobRefusal::Limit, "msg").into_value(),
    ));
    let expected = [
        (
            "show-one",
            r#"{"action":"show","job":{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"session":null,"start":[1761650000,123456],"startedAt":1,"state":"running","task":null,"uid":502},"ok":true,"op":"job"}"#,
        ),
        (
            "show-all",
            r#"{"action":"show","checkedSupervision":true,"jobs":[{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"session":null,"start":[1761650000,123456],"startedAt":1,"state":"running","task":null,"uid":502}],"ok":true,"op":"job"}"#,
        ),
        ("census", r#"{"launching":0,"running":1,"unresolved":0}"#),
        (
            "log-missing",
            r#"{"action":"log","data":"","id":"7c2e91a04b3f","logResets":0,"ok":true,"op":"job","outputTruncated":false,"size":0,"task":null}"#,
        ),
        (
            "show-unknown",
            r#"{"code":"job","error":"No background job with that ID is known in the helper","id":"0123456789ab","ok":false,"reason":"unknown","uncertain":false}"#,
        ),
        (
            "stop-unknown",
            r#"{"code":"job","error":"No background job with that ID is known in the helper","id":"0123456789ab","ok":false,"reason":"unknown","uncertain":false}"#,
        ),
        (
            "stop-identity",
            r#"{"code":"job","error":"The job is no longer the process Atlas started, so nothing was signalled","id":"7c2e91a04b3f","ok":false,"reason":"identity","uncertain":false}"#,
        ),
        (
            "stop-signalled",
            r#"{"action":"stop","job":{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"session":null,"signal":"SIGTERM","start":[1761650000,123456],"startedAt":1,"state":"stopping","task":null,"uid":502},"ok":true,"op":"job","signalled":"SIGTERM"}"#,
        ),
        (
            "show-stopping",
            r#"{"action":"show","job":{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"session":null,"signal":"SIGTERM","start":[1761650000,123456],"startedAt":1,"state":"stopping","task":null,"uid":502},"ok":true,"op":"job"}"#,
        ),
        (
            "stop-already-stopping",
            r#"{"action":"stop","alreadyStopping":true,"job":{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"session":null,"signal":"SIGTERM","start":[1761650000,123456],"startedAt":1,"state":"stopping","task":null,"uid":502},"ok":true,"op":"job"}"#,
        ),
        (
            "stop-all",
            r#"{"action":"stop-all","ended":0,"ok":true,"op":"job","refused":[],"stopping":1,"unknown":[],"unresolved":[]}"#,
        ),
        (
            "show-ended",
            r#"{"action":"show","job":{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endedAt":7,"endsAt":18446744073709551615,"exitCode":3,"exitSignal":"SIGKILL","how":"leader-gone","id":"7c2e91a04b3f","left":[{"name":"sleep","pid":4313}],"logResets":0,"name":"nc","pgid":4312,"pid":4312,"remaining":1,"session":null,"signal":"SIGTERM","start":[1761650000,123456],"startedAt":1,"state":"ended","task":"0123456789ab","uid":502},"ok":true,"op":"job"}"#,
        ),
        (
            "stop-ended",
            r#"{"action":"stop","alreadyEnded":true,"job":{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endedAt":7,"endsAt":18446744073709551615,"exitCode":3,"exitSignal":"SIGKILL","how":"leader-gone","id":"7c2e91a04b3f","left":[{"name":"sleep","pid":4313}],"logResets":0,"name":"nc","pgid":4312,"pid":4312,"remaining":1,"session":null,"signal":"SIGTERM","start":[1761650000,123456],"startedAt":1,"state":"ended","task":"0123456789ab","uid":502},"ok":true,"op":"job"}"#,
        ),
        (
            "log",
            r#"{"action":"log","data":"bGxv","id":"7c2e91a04b3f","logResets":0,"ok":true,"op":"job","outputTruncated":true,"size":5,"task":"0123456789ab"}"#,
        ),
        (
            "show-refused",
            r#"{"action":"show","job":{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":0,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"refused":"unobserved","session":null,"signal":null,"start":[1761650000,123456],"startedAt":1,"state":"stopping","task":null,"uid":502},"ok":true,"op":"job"}"#,
        ),
        (
            "stop-all-unobserved",
            r#"{"action":"stop-all","ended":0,"ok":true,"op":"job","refused":[],"stopping":0,"unknown":[{"id":"7c2e91a04b3f"}],"unresolved":[]}"#,
        ),
        (
            "stop-unobserved",
            r#"{"code":"job","error":"Atlas could not read the job's processes, so nothing was signalled; try again","id":"7c2e91a04b3f","ok":false,"reason":"unobserved","uncertain":false}"#,
        ),
        (
            "show-all-unreadable",
            r#"{"action":"show","checkedSupervision":true,"jobs":[{"error":"Atlas cannot tell whether this job's process is running","id":"0123456789ab","state":"unknown"},{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"session":null,"start":[1761650000,123456],"startedAt":1,"state":"running","task":null,"uid":502}],"ok":true,"op":"job"}"#,
        ),
        (
            "stop-unreadable",
            r#"{"code":"job","error":"Atlas cannot tell whether this job's process is running","id":"0123456789ab","ok":false,"reason":"unknown","uncertain":false}"#,
        ),
        (
            "stop-all-unreadable",
            r#"{"action":"stop-all","ended":0,"ok":true,"op":"job","refused":[],"stopping":1,"unknown":[],"unresolved":[{"id":"0123456789ab"}]}"#,
        ),
        (
            "show-held",
            r#"{"action":"show","job":{"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"refused":"other-account","remaining":2,"session":null,"signal":null,"start":[1761650000,123456],"startedAt":1,"state":"stopping","task":null,"uid":502},"ok":true,"op":"job"}"#,
        ),
        (
            "stop-all-held",
            r#"{"action":"stop-all","ended":0,"ok":true,"op":"job","refused":[{"id":"7c2e91a04b3f","reason":"other-account"}],"stopping":0,"unknown":[],"unresolved":[]}"#,
        ),
        (
            "unconfirmed",
            r#"{"code":"job","error":"said","id":"7c2e91a04b3f","job":{"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"session":null,"start":[1761650000,123456],"startedAt":1,"state":"running","task":null,"uid":502},"ok":false,"reason":"unconfirmed","uncertain":true}"#,
        ),
        (
            "limit",
            r#"{"code":"job","error":"msg","ok":false,"reason":"limit","uncertain":false}"#,
        ),
    ];
    assert_eq!(out.len(), expected.len());
    for ((name, value), (expected_name, expected)) in out.iter().zip(expected) {
        assert_eq!(*name, expected_name);
        assert_eq!(serde_json::to_string(value).unwrap(), expected, "{name}");
    }
}

#[tokio::test]
async fn a_failed_supervisor_never_reports_a_settled_job() {
    let table = Table::with(vec![leader()]);
    let (folder, jobs) = jobs_with(&record(), &table);
    let jobs = Arc::new(jobs);
    let path = folder.path().join(format!("jobs/{ID}.json"));
    let unreadable = folder.path().join("jobs/0123456789ab.json");
    std::fs::write(&unreadable, b"{").unwrap();
    jobs.watch_once(None).unwrap();
    let before = std::fs::read(&path).unwrap();
    table.panic_on_read.store(true, Ordering::SeqCst);
    let (_stopping, stopped) = tokio::sync::watch::channel(false);
    let mut supervisor = Box::pin(supervise(
        jobs.clone(),
        folder.path().join("stop"),
        || false,
        stopped,
    ));
    // Poll directly so the first timer is registered without running a blocking worker.
    // Resume real time before joining that worker: paused-time auto-advance must not
    // race its readiness or turn the outer watchdog into an immediate timeout.
    tokio::time::pause();
    assert!(
        std::future::poll_fn(|cx| Poll::Ready(supervisor.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    tokio::time::advance(Duration::from_millis(999)).await;
    assert!(
        std::future::poll_fn(|cx| Poll::Ready(supervisor.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    assert!(!jobs.unavailable.load(Ordering::SeqCst));
    tokio::time::advance(Duration::from_millis(1)).await;
    tokio::time::resume();
    let outcome = tokio::time::timeout(Duration::from_secs(10), supervisor)
        .await
        .unwrap();
    let error = outcome.unwrap_err();
    assert_eq!(error.code, Code::Job);
    let cause = std::error::Error::source(&error)
        .unwrap()
        .downcast_ref::<tokio::task::JoinError>()
        .unwrap();
    assert!(cause.is_panic());
    assert!(!json!(error).to_string().contains("private worker cause"));
    assert!(jobs.census().is_err());
    assert!(jobs.running().is_err());
    assert!(jobs.folder().is_err());
    assert!(jobs.interval().is_err());
    assert!(jobs.watch_once(None).is_err());
    for reply in [
        jobs.show(None),
        jobs.log(&record().id, 10),
        jobs.stop(&record().id, &record().expected().unwrap(), Duration::ZERO),
        jobs.stop_all(StopReason::Person),
        jobs.start(JobStart {
            argv: vec!["/usr/bin/true".into()],
            lifetime: Duration::from_secs(60),
            name: None,
            task: None,
            session: None,
        })
        .await,
    ] {
        assert_eq!(reply["ok"], false, "{reply}");
        assert_eq!(reply["code"], "job", "{reply}");
        assert!(reply.get("job").is_none(), "{reply}");
    }
    assert_eq!(std::fs::read(path).unwrap(), before);
    assert_eq!(std::fs::read(unreadable).unwrap(), b"{");
    let state = jobs
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert_eq!((state.running, state.unresolved), (1, 1));
    assert!(table.signals().is_empty());
    assert!(jobs.unavailable.load(Ordering::SeqCst));
}

#[test]
fn a_cancelled_queued_watch_makes_supervision_unavailable() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    let table = Table::with(vec![leader()]);
    let (_folder, jobs) = jobs_with(&record(), &table);
    let jobs = Arc::new(jobs);
    let (entered, started) = tokio::sync::oneshot::channel();
    let (release, waiting) = std::sync::mpsc::channel();
    runtime.block_on(async {
        let blocker = tokio::task::spawn_blocking(move || {
            entered.send(()).unwrap();
            waiting.recv_timeout(Duration::from_secs(10)).unwrap();
        });
        started.await.unwrap();
        let watched = jobs.clone();
        let queued = tokio::task::spawn_blocking(move || watched.watch_once(None));
        queued.abort();
        release.send(()).unwrap();
        blocker.await.unwrap();
        let outcome = queued.await;
        let error = jobs.worker_outcome(outcome).unwrap_err();
        assert!(
            std::error::Error::source(&error)
                .unwrap()
                .downcast_ref::<tokio::task::JoinError>()
                .unwrap()
                .is_cancelled()
        );
        assert!(jobs.census().is_err());
        assert_eq!(jobs.state.lock().unwrap().running, 1);
        assert!(table.signals().is_empty());
    });
}

#[test]
fn poisoned_job_state_is_unavailable_until_reopened() {
    let table = Table::with(vec![leader()]);
    let (folder, jobs) = jobs_with(&record(), &table);
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _state = jobs.state.lock().unwrap();
            panic!("private poison cause");
        }))
        .is_err()
    );
    assert!(jobs.census().is_err());
    jobs.state.clear_poison();
    assert!(
        jobs.census().is_err(),
        "clearing poison cannot restore supervision"
    );
    assert_eq!(jobs.state.lock().unwrap().running, 1);
    assert_eq!(jobs.show(None)["code"], "job");
    let reopened = Jobs::open_in(
        folder.path(),
        PathBuf::from("/nonexistent"),
        UID,
        LOG_LIMIT,
        Box::new(Shared(table.clone())),
        BOOT.into(),
    )
    .unwrap();
    assert_eq!(reopened.running().unwrap(), 1);
    assert_eq!(shown(&reopened)["state"], "running");
    assert!(table.signals().is_empty());
}

#[tokio::test]
async fn stopping_supervision_joins_the_in_flight_worker() {
    let table = Table::with(vec![leader()]);
    let (folder, jobs) = jobs_with(&record(), &table);
    let jobs = Arc::new(jobs);
    let (entered, watching) = tokio::sync::oneshot::channel();
    let (release, waiting) = std::sync::mpsc::channel();
    *table.watching.lock().unwrap() = Some((entered, waiting));
    let (stopping, stopped) = tokio::sync::watch::channel(false);
    let mut supervisor = Box::pin(supervise(
        jobs.clone(),
        folder.path().join("stop"),
        || false,
        stopped,
    ));
    // Register and advance only the first sampling timer. The real worker handshake
    // and its shutdown watchdog run after resuming real time, without auto-advance.
    tokio::time::pause();
    assert!(
        std::future::poll_fn(|cx| Poll::Ready(supervisor.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    tokio::time::advance(Duration::from_millis(999)).await;
    assert!(
        std::future::poll_fn(|cx| Poll::Ready(supervisor.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    assert!(table.watching.lock().unwrap().is_some());
    tokio::time::advance(Duration::from_millis(1)).await;
    tokio::time::resume();
    let supervisor = tokio::spawn(supervisor);
    tokio::time::timeout(Duration::from_secs(10), watching)
        .await
        .unwrap()
        .unwrap();
    stopping.send_replace(true);
    assert!(
        !supervisor.is_finished(),
        "the worker still owns its observation"
    );
    release.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(10), supervisor)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(jobs.running().unwrap(), 1);
    assert!(table.signals().is_empty());
}

#[tokio::test]
async fn failed_observation_preserves_records_and_child_identity() {
    use std::os::unix::fs::PermissionsExt;
    for failure in ["unavailable", "poisoned"] {
        let table = Table::with(vec![leader()]);
        let (folder, mut jobs) = jobs_with(&record(), &table);
        let launcher = folder.path().join("launcher");
        // The input pipe holds this disposable launcher; its timeout bounds a broken test.
        std::fs::write(&launcher, "#!/bin/sh\nread -r -t 20 go\n").unwrap();
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o700)).unwrap();
        jobs.launcher = launcher;
        let jobs = Arc::new(jobs);
        let start = JobStart {
            argv: vec!["/usr/bin/true".into()],
            lifetime: Duration::from_secs(60),
            name: None,
            task: None,
            session: None,
        };
        let prepared = jobs.prepare(&start).unwrap();
        let id = prepared.record.id.clone();
        let path = folder.path().join(format!("jobs/{id}.json"));
        let before = std::fs::read(&path).unwrap();
        match failure {
            "poisoned" => assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _state = jobs.state.lock().unwrap();
                    panic!("private poison cause");
                }))
                .is_err()
            ),
            _ => jobs.fail_supervision(),
        }
        let reply = jobs.launch(prepared, &start).await;
        assert_eq!(reply["uncertain"], true, "{reply}");
        assert_eq!(reply["job"]["id"], id.as_str());
        assert_eq!(std::fs::read(path).unwrap(), before);
        assert!(jobs.census().is_err());
        assert!(table.signals().is_empty());
        let mut child = {
            let mut state = jobs
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            assert!(state.launching.contains(&id));
            state.children.remove(&id).unwrap()
        };
        let pid = child.id().unwrap();
        let identity = atlas_core::process::start(i32::try_from(pid).unwrap()).unwrap();
        assert!(
            child.try_wait().unwrap().is_none(),
            "the child was retained alive"
        );
        assert_eq!(
            atlas_core::process::start(i32::try_from(pid).unwrap()).unwrap(),
            identity
        );
        child.kill().await.unwrap();
    }
}

#[tokio::test]
async fn an_unwritable_launch_record_does_not_disable_supervision() {
    use std::os::unix::fs::PermissionsExt;
    let table = Table::with(vec![leader()]);
    let (folder, mut jobs) = jobs_with(&record(), &table);
    let launcher = folder.path().join("launcher");
    std::fs::write(&launcher, "#!/bin/sh\nread -r -t 20 go\n").unwrap();
    std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o700)).unwrap();
    jobs.launcher = launcher;
    let jobs = Arc::new(jobs);
    let start = JobStart {
        argv: vec!["/usr/bin/true".into()],
        lifetime: Duration::from_secs(60),
        name: None,
        task: None,
        session: None,
    };
    let prepared = jobs.prepare(&start).unwrap();
    let id = prepared.record.id.clone();
    let path = folder.path().join(format!("jobs/{id}.json"));
    let log = folder.path().join(format!("jobs/{id}.log"));
    // Refuse the record write while still allowing record and log cleanup.
    std::fs::create_dir(path.with_extension("json.partial")).unwrap();
    let reply = jobs.launch(prepared, &start).await;
    assert_eq!(
        reply,
        json!({
            "ok": false,
            "code": "spawn-failed",
            "error": "The job's process could not be observed or recorded",
            "uncertain": false,
        })
    );
    assert!(!path.exists());
    assert!(!log.exists());
    assert!(jobs.state().unwrap().children.is_empty());
    assert_eq!(jobs.census().unwrap().running, 1);
    assert_eq!(jobs.show(Some(&record().id))["ok"], true);
    assert!(table.signals().is_empty());
}

/// Jobs whose launcher is `script`, with a start of `/usr/bin/true` for it.
fn launching(script: &str) -> (tempfile::TempDir, Arc<Jobs>, Arc<Table>, JobStart) {
    use std::os::unix::fs::PermissionsExt;
    let table = Table::with(vec![leader()]);
    let (folder, mut jobs) = jobs_with(&record(), &table);
    let launcher = folder.path().join("launcher");
    std::fs::write(&launcher, script).unwrap();
    std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o700)).unwrap();
    jobs.launcher = launcher;
    let start = JobStart {
        argv: vec!["/usr/bin/true".into()],
        lifetime: Duration::from_secs(60),
        name: None,
        task: None,
        session: None,
    };
    (folder, Arc::new(jobs), table, start)
}

/// A launcher that reads its go and ends before it makes a session of its own.
const ENDS_BEFORE_SETSID: &str = "#!/bin/sh\nread -r -t 20 go\n";

#[tokio::test]
async fn a_launcher_whose_wait_fails_remains_owned_and_unconfirmed() {
    let (folder, jobs, table, start) = launching(ENDS_BEFORE_SETSID);
    let prepared = jobs.prepare(&start).unwrap();
    let id = prepared.record.id.clone();
    let log = folder.path().join(format!("jobs/{id}.log"));
    *jobs.wait_fault.lock().unwrap() = Some(launch::WaitFault::Fails);
    let reply = jobs.launch(prepared, &start).await;
    assert_eq!(reply["uncertain"], true, "{reply}");
    assert_eq!(reply["reason"], "unconfirmed", "{reply}");
    assert_eq!(reply["job"]["id"], id.as_str());
    let mut child = {
        let mut state = jobs.state().unwrap();
        assert!(matches!(state.store.read(&id), Some(Found::Record(_))));
        state
            .presession
            .remove(&id)
            .expect("the launcher stays owned")
    };
    assert!(log.exists());
    assert!(table.signals().is_empty());
    child.wait().await.unwrap();
}

#[tokio::test]
async fn a_launcher_is_retained_when_cleanup_times_out_after_its_record_write_fails() {
    let (folder, jobs, table, start) = launching(ENDS_BEFORE_SETSID);
    let prepared = jobs.prepare(&start).unwrap();
    let id = prepared.record.id.clone();
    let path = folder.path().join(format!("jobs/{id}.json"));
    let log = folder.path().join(format!("jobs/{id}.log"));
    std::fs::create_dir(path.with_extension("json.partial")).unwrap();
    *jobs.wait_fault.lock().unwrap() = Some(launch::WaitFault::Hangs);
    // Waiting never ends, so only the reap limit ends it; paused time lets
    // that limit pass once nothing else is left to do.
    tokio::time::pause();
    let reply = jobs.launch(prepared, &start).await;
    tokio::time::resume();
    assert_eq!(reply["uncertain"], true, "{reply}");
    assert_eq!(reply["reason"], "unconfirmed", "{reply}");
    let mut child = {
        let mut state = jobs.state().unwrap();
        let Some(Found::Record(kept)) = state.store.read(&id) else {
            panic!("the launcher's record was lost");
        };
        let child = state
            .presession
            .remove(&id)
            .expect("the launcher stays owned");
        assert_eq!(kept.pid, child.id().map(|pid| i32::try_from(pid).unwrap()));
        child
    };
    assert_eq!(reply["job"]["pid"], json!(child.id()));
    assert!(log.exists());
    assert!(table.signals().is_empty());
    tokio::time::timeout(Duration::from_secs(10), child.wait())
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn a_launcher_kept_before_its_own_session_is_reaped_once_it_exits_and_never_signalled() {
    for unrecorded in [false, true] {
        let (folder, jobs, table, start) = launching(ENDS_BEFORE_SETSID);
        let prepared = jobs.prepare(&start).unwrap();
        let id = prepared.record.id.clone();
        if unrecorded {
            let path = folder.path().join(format!("jobs/{id}.json"));
            std::fs::create_dir(path.with_extension("json.partial")).unwrap();
        }
        *jobs.wait_fault.lock().unwrap() = Some(launch::WaitFault::Fails);
        let reply = jobs.launch(prepared, &start).await;
        jobs.state().unwrap().launching.remove(&id);
        assert_eq!(reply["uncertain"], true, "{reply}");
        let pid = i32::try_from(reply["job"]["pid"].as_i64().unwrap()).unwrap();
        let started: Start = serde_json::from_value(reply["job"]["start"].clone()).unwrap();

        // Ended, or killed by its cleanup, it is left unreaped; wait until
        // the kernel shows it so. Outer watchdog only.
        let until = Instant::now() + Duration::from_secs(10);
        while !atlas_core::process::info(pid)
            .unwrap()
            .is_some_and(|info| info.zombie)
        {
            assert!(Instant::now() < until, "the launcher never exited");
            std::thread::yield_now();
        }
        // As the kernel sees it: it never left the daemon's process group.
        let mut exited = process(pid, started, 9999, 1);
        exited.zombie = true;
        table.processes.lock().unwrap().push(exited);

        jobs.watch_once(None).unwrap();
        jobs.stop_all(StopReason::Person);
        jobs.watch_once(None).unwrap();
        let job = jobs.show(Some(&id))["job"].clone();
        assert_eq!(job["state"], "ended", "unrecorded {unrecorded}: {job}");
        assert_eq!(jobs.census().unwrap().running, 1, "only the fixture's job");
        assert!(
            atlas_core::process::info(pid)
                .unwrap()
                .is_none_or(|info| info.instance.start != started),
            "the launcher was reaped"
        );
        // Only the fixture's own job is stopped; nothing reaches the launcher
        // or the group it was started in.
        assert_eq!(table.signals(), [(4312, Signal::SIGTERM)]);
    }
}

#[tokio::test]
async fn a_launcher_is_forgotten_only_after_waiting_returns_its_exit_status() {
    let (folder, jobs, table, start) = launching(ENDS_BEFORE_SETSID);
    let prepared = jobs.prepare(&start).unwrap();
    let id = prepared.record.id.clone();
    let reply = jobs.launch(prepared, &start).await;
    assert_eq!(reply["code"], "spawn-failed", "{reply}");
    assert_eq!(reply["uncertain"], false, "{reply}");
    assert!(!folder.path().join(format!("jobs/{id}.json")).exists());
    assert!(!folder.path().join(format!("jobs/{id}.log")).exists());
    assert!(jobs.state().unwrap().children.is_empty());
    assert!(table.signals().is_empty());
}

#[tokio::test]
async fn a_panicked_launch_confirmation_retains_the_launched_child() {
    use std::os::unix::fs::PermissionsExt;
    let table = Table::with(vec![leader()]);
    let (folder, mut jobs) = jobs_with(&record(), &table);
    let launcher = folder.path().join("launcher");
    // This protocol stand-in has a bounded lifetime; it never receives a group signal.
    std::fs::write(
        &launcher,
        "#!/bin/sh\nread -r -t 20 go\nprintf 'setsid\\n'\nexec 1>&-\nexec /bin/sleep 20\n",
    )
    .unwrap();
    std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o700)).unwrap();
    jobs.launcher = launcher;
    let jobs = Arc::new(jobs);
    let start = JobStart {
        argv: vec!["/usr/bin/true".into()],
        lifetime: Duration::from_secs(60),
        name: None,
        task: None,
        session: None,
    };
    let prepared = jobs.prepare(&start).unwrap();
    let id = prepared.record.id.clone();
    table.panic_on_read.store(true, Ordering::SeqCst);
    let reply = jobs.launch(prepared, &start).await;
    assert_eq!(reply["uncertain"], true, "{reply}");
    assert!(jobs.census().is_err());
    let mut child = {
        let mut state = jobs
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Found::Record(record) = state.store.read(&id).unwrap() else {
            panic!("record was lost")
        };
        assert_eq!(record.state, JobState::Launched);
        let child = state.children.remove(&id).unwrap();
        assert_eq!(
            record.pid,
            child.id().map(|pid| i32::try_from(pid).unwrap())
        );
        assert_eq!(
            record.start,
            Some(atlas_core::process::start(record.pid.unwrap()).unwrap())
        );
        child
    };
    assert!(child.try_wait().unwrap().is_none());
    assert!(table.signals().is_empty());
    child.kill().await.unwrap();
}

#[test]
fn reopened_jobs_are_adopted_by_fresh_identity() {
    let table = Table::with(vec![leader()]);
    let (folder, jobs) = jobs_with(&record(), &table);
    let unreadable = folder.path().join("jobs/0123456789ab.json");
    std::fs::write(&unreadable, b"{").unwrap();
    jobs.fail_supervision();
    drop(jobs);
    let reopen = || {
        Jobs::open_in(
            folder.path(),
            PathBuf::from("/nonexistent"),
            UID,
            LOG_LIMIT,
            Box::new(Shared(table.clone())),
            BOOT.into(),
        )
        .unwrap()
    };
    let adopted = reopen();
    assert_eq!(shown(&adopted)["state"], "running");
    assert_eq!(shown(&adopted)["adopted"], true);
    assert_eq!(adopted.census().unwrap().unresolved, 1);
    drop(adopted);
    *table.processes.lock().unwrap() = vec![process(4312, later(1), 4312, 1)];
    let refused = reopen();
    let reply = refused.stop(&record().id, &record().expected().unwrap(), Duration::ZERO);
    assert!(reply.get("signalled").is_none(), "{reply}");
    assert_eq!(shown(&refused)["state"], "ended");
    assert_eq!(std::fs::read(unreadable).unwrap(), b"{");
    assert!(table.signals().is_empty());
}

fn raw_job_files(folder: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    std::fs::read_dir(folder.join("jobs"))
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let bytes = std::fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect()
}

fn assert_scan_lock(folder: &Path) {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let path = folder.join(".lock");
    let metadata = std::fs::symlink_metadata(&path).unwrap();
    assert!(metadata.is_file());
    assert_eq!(metadata.uid(), nix::unistd::getuid().as_raw());
    assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::read(path).unwrap(), b"");
}

fn assert_job_files_unchanged_except_scan_lock(
    folder: &Path,
    before: &std::collections::BTreeMap<PathBuf, Vec<u8>>,
) {
    let mut after = raw_job_files(folder);
    let lock = folder.join("jobs/.lock");
    if !before.contains_key(&lock) && after.contains_key(&lock) {
        assert_scan_lock(&folder.join("jobs"));
        after.remove(&lock);
    }
    assert_eq!(&after, before);
}

#[tokio::test]
async fn refused_raw_job_fields_never_signal_or_rewrite_the_running_job() {
    use crate::daemon::serve::tests::exchange_with_jobs;

    let table = Table::with(vec![leader()]);
    let (folder, jobs) = jobs_with(&record(), &table);
    let jobs = Arc::new(jobs);
    let before = raw_job_files(folder.path());
    let reads = table.reads.load(Ordering::SeqCst);
    let expected = json!(record().expected().unwrap());
    let start = json!({"op":"job","action":"start","argv":["/usr/bin/true"],
        "uid":UID,"lifetimeMs":1000,"name":"job","task":"123456abcdef",
        "hostSession":"abcdef123456","session":{"securitySessionId":42,"displayId":7}});
    let stop = json!({"op":"job","action":"stop","id":ID,"expect":expected,"graceMs":1000});
    let all = json!({"op":"job","action":"stop-all","reason":"person"});
    let mut refused = Vec::new();
    for (request, fields) in [
        (&start, &["op", "action", "argv", "uid", "lifetimeMs"][..]),
        (&stop, &["op", "action", "id", "expect"][..]),
        (&all, &["op", "action", "reason"][..]),
    ] {
        for field in fields {
            let mut missing = (*request).clone();
            missing.as_object_mut().unwrap().remove(*field);
            refused.push(missing.to_string());
            for value in [Value::Null, json!(true), json!([]), json!({})] {
                let mut malformed = (*request).clone();
                malformed[*field] = value;
                refused.push(malformed.to_string());
            }
        }
    }
    for field in ["name", "task", "hostSession", "session"] {
        for value in [json!(true), json!(7), json!([]), json!({})] {
            let mut malformed = start.clone();
            malformed[field] = value;
            refused.push(malformed.to_string());
        }
    }
    for field in ["boot", "pid", "start", "pgid"] {
        let mut missing = stop.clone();
        missing["expect"].as_object_mut().unwrap().remove(field);
        refused.push(missing.to_string());
        for value in [Value::Null, json!(true), json!([]), json!({})] {
            let mut malformed = stop.clone();
            malformed["expect"][field] = value;
            refused.push(malformed.to_string());
        }
    }
    for (request, field, value) in [
        (&start, "argv", json!([])),
        (&start, "argv", json!([""])),
        (&start, "argv", json!(["/usr/bin/true", null])),
        (&start, "lifetimeMs", json!(999)),
        (&start, "lifetimeMs", json!(86400001)),
        (&start, "uid", json!(-1)),
        (&start, "uid", json!(4294967296_u64)),
        (&start, "name", json!("")),
        (&start, "name", json!("é".repeat(65))),
        (&start, "name", json!("a\nb")),
        (&start, "task", json!("ABCDEF123456")),
        (&start, "hostSession", json!("../session")),
        (&start, "session", json!({"securitySessionId":42})),
        (
            &start,
            "session",
            json!({"securitySessionId":42,"displayId":7,"uid":UID}),
        ),
        (&stop, "id", json!("7C2E91A04B3F")),
        (&stop, "id", json!("7c2e91a04b3")),
        (&stop, "graceMs", json!(999)),
        (&stop, "graceMs", json!(60001)),
        (&stop, "graceMs", json!("1000")),
        (
            &stop,
            "expect",
            json!({"boot":BOOT,"pid":4312,"start":START,"pgid":4312,"uid":UID}),
        ),
        (&all, "reason", json!("later")),
    ] {
        let mut malformed = (*request).clone();
        malformed[field] = value;
        refused.push(malformed.to_string());
    }
    refused.push(format!(
        r#"{{"op":"job","action":"stop","id":"{ID}","expect":{{"boot":"{BOOT}","pid":4312,"\u0070id":null,"start":{start},"pgid":4312}}}}"#,
        start = json!(START)
    ));
    for request in refused {
        let replies = exchange_with_jobs(jobs.clone(), &request).await;
        assert_eq!(replies.len(), 1, "{request}: {replies:?}");
        assert_eq!(replies[0]["code"], "bad-request", "{request}: {replies:?}");
        assert_eq!(replies[0]["uncertain"], false, "{request}");
        assert!(table.signals().is_empty(), "{request}");
        assert_eq!(table.reads.load(Ordering::SeqCst), reads, "{request}");
        assert_eq!(raw_job_files(folder.path()), before, "{request}");
    }

    let replies = exchange_with_jobs(jobs, &stop.to_string()).await;
    assert_eq!(replies[0]["ok"], true, "{replies:?}");
    assert_eq!(table.signals(), [(4312, Signal::SIGTERM)]);
    assert!(table.reads.load(Ordering::SeqCst) > reads);
    assert_ne!(raw_job_files(folder.path()), before);
}

#[tokio::test]
async fn raw_job_stop_defaults_and_duplicate_members_keep_the_selected_effect() {
    use crate::daemon::serve::tests::exchange_with_jobs;

    let expected = json!(record().expected().unwrap());
    for (fields, grace) in [
        (String::new(), 5000),
        (r#", "graceMs":null"#.into(), 5000),
        (r#", "graceMs":0,"graceMs":1000"#.into(), 1000),
        (r#", "graceMs":1000,"\u0067raceMs":null"#.into(), 5000),
        (r#", "other":null,"other":true"#.into(), 5000),
        (
            format!(
                r#", "expect":{{"pid":null,"boot":"{BOOT}","start":{start},"pgid":4312,"\u0070id":4312}}"#,
                start = json!(START)
            ),
            5000,
        ),
    ] {
        let table = Table::with(vec![leader()]);
        let (folder, jobs) = jobs_with(&record(), &table);
        let jobs = Arc::new(jobs);
        let request = format!(
            r#"{{"op":"unknown","op":"job","action":"stop","id":"{ID}","expect":{expected}{fields}}}"#
        );
        let replies = exchange_with_jobs(jobs.clone(), &request).await;
        assert_eq!(replies[0]["ok"], true, "{request}: {replies:?}");
        assert_eq!(table.signals(), [(4312, Signal::SIGTERM)], "{request}");
        let stored: Record = serde_json::from_slice(
            &std::fs::read(folder.path().join("jobs").join(format!("{ID}.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(stored.state, JobState::Stopping, "{request}");
        assert_eq!(stored.stopping.unwrap().grace_ms, grace, "{request}");
        assert!(jobs.state().unwrap().children.is_empty());
    }
}

#[tokio::test]
async fn raw_job_stop_all_reasons_signal_only_the_recorded_group() {
    use crate::daemon::serve::tests::exchange_with_jobs;

    for reason in [
        json!("person"),
        json!("on-console"),
        json!("stopped"),
        json!({"person":null}),
    ] {
        let table = Table::with(vec![leader(), process(9000, later(1), 9000, 1)]);
        let (folder, jobs) = jobs_with(&record(), &table);
        let jobs = Arc::new(jobs);
        let request = format!(
            r#"{{"op":"job","action":"stop-all","reason":"later","reason":{reason},"other":1}}"#
        );
        let replies = exchange_with_jobs(jobs.clone(), &request).await;
        assert_eq!(replies[0]["ok"], true, "{request}: {replies:?}");
        assert_eq!(replies[0]["stopping"], 1);
        assert_eq!(table.signals(), [(4312, Signal::SIGTERM)], "{request}");
        assert_eq!(raw_job_files(folder.path()).len(), 1);
        assert!(jobs.state().unwrap().children.is_empty());
    }
}

#[tokio::test]
async fn raw_job_expectation_mismatches_never_signal_or_rewrite_the_record() {
    use crate::daemon::serve::tests::exchange_with_jobs;

    let table = Table::with(vec![leader()]);
    let (folder, jobs) = jobs_with(&record(), &table);
    let jobs = Arc::new(jobs);
    let before = raw_job_files(folder.path());
    let expected = json!(record().expected().unwrap());
    for (field, value) in [
        ("boot", json!("")),
        ("boot", json!("another-boot")),
        ("pid", json!(0)),
        ("pid", json!(4313)),
        ("pgid", json!(-1)),
        ("pgid", json!(4313)),
        ("start", json!([0, 0])),
        ("start", json!([START[0], 1000000])),
        ("start", json!(later(1))),
    ] {
        let mut mismatch = expected.clone();
        mismatch[field] = value;
        let request = json!({"op":"job","action":"stop","id":ID,"expect":mismatch});
        let replies = exchange_with_jobs(jobs.clone(), &request.to_string()).await;
        assert_eq!(replies[0]["ok"], false, "{request}: {replies:?}");
        assert_eq!(replies[0]["reason"], "identity", "{request}");
        assert_eq!(replies[0]["uncertain"], false, "{request}");
        assert!(table.signals().is_empty(), "{request}");
        assert_eq!(raw_job_files(folder.path()), before, "{request}");
    }
    let request = json!({"op":"job","action":"stop","id":ID,"expect":expected});
    let replies = exchange_with_jobs(jobs, &request.to_string()).await;
    assert_eq!(replies[0]["ok"], true, "{replies:?}");
    assert_eq!(table.signals(), [(4312, Signal::SIGTERM)]);
    assert_ne!(raw_job_files(folder.path()), before);
}

#[test]
fn a_saved_job_missing_its_survivors_is_never_shown_as_ended_or_pruned() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path()).unwrap();
    let job = write_job_history(&store, 1, 5).pop().unwrap();
    let path = store.directory().join(format!("{}.json", job.id));
    let mut saved = serde_json::to_value(&job).unwrap();
    assert_eq!(
        saved["ended"].as_object_mut().unwrap().remove("left"),
        Some(json!([]))
    );
    let mut unseen = serde_json::to_value(&job).unwrap();
    assert_eq!(
        unseen.as_object_mut().unwrap().remove("seen"),
        Some(json!([]))
    );
    let mut malformed = serde_json::to_value(&job).unwrap();
    malformed["seen"] = json!([{"pid": 0, "start": [1, 0]}]);
    let mut bad_time = serde_json::to_value(&job).unwrap();
    bad_time["seen"] = json!([{"pid": 44, "start": [1, 1_000_000]}]);
    let mut contradictory = serde_json::to_value(&job).unwrap();
    contradictory["ended"]["how"] = json!("leader-gone");
    for damaged_record in [saved, unseen, malformed, bad_time, contradictory] {
        let damaged = serde_json::to_vec(&damaged_record).unwrap();
        std::fs::write(&path, &damaged).unwrap();

        let jobs = Jobs::open_with(
            directory.path(),
            PathBuf::from("/nonexistent"),
            job.uid,
            1 << 20,
        )
        .unwrap();
        let reply = jobs.show(None);
        assert_eq!(reply["jobs"][0]["id"], job.id.as_str());
        assert_eq!(reply["jobs"][0]["state"], "unknown");
        assert_eq!(jobs.census().unwrap().unresolved, 1);
        jobs.watch_once(None).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), damaged);
        assert!(store.log_path(&job.id).is_file());

        store.write(&job).unwrap();
        jobs.watch_once(None).unwrap();
        assert_eq!(jobs.census().unwrap().unresolved, 0);
        assert_eq!(jobs.show(None)["jobs"][0]["left"], json!([]));
    }
}

#[test]
fn an_invalid_survivor_group_never_permits_pruning() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = Store::open(directory.path()).unwrap();
    let job = write_job_history(&store, 1, 5).pop().unwrap();
    let path = store.directory().join(format!("{}.json", job.id));
    for group in [json!(0), Value::Null] {
        let mut saved = serde_json::to_value(&job).unwrap();
        saved["ended"]["left"] = json!([{"pid":99999, "name":"worker", "pgid":group}]);
        std::fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
        store.prune(u64::MAX);
        assert!(store.holds(&job.id), "{group}");
    }
}

#[test]
fn an_ended_jobs_record_is_kept_while_a_process_it_left_still_runs() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = Store::open(directory.path()).unwrap();
    let mut child =
        atlas_core::spawn::spawn(std::process::Command::new("/bin/sleep").arg("30")).unwrap();
    let mut job = record();
    job.uid = nix::unistd::getuid().as_raw();
    job.state = JobState::Ended;
    job.ended = Some(Ended {
        how: How::LeaderGone,
        at: 5,
        signal: None,
        exit_code: None,
        exit_signal: None,
        left: vec![Left {
            pid: i32::try_from(child.id()).unwrap(),
            name: "sleep".into(),
            pgid: None,
        }],
    });
    assert!(store.put(&job));

    store.prune_as(u64::MAX, job.uid);
    assert!(store.holds(&job.id), "a survivor keeps its record");

    let jobs = Jobs::open_with(
        directory.path(),
        PathBuf::from("/nonexistent"),
        job.uid,
        1 << 20,
    )
    .unwrap();
    let path = directory.path().join("jobs").join(format!("{ID}.json"));
    let held = directory.path().join("survivor.json");
    std::fs::rename(&path, &held).unwrap();
    for _ in 0..2 {
        jobs.watch_once(None).unwrap();
        assert_eq!(jobs.show(None)["reason"], "unobserved");
    }
    std::fs::rename(held, path).unwrap();
    assert_eq!(jobs.show(None)["jobs"][0]["state"], "ended");

    child.kill().unwrap();
    child.wait().unwrap();
    store.prune_as(u64::MAX, job.uid);
    assert!(!store.holds(&job.id), "it goes once nothing it left runs");
}

#[test]
fn an_ended_jobs_record_is_kept_while_work_a_survivor_handed_on_still_runs() {
    use std::os::unix::process::CommandExt;
    let directory = tempfile::tempdir().unwrap();
    let mut store = Store::open(directory.path()).unwrap();
    // A survivor in a group of its own starts a child, and exits.
    let mut survivor = atlas_core::spawn::spawn(
        std::process::Command::new("/bin/sh")
            .args(["-c", "/bin/sleep 30 >/dev/null 2>&1 & echo $!"])
            .stdout(std::process::Stdio::piped())
            .process_group(0),
    )
    .unwrap();
    let survivor_pid = i32::try_from(survivor.id()).unwrap();
    let mut said = String::new();
    std::io::Read::read_to_string(survivor.stdout.as_mut().unwrap(), &mut said).unwrap();
    survivor.wait().unwrap();
    let child: i32 = said.trim().parse().unwrap();
    assert_eq!(atlas_core::process::info(survivor_pid).unwrap(), None);

    let mut job = record();
    job.uid = nix::unistd::getuid().as_raw();
    job.state = JobState::Ended;
    job.ended = Some(Ended {
        how: How::LeaderGone,
        at: 5,
        signal: None,
        exit_code: None,
        exit_signal: None,
        left: vec![Left {
            pid: survivor_pid,
            name: "sh".into(),
            pgid: Some(survivor_pid),
        }],
    });
    assert!(store.put(&job));
    // Older records kept the survivor's PID but did not save its group.
    let mut legacy = job.clone();
    legacy.id = JobId::parse("0123456789ab").unwrap();
    legacy.ended.as_mut().unwrap().left[0].pgid = None;
    assert!(store.put(&legacy));

    store.prune_as(u64::MAX, job.uid);
    let kept_legacy = store.holds(&legacy.id);
    assert!(
        store.holds(&job.id),
        "the survivor's child keeps its record"
    );

    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(child),
        nix::sys::signal::Signal::SIGKILL,
    )
    .unwrap();
    for _ in 0..100 {
        if atlas_core::process::info(child)
            .unwrap()
            .is_none_or(|info| info.zombie)
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    store.prune_as(u64::MAX, job.uid);
    assert!(!store.holds(&job.id), "it goes once nothing of it runs");
    assert!(
        kept_legacy,
        "a missing group cannot hide a survivor's child"
    );
    assert!(!store.holds(&legacy.id));
}

#[tokio::test]
async fn a_supervision_tick_during_a_failed_launch_does_not_block_future_jobs() {
    let table = Table::with(vec![leader()]);
    let (_folder, jobs) = jobs_with(&record(), &table);
    let jobs = Arc::new(jobs);
    let start = JobStart {
        argv: vec!["/usr/bin/true".into()],
        lifetime: Duration::from_secs(60),
        name: None,
        task: None,
        session: None,
    };
    let prepared = jobs.prepare(&start).unwrap();
    let id = prepared.record.id.clone();
    jobs.watch_once(None).unwrap();
    assert_eq!(jobs.census().unwrap().launching, 1);
    // The fixture's launcher does not exist. Finish as Jobs::start does.
    assert_eq!(jobs.launch(prepared, &start).await["code"], "spawn-failed");
    assert!(jobs.state().unwrap().launching.remove(&id));
    for _ in 0..2 {
        jobs.watch_once(None).unwrap();
        assert!(!jobs.census().unwrap().incomplete);
        assert_eq!(jobs.show(None)["jobs"].as_array().unwrap().len(), 1);
    }
    assert!(jobs.prepare(&start).is_ok());
}

#[test]
fn a_tracked_launch_missing_from_disk_never_looks_idle() {
    let table = Table::with(vec![leader()]);
    let (_directory, jobs) = jobs_with(&record(), &table);
    let absent = JobId::parse("0123456789ab").unwrap();
    assert_ne!(absent, record().id);
    assert_eq!(jobs.show(None)["ok"], true);
    jobs.state().unwrap().launching.insert(absent);
    let reply = jobs.show(None);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["reason"], "unobserved");
}

#[test]
fn a_launch_in_progress_contradicts_an_ended_record_only_for_its_own_id() {
    let job = ended_record(5);
    let table = Table::with(Vec::new());
    let (_folder, jobs) = jobs_with(&job, &table);
    let other = JobId::new();
    jobs.state().unwrap().launching.insert(other.clone());
    assert_eq!(jobs.show(Some(&job.id))["job"]["state"], "ended");
    assert_eq!(jobs.show(Some(&other))["reason"], "unobserved");
    jobs.state().unwrap().launching.remove(&other);
    jobs.state().unwrap().launching.insert(job.id.clone());
    assert_eq!(jobs.show(None)["reason"], "unobserved");
    let all = jobs.stop_all(StopReason::Person);
    assert_eq!(all["reason"], "unobserved", "{all}");
    assert_eq!(all["uncertain"], true);
    assert!(jobs.census().unwrap().incomplete);
    assert!(jobs.state().unwrap().stopped_all.is_some());
    assert_eq!(jobs.show(Some(&job.id))["reason"], "unobserved");
    assert_eq!(
        jobs.stop(&job.id, &job.expected().unwrap(), Duration::ZERO)["reason"],
        "unobserved"
    );
    jobs.state().unwrap().launching.clear();
    assert_eq!(jobs.show(Some(&other))["reason"], "unknown");
    assert_eq!(jobs.show(Some(&job.id))["job"]["state"], "ended");
    assert!(table.signals().is_empty());
}

#[test]
fn losing_an_adopted_record_cannot_make_the_helper_look_idle() {
    let table = Table::with(vec![leader()]);
    let (folder, jobs) = jobs_with(&record(), &table);
    assert_eq!(shown(&jobs)["adopted"], true);
    assert_eq!(shown(&jobs)["state"], "running");
    let path = folder.path().join("jobs").join(format!("{ID}.json"));
    let held = folder.path().join("fixture.json");
    std::fs::rename(&path, &held).unwrap();
    for _ in 0..2 {
        assert_eq!(jobs.show(None)["reason"], "unobserved");
        assert_eq!(jobs.show(Some(&record().id))["reason"], "unobserved");
        assert_eq!(
            jobs.stop(&record().id, &record().expected().unwrap(), Duration::ZERO)["reason"],
            "unobserved"
        );
        assert!(table.signals().is_empty());
        jobs.watch_once(None).unwrap();
        assert!(jobs.census().unwrap().incomplete);
    }
    std::fs::rename(held, path).unwrap();
    jobs.watch_once(None).unwrap();
    assert!(!jobs.census().unwrap().incomplete);
    assert_eq!(jobs.show(None)["jobs"][0]["state"], "running");
    assert_eq!(shown(&jobs)["state"], "running");
    assert_eq!(
        jobs.stop(
            &record().id,
            &record().expected().unwrap(),
            Duration::from_secs(5)
        )["signalled"],
        "SIGTERM"
    );
    assert_eq!(table.signals(), [(4312, Signal::SIGTERM)]);
}
