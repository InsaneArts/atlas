//! Commands agents started with `run`: other agents act beside one while it
//! runs, recovery and everything strict wait for it, and one that died
//! blocks everyone as any unknown outcome does.
use crate::{faults::interrupt_replacing, marker::REPLACING, *};
use atlas_core::error::Holder;

/// Two controllers of one helper, as two commands would hold them.
fn pair(directory: &Path) -> (Controller, Controller) {
    (
        Controller::at(505, directory),
        Controller::at(505, directory),
    )
}

/// What the list beside the marker names.
fn marked(controller: &Controller) -> Vec<String> {
    commands::read(&controller.commands)
}

#[test]
fn an_agent_acts_beside_a_command_still_running() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let _command = running.quarantine_command().unwrap();

    let beside = other.acquire_beside_commands().unwrap();
    let change = other.quarantine().unwrap();
    other.clear_if(&change).unwrap();
    drop(change);
    drop(beside);

    assert_eq!(
        other.pending().unwrap().len(),
        1,
        "the command stays pending"
    );
}

#[test]
fn a_running_command_still_keeps_recovery_out() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let _command = running.quarantine_command().unwrap();

    let refused = other.acquire(true).unwrap_err();
    assert_eq!(refused.code, "busy");
    assert_eq!(refused.holder, Some(Holder::Agent));
    assert!(!refused.uncertain);
    assert!(refused.error.contains("still running"), "{}", refused.error);
    assert!(refused.error.contains("stop agents"), "{}", refused.error);
    assert_eq!(refused.details["running"], "command");
    assert!(other.clear().is_ok());
    assert_eq!(
        other.pending().unwrap().len(),
        1,
        "recovery never settles it"
    );
}

#[test]
fn an_update_waits_for_a_running_command() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let _command = running.quarantine_command().unwrap();

    for refused in [
        other.acquire(false).unwrap_err(),
        other.require_known().unwrap_err(),
    ] {
        assert_eq!(refused.code, "busy", "not uncertain: nothing is unknown");
        assert_eq!(refused.holder, Some(Holder::Agent));
        assert!(!refused.uncertain);
        assert!(!refused.error.contains("stop agents"), "{}", refused.error);
        assert_eq!(refused.details["running"], "command");
        assert_eq!(
            refused.details["next"],
            atlas_core::error::advice::COMMAND_RUNNING,
            "nobody is told to recover it"
        );
    }
}

#[test]
fn a_command_whose_process_died_blocks_every_agent() {
    if !atlas_core::test_support::isolated(
        "tests::commands::a_command_whose_process_died_blocks_every_agent",
    ) {
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    drop(running.quarantine_command().unwrap());

    assert_eq!(
        other.acquire_beside_commands().unwrap_err().code,
        "uncertain"
    );
    assert_eq!(other.acquire(false).unwrap_err().code, "uncertain");
    assert_eq!(
        other.acquire_for_person(Beside::Commands).unwrap_err().code,
        "uncertain"
    );
    drop(other.acquire(true).unwrap());
}

#[test]
fn an_unmarked_claim_still_blocks_agents_beside_it() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let _change = running.quarantine().unwrap();

    assert_eq!(
        other.acquire_beside_commands().unwrap_err().code,
        "uncertain"
    );
}

#[test]
fn an_orphaned_privileged_executor_is_never_taken_for_a_command() {
    if !atlas_core::test_support::isolated(
        "tests::commands::an_orphaned_privileged_executor_is_never_taken_for_a_command",
    ) {
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let command = running.quarantine_command().unwrap();
    let claims = ExecutorClaims::new(std::slice::from_ref(&command)).unwrap();
    // launchd is a stable, root-owned process. Observe it only: this test
    // never dispatches privileged work or changes a real helper's state.
    record_executor(nix::unistd::Pid::from_raw(1)).unwrap();
    let live = command.live.clone();
    drop(claims);
    drop(command);

    assert!(live.exists(), "the executor outlives its caller's claim");
    assert_eq!(
        other.acquire_beside_commands().unwrap_err().code,
        "uncertain"
    );
    let refused = other.acquire(true).unwrap_err();
    assert_eq!(refused.code, "busy");
    assert!(refused.error.contains("executor"), "{}", refused.error);
}

#[test]
fn an_unknown_outcome_beside_a_running_command_still_blocks_agents() {
    if !atlas_core::test_support::isolated(
        "tests::commands::an_unknown_outcome_beside_a_running_command_still_blocks_agents",
    ) {
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let _command = running.quarantine_command().unwrap();
    drop(running.quarantine().unwrap());

    assert_eq!(
        other.acquire_beside_commands().unwrap_err().code,
        "uncertain"
    );
    assert_eq!(other.acquire(false).unwrap_err().code, "uncertain");
}

#[test]
fn settling_a_signalled_change_keeps_another_unknown_outcome_pending() {
    if !atlas_core::test_support::isolated(
        "tests::commands::settling_a_signalled_change_keeps_another_unknown_outcome_pending",
    ) {
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let first = Controller::at(atlas_core::test_support::UID, directory.path());
    let other = Controller::at(atlas_core::test_support::UID, directory.path());
    let unknown = first.quarantine().unwrap();
    let generation = unknown.generation().to_owned();
    drop(unknown);

    let interrupt = crate::interrupt::Interrupt::new(Duration::from_millis(50));
    let stopped = first.interrupted_by(interrupt.clone());
    let acknowledged = stopped.quarantine().unwrap();
    assert_ne!(acknowledged.generation(), generation);
    interrupt.ask(nix::sys::signal::Signal::SIGTERM);
    stopped.clear_if(&acknowledged).unwrap();
    drop(acknowledged);

    assert_eq!(other.pending().unwrap(), std::slice::from_ref(&generation));
    assert_eq!(other.acquire(false).unwrap_err().code, "uncertain");
    assert_eq!(
        other.acquire_beside_commands().unwrap_err().code,
        "uncertain"
    );
    assert_eq!(other.pending().unwrap(), [generation]);
    let recovery = other.acquire(true).unwrap();
    other.clear().unwrap();
    drop(recovery);
    assert!(other.pending().unwrap().is_empty());
    assert!(other.acquire(false).is_ok());
}

#[test]
fn recovery_keeps_a_running_command_and_its_mark() {
    if !atlas_core::test_support::isolated(
        "tests::commands::recovery_keeps_a_running_command_and_its_mark",
    ) {
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    drop(running.quarantine_command().unwrap());
    drop(running.quarantine().unwrap());
    let command = running.quarantine_command().unwrap();

    other.clear().unwrap();

    let kept = vec![command.generation().to_owned()];
    assert_eq!(other.pending().unwrap(), kept);
    assert_eq!(marked(&other), kept);
    assert!(other.acquire_beside_commands().is_ok());
}

#[test]
fn settling_a_command_removes_its_mark() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let command = running.quarantine_command().unwrap();
    assert_eq!(marked(&other), [command.generation().to_owned()]);

    running.clear_if(&command).unwrap();
    drop(command);

    assert!(!other.marker.exists());
    assert!(!other.commands.exists());
}

#[test]
fn a_labelled_command_is_noted_while_it_runs_and_forgotten_once_it_stops() {
    use atlas_core::host::{Host, HostSession};

    let directory = tempfile::tempdir().unwrap();
    let agent = HostSession::new(Host::Named, "agent-a")
        .unwrap()
        .in_folder(Some("left"));
    let (running, other) = pair(directory.path());
    let running = running.labelled(Some(&agent));

    let change = running.quarantine().unwrap();
    assert!(other.running_notes().is_empty(), "only a command is noted");
    running.clear_if(&change).unwrap();
    drop(change);

    let settled = running.quarantine_command().unwrap();
    let notes = other.running_notes();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].session.as_ref(), Some(agent.key()));
    assert_eq!(notes[0].folder.as_deref(), Some("left"));
    assert_eq!(
        notes[0].named.as_ref().map(|named| named.as_str()),
        Some("agent-a")
    );
    running.clear_if(&settled).unwrap();
    drop(settled);
    assert!(other.running_notes().is_empty());
    assert!(!other.running.exists(), "settled, its note goes");

    let lost = running.quarantine_command().unwrap();
    running.abandon_command(lost);
    assert!(
        other.running_notes().is_empty(),
        "an unknown outcome is no command running"
    );
    let left = other.pending_notes();
    assert_eq!(left.len(), 1, "its note names its session until recovery");
    assert_eq!(left[0].session.as_ref(), Some(agent.key()));
    other.clear().unwrap();
    assert!(other.pending_notes().is_empty());
    assert!(!other.running.exists(), "recovered, its note goes");
}

#[test]
fn a_malformed_command_list_fails_closed() {
    if !atlas_core::test_support::isolated("tests::commands::a_malformed_command_list_fails_closed")
    {
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let _command = running.quarantine_command().unwrap();

    for garbage in [&b"not JSON"[..], b"{}", b"[1]"] {
        fs::write(&other.commands, garbage).unwrap();
        assert_eq!(
            other.acquire_beside_commands().unwrap_err().code,
            "uncertain",
            "{garbage:?}"
        );
    }
    fs::remove_file(&other.commands).unwrap();
    assert_eq!(
        other.acquire_beside_commands().unwrap_err().code,
        "uncertain",
        "a missing list marks nothing"
    );
}

#[test]
fn the_marker_stays_a_list_of_generations() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let command = running.quarantine_command().unwrap();

    let marker: Vec<String> = serde_json::from_slice(&fs::read(&other.marker).unwrap()).unwrap();
    assert_eq!(marker, [command.generation().to_owned()]);
    assert_eq!(other.pending().unwrap(), marker);
    assert!(
        other.in_progress(&command),
        "an older build sees it under way"
    );
}

#[test]
fn a_running_command_is_counted_and_shown_as_one() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let command = running.quarantine_command().unwrap();
    let change = running.quarantine().unwrap();

    let snapshot = other.pending_snapshot().unwrap();
    assert_eq!((snapshot.total, snapshot.commands), (2, 1));
    assert!(snapshot.unresolved.is_empty());
    let causes = other.pending_causes().unwrap();
    let of = |generation: &str| {
        causes
            .iter()
            .find(|cause| cause.generation == generation)
            .unwrap()
            .clone()
    };
    assert!(of(&command).running && of(&command).command);
    assert!(of(&change).running && !of(&change).command);
}

/// The marker as an older build reads it: a list of generations, or
/// `legacy-unknown` when it does not parse.
fn as_older_build_reads(controller: &Controller) -> Vec<String> {
    let text = fs::read_to_string(&controller.marker).unwrap();
    serde_json::from_str(&text).unwrap_or_else(|_| vec!["legacy-unknown".into()])
}

/// The replacements a writer killed partway left in `directory`.
fn left_behind(directory: &Path) -> usize {
    fs::read_dir(directory)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(REPLACING))
        .count()
}

#[test]
fn a_change_interrupted_while_recorded_keeps_a_running_command_pending() {
    if !atlas_core::test_support::isolated(
        "tests::commands::a_change_interrupted_while_recorded_keeps_a_running_command_pending",
    ) {
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let command = running.quarantine_command().unwrap();
    let kept = vec![command.generation().to_owned()];

    interrupt_replacing("uncertain.json");
    assert!(other.quarantine().is_err());

    assert_eq!(as_older_build_reads(&other), kept);
    assert_eq!(other.pending().unwrap(), kept);
    assert!(
        other.in_progress(&command),
        "an older recovery waits for it"
    );
    assert_eq!(other.acquire(true).unwrap_err().code, "busy");
    assert!(other.acquire_beside_commands().is_ok());
    assert_eq!(left_behind(directory.path()), 1);

    other.clear().unwrap();
    assert_eq!(left_behind(directory.path()), 0, "recovery removes it");
    assert_eq!(other.pending().unwrap(), kept);
    assert_eq!(marked(&other), kept);
}

#[test]
fn a_settlement_interrupted_while_recorded_keeps_a_running_command_pending() {
    if !atlas_core::test_support::isolated(
        "tests::commands::a_settlement_interrupted_while_recorded_keeps_a_running_command_pending",
    ) {
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let command = running.quarantine_command().unwrap();
    let change = other.quarantine().unwrap();

    interrupt_replacing("uncertain.json");
    assert!(other.clear_if(&change).is_err());

    assert_eq!(
        as_older_build_reads(&other),
        [command.generation(), change.generation()]
    );
    assert_eq!(other.acquire(true).unwrap_err().code, "busy");
    assert!(
        other
            .pending_causes()
            .unwrap()
            .iter()
            .any(|cause| cause.generation == command.generation() && cause.command),
        "it still counts as a running command"
    );

    other.clear_if(&change).unwrap();
    drop(change);
    assert_eq!(
        as_older_build_reads(&other),
        [command.generation().to_owned()]
    );
}

#[test]
fn a_command_interrupted_while_marked_never_starts_and_keeps_the_others_marked() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let command = running.quarantine_command().unwrap();
    let kept = vec![command.generation().to_owned()];

    interrupt_replacing("commands.json");
    assert!(other.quarantine_command().is_err());

    assert_eq!(marked(&other), kept);
    assert_eq!(as_older_build_reads(&other), kept);
    assert!(other.acquire_beside_commands().is_ok());
}

#[test]
fn marking_over_a_corrupted_list_fails_closed() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let _first = running.quarantine_command().unwrap();
    fs::write(&other.commands, b"not JSON").unwrap();

    let _second = other.quarantine_command().unwrap();

    assert_eq!(
        other.acquire_beside_commands().unwrap_err().code,
        "uncertain",
        "the command whose mark was lost counts as unknown"
    );
}

#[test]
fn no_more_commands_start_once_the_most_that_may_run_do() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let _commands: Vec<Pending> = (0..RUNNING_COMMANDS_MAX)
        .map(|_| running.quarantine_command().unwrap())
        .collect();

    let refused = other.quarantine_command().unwrap_err();
    assert_eq!(refused.code, "busy");
    assert_eq!(refused.holder, Some(Holder::Agent));
    assert_eq!(refused.details["running"], "command");
    assert_eq!(other.pending().unwrap().len(), RUNNING_COMMANDS_MAX);
    let change = other.quarantine().unwrap();
    other.clear_if(&change).unwrap();
}

#[test]
fn an_abandoned_command_is_an_unknown_outcome_and_never_settled() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let command = running.quarantine_command().unwrap();
    let generation = command.generation().to_owned();

    running.abandon_command(command);

    assert_eq!(other.pending().unwrap(), [generation]);
    assert!(marked(&other).is_empty());
    assert_eq!(
        other.acquire_beside_commands().unwrap_err().code,
        "uncertain"
    );
}

#[test]
fn a_cleanup_takes_control_while_an_outcome_is_unknown_and_says_so() {
    let directory = tempfile::tempdir().unwrap();
    let (first, other) = pair(directory.path());
    let (held, unknown) = other.acquire_for_cleanup().unwrap();
    assert!(!unknown, "nothing is pending");
    drop(held);

    drop(first.quarantine().unwrap());
    let (held, unknown) = other.acquire_for_cleanup().unwrap();
    assert!(unknown);
    // It holds control: recovery cannot begin while it runs.
    assert_eq!(first.acquire(true).unwrap_err().code, "busy");
    drop(held);
    assert_eq!(other.acquire(false).unwrap_err().code, "uncertain");
}

#[test]
fn a_cleanup_still_waits_for_a_command_that_runs() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let _command = running.quarantine_command().unwrap();
    assert_eq!(other.acquire_for_cleanup().unwrap_err().code, "busy");
}

#[test]
fn an_exclusive_command_keeps_agents_out_but_the_person_can_take_control_and_stop() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let dispatch = running.acquire(false).unwrap();
    let command = running.quarantine_exclusive().unwrap();
    assert_eq!(
        other
            .require_admission(Beside::Commands, false)
            .unwrap_err()
            .code,
        Code::Busy,
        "even a missed wait probe cannot permit another agent"
    );
    assert!(other.require_known_beside(Beside::Commands).is_ok());
    assert!(
        !marked(&running).contains(&command.to_string()),
        "an older reader sees no ordinary command"
    );
    assert!(other.acquire_for_person(Beside::Commands).is_err());
    drop(dispatch);
    for refusal in [
        other.acquire_beside_commands(),
        other.acquire(false),
        other.acquire(true),
        other.acquire_for_person(Beside::Nothing),
    ] {
        assert_eq!(refusal.unwrap_err().code, Code::Busy);
    }
    let person = other.acquire_for_person(Beside::Commands).unwrap();
    assert_eq!(
        running.acquire_beside_commands().unwrap_err().holder,
        Some(Holder::Person)
    );
    other.note_stop(true).unwrap();
    assert!(running.stop_noted());
    drop(person);
    let waiting = other.clone().heeding_stop().waiting(Duration::from_secs(2));
    assert_eq!(
        waiting.acquire_beside_commands().unwrap_err().code,
        Code::Stopped
    );
    other.note_stop(false).unwrap();
    assert!(other.acquire_beside_commands().is_err());
    running.clear_if(&command).unwrap();
    drop(command);
    assert!(other.acquire(false).is_ok());
}

#[test]
fn a_waiter_sees_the_reservation_without_taking_the_lock_the_person_needs() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let dispatch = running.acquire(false).unwrap();
    let _reservation = running.quarantine_exclusive().unwrap();
    // With the lock held, only a look made before trying it names the command.
    let refused = other.acquire_beside_commands().unwrap_err();
    assert_eq!(refused.code, Code::Busy);
    assert_eq!(refused.details["running"], "command");
    drop(dispatch);
}

#[test]
fn a_waiter_takes_its_turn_when_the_exclusive_command_finishes() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let dispatch = running.acquire(false).unwrap();
    let reservation = running.quarantine_exclusive().unwrap();
    drop(dispatch);
    fs::write(&running.person, "stale").unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let waiter = other
        .waiting(Duration::from_secs(2))
        .on_wait(move |event| tx.send(event).unwrap());
    let worker = std::thread::spawn(move || waiter.acquire_beside_commands());
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        WaitEvent::Began
    );
    assert!(running.acquire_for_person(Beside::Commands).is_ok());
    running.clear_if(&reservation).unwrap();
    drop(reservation);
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        WaitEvent::Ended
    );
    assert!(worker.join().unwrap().is_ok());
}

#[test]
fn an_exclusive_command_cannot_overlap_an_ordinary_command_or_bypass_an_abandoned_one() {
    let directory = tempfile::tempdir().unwrap();
    let (running, other) = pair(directory.path());
    let first = running.quarantine_command().unwrap();
    let error = other.acquire(false).unwrap_err();
    assert_eq!(error.code, Code::Busy);
    assert_eq!(error.details["running"], "command");
    running.clear_if(&first).unwrap();
    drop(first);
    let dispatch = running.acquire(false).unwrap();
    let pending = running.quarantine_exclusive().unwrap();
    drop(dispatch);
    drop(pending);
    assert_eq!(
        other.acquire_beside_commands().unwrap_err().code,
        Code::Uncertain
    );
    assert_eq!(other.acquire(false).unwrap_err().code, Code::Uncertain);
    let _recovery = other.acquire(true).unwrap();
    other.clear().unwrap();
}
