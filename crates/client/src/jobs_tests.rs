use super::*;
use crate::{client::Mutation, doing::Doing, task::Task};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::UnixListener,
};

const PIN: SessionPin = SessionPin {
    security_session_id: 42,
    display_id: 7,
};

/// The requests a stand-in daemon received, in order.
type Heard = Arc<Mutex<Vec<Value>>>;

/// A client whose helper daemon is a stand-in at `dir/c.sock`, served by
/// this test's own account, with control kept in `dir/state`.
fn client_in(dir: &Path) -> Client {
    let mut client = crate::test_support::client_in(dir);
    client.transport.peer_uid = nix::unistd::getuid().as_raw();
    client
}

/// Answer every request on `socket` with what `answer` says, keeping each
/// request in the returned list; `None` hangs up without a reply.
fn stand_in(
    socket: &Path,
    answer: impl Fn(&Value) -> Option<Value> + Send + Sync + 'static,
) -> Heard {
    let listener = UnixListener::bind(socket).unwrap();
    let heard: Heard = Arc::default();
    let kept = heard.clone();
    let answer = Arc::new(answer);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (reader, mut writer) = stream.into_split();
            let mut line = String::new();
            let mut reader = BufReader::new(reader);
            if reader.read_line(&mut line).await.is_err() {
                continue;
            }
            let request: Value = serde_json::from_str(&line).unwrap();
            kept.lock().unwrap().push(request.clone());
            if let Some(reply) = answer(&request) {
                let _ = writer.write_all(format!("{reply}\n").as_bytes()).await;
            }
        }
    });
    heard
}

fn job_view(id: &str, state: &str) -> Value {
    json!({"id": id, "name": "web", "task": null, "session": null, "uid": 60001,
        "boot": "B", "pid": 4312, "start": [1761650000, 123456], "pgid": 4312,
        "state": state, "startedAt": 10, "endsAt": 20, "logResets": 0})
}

/// A view as the helper sends it, read as the person's side reads it.
fn viewed(view: &Value) -> JobView {
    serde_json::from_value(view.clone()).unwrap()
}

fn shown(view: &Value) -> Shown {
    serde_json::from_value(view.clone()).unwrap()
}

#[test]
fn malformed_job_lists_are_not_reported_as_no_running_jobs() {
    for reply in [
        json!({"ok": true}),
        json!({"ok": true, "op": "job", "action": "show", "jobs": {}}),
    ] {
        assert_eq!(shown_from(&reply).unwrap_err().code, Code::Protocol);
    }
    assert!(
        shown_from(&json!({"ok": true, "op": "job", "action": "show", "jobs": []}))
            .unwrap()
            .is_empty()
    );
    let jobs = shown_from(
        &json!({"ok": true, "op": "job", "action": "show", "jobs": [job_view(ID, "running")]}),
    )
    .unwrap();
    assert_eq!(jobs[0].state(), Some(JobState::Running));
    assert_eq!(
        shown_from(&json!({"ok": false, "code": "bad-request"}))
            .unwrap_err()
            .code,
        Code::BadRequest
    );
}

#[test]
fn each_refusal_boundary_keeps_only_its_named_fields() {
    for uncertain in [false, true] {
        let reply = json!({
            "ok": false, "code": "job", "error": "No", "uncertain": uncertain,
            "reason": "other-task", "id": ID, "task": "task", "state": "running",
            "holder": "person", "unread": "slow", "found": {"pid": 812},
            "performed": 2, "partial": true, "secret": "unrelated-refusal-secret-4b72"
        });
        let error = refused(&reply);
        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({"ok": false, "code": "job", "error": "No", "uncertain": uncertain,
                "reason": "other-task", "id": ID, "task": "task", "state": "running"})
        );

        for absent in [None, Some(Value::Null)] {
            let mut reply = reply.clone();
            for field in ["reason", "id", "task", "state"] {
                if let Some(value) = &absent {
                    reply[field] = value.clone();
                } else {
                    reply.as_object_mut().unwrap().remove(field);
                }
            }
            assert_eq!(
                serde_json::to_value(refused(&reply)).unwrap(),
                json!({"ok": false, "code": "job", "error": "No", "uncertain": uncertain})
            );
        }
    }
}

const ID: &str = "7c2e91a04b3f";

fn id() -> JobId {
    JobId::parse(ID).unwrap()
}

fn agent(client: Client, verb: &'static str) -> Client {
    let mut client = client.doing(Doing::new(verb));
    let host = crate::host_session::HostSession::new(crate::host_session::Host::Codex, "jobs-test")
        .unwrap();
    client.task = Some(Task::of(host.key(), None).unwrap());
    client.host_session = Some(host);
    client
}

#[tokio::test]
async fn a_job_start_holds_control_only_until_it_is_acknowledged_and_notes_the_job() {
    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-start");
    let heard = stand_in(&client.config.socket_path, |request| {
        assert_eq!(request["action"], "start");
        Some(json!({"ok": true, "op": "job", "action": "start", "job": job_view(ID, "running")}))
    });
    let mut client = client;
    client.config.helper_uid = 60001;
    let ownership = client.controller.acquire_beside_commands().unwrap();
    let reply = started(
        &client,
        PIN,
        vec!["/usr/bin/nc".into(), "-lk".into(), "8790".into()],
        Duration::from_secs(60),
        Some("web".into()),
    )
    .await
    .unwrap();
    drop(ownership);
    assert_eq!(
        reply,
        json!({"ok": true, "id": ID, "name": "web", "pid": 4312, "state": "running", "endsAt": 20})
    );
    let sent = heard.lock().unwrap()[0].clone();
    assert_eq!(sent["uid"], 60001);
    assert_eq!(sent["name"], "web");
    assert_eq!(sent["task"], json!(client.task.as_ref().unwrap().key()));
    assert!(client.controller.pending().unwrap().is_empty(), "settled");
    assert!(client.controller.acquire(true).is_ok(), "nothing is held");

    let record = Store::at(client.output_dir().unwrap())
        .load(client.task.as_ref().unwrap().key())
        .unwrap();
    let entry = record.job(&id()).unwrap();
    assert_eq!(entry.expected.pid, 4312);
    assert_eq!(entry.state, JobState::Running.into());
    assert!(record.holds_anything(), "a running job keeps its record");
}

#[tokio::test]
async fn a_start_reply_that_does_not_prove_its_job_is_uncertain() {
    for job in [
        json!({"pgid": 4313}),
        json!({"uid": 501}),
        json!({"boot": ""}),
        json!({"start": [0, 0]}),
        json!({"pid": 1, "pgid": 1}),
        json!({"state": "launched"}),
        json!({"id": "nope"}),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let client = agent(client_in(dir.path()), "job-start");
        let mut view = job_view(ID, "running");
        for (field, value) in job.as_object().unwrap() {
            view[field] = value.clone();
        }
        stand_in(&client.config.socket_path, move |_| {
            Some(json!({"ok": true, "op": "job", "action": "start", "job": view}))
        });
        let error = started(
            &client,
            PIN,
            vec!["/bin/sleep".into(), "9".into()],
            Duration::from_secs(60),
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "protocol", "{job}");
        assert!(error.uncertain, "{job}");
        assert_eq!(client.controller.pending().unwrap().len(), 1, "{job}");
    }
}

#[tokio::test]
async fn a_lost_start_reply_stays_pending_for_every_agent() {
    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-start");
    stand_in(&client.config.socket_path, |_| None);
    let error = started(
        &client,
        PIN,
        vec!["/bin/sleep".into(), "9".into()],
        Duration::from_secs(60),
        None,
    )
    .await
    .unwrap_err();
    assert!(error.uncertain, "{error:?}");
    assert_eq!(client.controller.pending().unwrap().len(), 1);
    let other = client_in(dir.path());
    assert_eq!(
        other.controller.acquire(false).unwrap_err().code,
        "uncertain"
    );
}

#[tokio::test]
async fn a_job_stop_waits_without_control() {
    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-stop");
    let shows = Arc::new(Mutex::new(0));
    let counted = shows.clone();
    let (observed, waiting_for_show) = tokio::sync::oneshot::channel();
    let observed = Mutex::new(Some(observed));
    let allow_ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ending = allow_ended.clone();
    stand_in(&client.config.socket_path, move |request| {
        Some(match request["action"].as_str() {
            Some("stop") => json!({"ok": true, "op": "job", "action": "stop",
                "job": job_view(ID, "stopping"), "signalled": "SIGTERM"}),
            _ => {
                let mut count = counted.lock().unwrap();
                *count += 1;
                let ended = *count >= 3 && ending.load(std::sync::atomic::Ordering::Acquire);
                let mut view = job_view(ID, if ended { "ended" } else { "stopping" });
                if let Some(observed) = observed.lock().unwrap().take() {
                    observed.send(()).unwrap();
                }
                if ended {
                    view["how"] = json!("stopped");
                    view["signal"] = json!("SIGTERM");
                    view["left"] = json!([]);
                }
                json!({"ok": true, "op": "job", "action": "show", "job": view})
            }
        })
    });
    let expected: Expected = serde_json::from_value(
        json!({"boot": "B", "pid": 4312, "start": [1761650000, 123456], "pgid": 4312}),
    )
    .unwrap();
    let ownership = client.controller.acquire_beside_commands().unwrap();
    let acknowledged = stop_held(&client, &id(), &expected, Duration::from_secs(1))
        .await
        .unwrap();
    drop(ownership);
    assert!(client.controller.pending().unwrap().is_empty());

    let job = id();
    let waiting = waited_for(
        &client,
        &job,
        Duration::from_secs(1),
        &acknowledged,
        Found {
            expected,
            owner: None,
            checked: Checked::Helper,
        },
    );
    let other = client_in(dir.path());
    let (reply, taken) = tokio::join!(waiting, async {
        tokio::time::timeout(Duration::from_secs(5), waiting_for_show)
            .await
            .expect("The stop must reach its waiting phase")
            .unwrap();
        let taken = other.controller.acquire(false).map(drop);
        // End the fixture even on acquisition failure so the assertion below
        // reports exclusion, rather than waiting for the job's grace deadline.
        allow_ended.store(true, std::sync::atomic::Ordering::Release);
        taken
    });
    assert!(taken.is_ok(), "another agent acts while the stop waits");
    let reply = reply.unwrap();
    assert_eq!(reply["state"], "ended", "{reply}");
    assert_eq!(reply["how"], "stopped");
    assert_eq!(reply["checkedAgainst"], "helper");
    assert!(*shows.lock().unwrap() >= 3);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Observation {
    Refused,
    Disconnected,
    Mismatch,
    Running,
    MissingEnd,
}

/// A stop was acknowledged before the helper lost track of job history.
/// Interrupt one read too, then either keep refusing or report the end.
async fn wait_after_unobserved_shows(recovered: bool, failure: Observation) -> Result<Value> {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-stop");
    let polls = AtomicUsize::new(0);
    let heard = stand_in(&client.config.socket_path, move |request| {
        if request["action"] == "stop" {
            return Some(json!({"ok": true, "op": "job", "action": "stop",
                "job": job_view(ID, "stopping"), "signalled": "SIGTERM"}));
        }
        if matches!(failure, Observation::Running | Observation::MissingEnd) {
            let state = if failure == Observation::Running {
                "running"
            } else {
                "ended"
            };
            return Some(json!({"ok":true, "op":"job","action":"show","job":job_view(ID,state)}));
        }
        if failure == Observation::Mismatch {
            let mut wrong = json!(ended_row(ID));
            wrong["start"] = json!([1761650000, 123457]);
            return Some(json!({"ok":true, "op":"job","action":"show","job":wrong}));
        }
        if failure == Observation::Disconnected {
            return None;
        }
        match polls.fetch_add(1, Ordering::Relaxed) {
            2 => None,
            n if n >= 3 && recovered => Some(json!({"ok": true, "op": "job",
                "action": "show", "job": ended_row(ID)})),
            _ => Some(json!({"ok": false, "code": "job", "reason": "unobserved",
                "error": "Incomplete process history", "uncertain": false})),
        }
    });
    let found = Found {
        expected: viewed(&job_view(ID, "running")).expected().unwrap(),
        owner: None,
        checked: Checked::Helper,
    };
    let ownership = client.controller.acquire_beside_commands().unwrap();
    let acknowledged = stop_held(&client, &id(), &found.expected, Duration::ZERO)
        .await
        .unwrap();
    drop(ownership);
    let result = waited_for(&client, &id(), Duration::ZERO, &acknowledged, found).await;

    let requests = heard.lock().unwrap();
    assert!(requests.len() >= 5);
    assert_eq!(requests[0]["action"], "stop");
    assert!(
        requests[1..]
            .iter()
            .all(|request| request["action"] == "show")
    );
    assert!(client.controller.pending().unwrap().is_empty());
    let record = Store::at(client.output_dir().unwrap())
        .load(client.task.as_ref().unwrap().key())
        .unwrap();
    assert_eq!(record.job(&id()).unwrap().ended(), recovered);
    result
}

#[tokio::test]
async fn an_acknowledged_stop_preserves_the_helpers_unobserved_refusal_on_timeout() {
    let error = wait_after_unobserved_shows(false, Observation::Refused)
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::Job);
    assert_eq!(refusal_of(&error), Some(JobRefusal::Unobserved));
    assert_eq!(error.error, "Incomplete process history");
    assert_eq!(error.details["id"], ID);
    assert_eq!(error.details["signal"], "SIGTERM");
    assert_eq!(error.details["checkedAgainst"], "helper");
    assert!(!error.details.contains_key("state"));
    assert!(error.details["waitedMs"].as_u64().unwrap() >= atlas_core::time::ms(BEYOND_GRACE));
    assert!(!error.uncertain, "the stop itself was acknowledged");
}

#[tokio::test]
async fn a_readable_end_after_unobserved_and_interrupted_shows_confirms_the_stop() {
    let reply = wait_after_unobserved_shows(true, Observation::Refused)
        .await
        .unwrap();
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["state"], "ended");
    assert_eq!(reply["how"], "stopped");
    assert!(reply.get("reason").is_none());
}

#[tokio::test]
async fn failed_or_mismatched_observations_do_not_confirm_that_a_job_is_still_stopping() {
    for (failure, reason) in [
        (Observation::Running, JobRefusal::Unobserved),
        (Observation::MissingEnd, JobRefusal::Unobserved),
        (Observation::Disconnected, JobRefusal::Unobserved),
        (Observation::Mismatch, JobRefusal::Identity),
    ] {
        let error = wait_after_unobserved_shows(false, failure)
            .await
            .unwrap_err();
        assert_eq!(refusal_of(&error), Some(reason));
        assert_eq!(error.details["signal"], "SIGTERM");
        assert!(!error.details.contains_key("state"));
        assert!(!error.uncertain);
    }
}

#[tokio::test]
async fn a_stop_acknowledging_another_process_keeps_the_original_mutation_pending() {
    for (flag, state) in [
        ("alreadyEnded", "ended"),
        ("alreadyStopping", "stopping"),
        ("signalled", "stopping"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let client = agent(client_in(dir.path()), "job-stop");
        let expected = viewed(&job_view(ID, "running")).expected().unwrap();
        let mut row = if state == "ended" {
            json!(ended_row(ID))
        } else {
            job_view(ID, state)
        };
        row["start"] = json!([1761650000, 123457]);
        let heard = stand_in(&client.config.socket_path, move |_| {
            let mut reply = json!({"ok":true,"op":"job","action":"stop","job": row});
            reply[flag] = if flag == "signalled" {
                json!("SIGTERM")
            } else {
                json!(true)
            };
            Some(reply)
        });
        let _control = client.controller.acquire_beside_commands().unwrap();
        let error = stop_held(&client, &id(), &expected, Duration::ZERO)
            .await
            .unwrap_err();
        assert_eq!(error.code, Code::Protocol);
        assert!(error.uncertain);
        assert_eq!(heard.lock().unwrap().len(), 1);
        assert_eq!(client.controller.pending().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn another_tasks_job_is_refused_without_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-stop");
    let theirs = crate::host_session::Key::parse("3f9a1c07b2e4").unwrap();
    let task = theirs.clone();
    stand_in(&client.config.socket_path, move |_| {
        let mut view = job_view(ID, "running");
        view["task"] = json!(task);
        Some(json!({"ok": true, "op": "job", "action": "show", "job": view}))
    });
    let error = expected_for(&client, &id(), None).await.unwrap_err();
    assert_eq!(error.code, "job");
    assert_eq!(error.details["reason"], "other-task");
    assert_eq!(error.details["task"], json!(theirs));
    assert!(
        error.error.contains("--task 3f9a1c07b2e4"),
        "{}",
        error.error
    );

    // Named, a task whose record does not list it is refused too.
    let error = expected_for(&client, &id(), Some(&theirs))
        .await
        .unwrap_err();
    assert_eq!(error.details["reason"], "unknown");
}

#[tokio::test]
async fn cleanup_keeps_a_recognizable_running_job_beside_an_unreadable_record() {
    let dir = tempfile::tempdir().unwrap();
    let client = client_in(dir.path());
    let session = Key::parse("aaaaaaaaaaaa").unwrap();
    let mut live = job_view(ID, "running");
    live["session"] = json!(session);
    live["task"] = json!("bbbbbbbbbbbb");
    stand_in(&client.config.socket_path, move |_| {
        Some(json!({
            "ok":true,"op":"job","action":"show","checkedSupervision":true,
            "jobs":[live,{"id":"cccccccccccc","state":"unknown","error":"unreadable"}]
        }))
    });
    let listed = of_session(&client, &session, None).await.unwrap();
    assert!(listed.incomplete.is_some());
    assert_eq!(listed.jobs.len(), 1);
    assert_eq!(listed.jobs[0].id, id());
}

#[tokio::test]
async fn cleanup_cannot_exclude_work_from_an_unreadable_or_inconsistent_job_list() {
    let session = Key::parse("aaaaaaaaaaaa").unwrap();
    for row in [
        json!({"id":ID,"state":"unknown","error":"unreadable"}),
        job_view(ID, "ended"),
        job_view(ID, "starting"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let client = client_in(dir.path());
        stand_in(&client.config.socket_path, move |_| {
            Some(
                json!({"ok":true,"op":"job","action":"show","checkedSupervision":true,"jobs":[row]}),
            )
        });
        let listing = of_session(&client, &session, None).await.unwrap();
        assert!(listing.incomplete.is_some());
        assert!(listing.jobs.is_empty());
    }
    for proof in [None, Some(false), Some(true)] {
        let dir = tempfile::tempdir().unwrap();
        let client = client_in(dir.path());
        stand_in(&client.config.socket_path, move |_| {
            let mut reply = json!({"ok":true,"op":"job","action":"show","jobs":[]});
            if let Some(proof) = proof {
                reply["checkedSupervision"] = json!(proof);
            }
            Some(reply)
        });
        let listed = of_session(&client, &session, None).await.unwrap();
        assert_eq!(listed.incomplete.is_none(), proof == Some(true));
    }
}

#[tokio::test]
async fn cleanup_cannot_finish_a_job_without_evidence_of_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-stop");
    let task = client.task.as_ref().unwrap().key();
    let mut row = job_view(ID, "ended");
    row["task"] = json!(task);
    stand_in(&client.config.socket_path, move |_| {
        Some(json!({"ok":true,"op":"job","action":"show","job":row}))
    });
    let error = show_for_cleanup(&client, task, &id()).await.unwrap_err();
    assert_eq!(refusal_of(&error), Some(JobRefusal::Unobserved));
}

#[tokio::test]
async fn cleanup_accepts_an_ended_job_only_for_the_original_task_or_recorded_identity() {
    for (recorded, changed) in [(true, true), (false, true), (true, false), (false, false)] {
        let dir = tempfile::tempdir().unwrap();
        let client = agent(client_in(dir.path()), "job-stop");
        let task = client.task.as_ref().unwrap().key();
        let mut row = json!(ended_row(ID));
        row["task"] = json!(task);
        if recorded {
            note(&client, None, entry(&viewed(&row)).unwrap()).unwrap();
            if changed {
                row["start"] = json!([1761650000, 123457]);
            }
        } else if changed {
            row["task"] = json!("aaaaaaaaaaaa");
        }
        let heard = stand_in(&client.config.socket_path, move |_| {
            Some(json!({"ok":true,"op":"job","action":"show","job":row}))
        });
        let result = show_for_cleanup(&client, task, &id()).await;
        if changed {
            assert_eq!(refusal_of(&result.unwrap_err()), Some(JobRefusal::Identity));
        } else {
            assert_eq!(result.unwrap().state(), Some(JobState::Ended));
        }
        let requests = heard.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0]["action"], "show");
    }
}

#[tokio::test]
async fn a_job_is_stopped_only_as_its_tasks_record_says() {
    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-stop");
    let mut view = job_view(ID, "running");
    view["task"] = json!(client.task.as_ref().unwrap().key());
    note(&client, None, entry(&viewed(&view)).unwrap()).unwrap();
    // The helper's own record says otherwise; the task's copy is what is sent.
    let heard = stand_in(&client.config.socket_path, |_| {
        Some(
            json!({"ok": false, "code": "job", "reason": "identity", "id": ID,
            "error": "The job is no longer the process Atlas started, so nothing was signalled",
            "uncertain": false}),
        )
    });
    let found = expected_for(&client, &id(), None).await.unwrap();
    assert_eq!(found.checked, Checked::Task);
    assert_eq!(found.expected.start, [1761650000, 123456]);
    let error = stop_held(&client, &id(), &found.expected, Duration::from_secs(5))
        .await
        .unwrap_err();
    assert_eq!((error.code, error.uncertain), (Code::Job, false));
    assert_eq!(error.details["reason"], "identity");
    assert_eq!(heard.lock().unwrap()[0]["expect"]["pid"], 4312);
    assert!(
        client.controller.pending().unwrap().is_empty(),
        "nothing was signalled"
    );
}

#[tokio::test]
async fn a_stopped_helper_refuses_job_starts_and_stops_but_lists_them() {
    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-start");
    client.controller.note_stop(true).unwrap();
    let heard = stand_in(&client.config.socket_path, |_| {
        Some(json!({"ok": true, "op": "job", "action": "show", "jobs": [job_view(ID, "running")]}))
    });
    let id = JobId::parse(ID).unwrap();
    let expected: Expected = serde_json::from_value(
        json!({"boot": "B", "pid": 4312, "start": [1761650000, 123456], "pgid": 4312}),
    )
    .unwrap();
    for mutation in [
        Mutation::JobStart {
            start: JobStart {
                argv: vec!["/bin/sleep".to_owned(), "9".to_owned()],
                lifetime: Duration::from_secs(1),
                name: None,
                task: None,
                session: None,
            },
            uid: 0,
            pin: SessionPin {
                security_session_id: 1,
                display_id: 1,
            },
        },
        Mutation::JobStop {
            id: &id,
            expected: &expected,
            grace: JOB_GRACE,
        },
    ] {
        let error = client.mutate(mutation, None, None, None).await.unwrap_err();
        assert_eq!(error.code, "stopped");
        assert!(!error.uncertain);
    }
    assert!(heard.lock().unwrap().is_empty(), "nothing was sent");

    let listed = list(&client, true).await.unwrap();
    assert_eq!(listed["jobs"][0]["id"], ID);
    assert_eq!(listed["jobs"][0]["mine"], false);
}

#[tokio::test]
async fn an_unknown_outcome_blocks_a_job_stop_but_not_a_list() {
    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-stop");
    drop(client.controller.quarantine().unwrap());
    stand_in(&client.config.socket_path, |_| {
        Some(json!({"ok": true, "op": "job", "action": "show", "jobs": []}))
    });
    assert_eq!(
        client
            .controller
            .acquire_beside_commands()
            .unwrap_err()
            .code,
        "uncertain"
    );
    assert_eq!(list(&client, false).await.unwrap()["jobs"], json!([]));
}

#[tokio::test]
async fn a_list_without_a_helper_shows_the_tasks_jobs_as_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-start");
    let mut view = job_view(ID, "running");
    view["task"] = json!(client.task.as_ref().unwrap().key());
    note(&client, None, entry(&viewed(&view)).unwrap()).unwrap();
    let listed = list(&client, false).await.unwrap();
    assert_eq!(listed["jobs"][0]["state"], "unknown");
    assert!(listed["warnings"].is_array());
}

#[tokio::test]
async fn the_persons_stop_asks_the_helper_to_end_every_job() {
    let dir = tempfile::tempdir().unwrap();
    let mut person = client_in(dir.path());
    person.actor = crate::client::Actor::Viewer;
    let heard = stand_in(&person.config.socket_path, |_| {
        Some(json!({"ok": true, "op": "job", "action": "stop-all", "stopping": 1}))
    });
    let reply = person.hold(true).await.unwrap();
    assert_eq!(reply["held"], true);
    assert_eq!(reply["jobs"]["stopping"], 1, "{reply}");
    assert_eq!(reply["jobs"]["unresolved"], json!([]));
    let asked = heard.lock().unwrap().clone();
    assert_eq!(
        asked,
        [json!({"op": "job", "action": "stop-all", "reason": "person"})]
    );
    assert!(
        !reply["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|warning| warning.as_str().unwrap().contains("background jobs"))
    );

    // A helper that cannot be told is said.
    let dir = tempfile::tempdir().unwrap();
    let mut person = client_in(dir.path());
    person.actor = crate::client::Actor::Viewer;
    stand_in(&person.config.socket_path, |_| None);
    let reply = person.hold(true).await.unwrap();
    assert!(
        reply["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|warning| warning == "Atlas could not reach the helper to end its background jobs"),
        "{reply}"
    );
}

#[test]
fn the_stop_reply_says_what_was_left() {
    let waited = Duration::from_millis(412);
    let mut ended = job_view(ID, "ended");
    ended["how"] = json!("stopped");
    ended["signal"] = json!("SIGTERM");
    ended["left"] = json!([]);
    assert_eq!(
        stopped(&id(), &shown(&ended), waited),
        json!({"ok": true, "id": ID, "state": "ended", "how": "stopped", "signal": "SIGTERM",
            "waitedMs": 412, "left": []})
    );

    ended["signal"] = json!("SIGKILL");
    ended["left"] = json!([{"pid": 4377, "name": "sleep"}]);
    let reply = stopped(&id(), &shown(&ended), waited);
    assert_eq!(reply["left"][0]["pid"], 4377);
    assert_eq!(
        reply["next"],
        "Processes recorded outside the job's group may still be running."
    );

    let mut stopping = job_view(ID, "stopping");
    stopping["remaining"] = json!(2);
    let reply = stopped(&id(), &shown(&stopping), Duration::from_secs(10));
    assert_eq!(
        reply,
        json!({"ok": false, "code": "job", "reason": "still-stopping", "id": ID,
            "state": "stopping", "remaining": 2, "waitedMs": 10000, "uncertain": false,
            "error": "The job has not ended yet; Atlas keeps stopping it",
            "next": "atlas job list shows when it has ended."})
    );
}

#[test]
fn stopping_every_job_says_how_many_and_which_are_left() {
    let mut reply = json!({"ok": true});
    Everyone {
        asked: 3,
        left: 1,
        refused: 0,
        unknown: 0,
        unresolved: 0,
        unread: 0,
        error: None,
    }
    .say(&mut reply);
    assert_eq!(reply["jobsStopped"], 2);
    assert_eq!(
        reply["warnings"],
        json!(["1 background job still ran when Atlas stopped waiting"])
    );

    let mut reply = json!({"ok": true});
    Everyone {
        asked: 0,
        left: 0,
        refused: 0,
        unknown: 0,
        unresolved: 0,
        unread: 0,
        error: Some("Connection refused".into()),
    }
    .say(&mut reply);
    assert!(
        reply["warnings"][0]
            .as_str()
            .unwrap()
            .starts_with("Atlas could not stop the helper's background jobs")
    );
}

#[tokio::test]
async fn a_jobs_log_is_read_without_control_and_a_refusal_keeps_its_code() {
    let dir = tempfile::tempdir().unwrap();
    let client = client_in(dir.path());
    let _held = client.controller.acquire(false).unwrap();
    stand_in(&client.config.socket_path, |request| {
        Some(match request["id"].as_str() {
            Some(ID) => json!({"ok": true, "op": "job", "action": "log", "id": ID,
                "data": STANDARD.encode(b"hello \xff\n"), "size": 81234,
                "outputTruncated": true, "logResets": 0}),
            _ => json!({"ok": false, "code": "bad-request", "error": "unknown op 'job'",
                "uncertain": false}),
        })
    });
    let reply = log(&client, &id(), 8, None).await.unwrap();
    assert_eq!(reply["output"], "hello \u{fffd}\n");
    assert_eq!(reply["size"], 81234);
    assert_eq!(reply["outputTruncated"], true);

    let other = JobId::parse("000000000000").unwrap();
    let error = log(&client, &other, 8, None).await.unwrap_err();
    assert_eq!(error.code, "bad-request");
}

#[tokio::test]
async fn a_stop_the_client_leaves_is_finished_by_the_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-stop");
    let ended = Arc::new(Mutex::new(false));
    let shown = ended.clone();
    stand_in(&client.config.socket_path, move |request| {
        Some(match request["action"].as_str() {
            Some("stop") => json!({"ok": true, "op": "job", "action": "stop",
                "job": job_view(ID, "stopping"), "signalled": "SIGTERM"}),
            _ => {
                let mut view = job_view(
                    ID,
                    if *shown.lock().unwrap() {
                        "ended"
                    } else {
                        "stopping"
                    },
                );
                view["how"] = json!("stopped");
                json!({"ok": true, "op": "job", "action": "show", "job": view})
            }
        })
    });
    let expected: Expected = serde_json::from_value(
        json!({"boot": "B", "pid": 4312, "start": [1761650000, 123456], "pgid": 4312}),
    )
    .unwrap();
    let ownership = client.controller.acquire_beside_commands().unwrap();
    let acknowledged = stop_held(&client, &id(), &expected, Duration::from_secs(5))
        .await
        .unwrap();
    drop(ownership);
    let job = id();
    let waiting = waited_for(
        &client,
        &job,
        Duration::from_secs(5),
        &acknowledged,
        Found {
            expected,
            owner: None,
            checked: Checked::Task,
        },
    );
    // The client goes away while it waits.
    assert!(
        tokio::time::timeout(Duration::from_millis(300), waiting)
            .await
            .is_err()
    );
    assert!(
        client.controller.pending().unwrap().is_empty(),
        "an acknowledged stop leaves nothing pending"
    );
    *ended.lock().unwrap() = true;
    assert_eq!(
        show(&client, &job).await.unwrap().state(),
        Some(JobState::Ended)
    );
}

#[tokio::test]
async fn listing_never_rewrites_the_identity_the_task_first_noted() {
    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-start");
    let mut view = job_view(ID, "running");
    view["task"] = json!(client.task.as_ref().unwrap().key());
    note(&client, None, entry(&viewed(&view)).unwrap()).unwrap();
    let mut other = view.clone();
    other["start"] = json!([1761650001, 0]);
    other["state"] = json!("ended");
    other["how"] = json!("exited");
    let listed = other.clone();
    stand_in(&client.config.socket_path, move |_| {
        Some(json!({"ok": true, "op": "job", "action": "show", "jobs": [listed]}))
    });
    let reply = list(&client, false).await.unwrap();
    assert_eq!(reply["jobs"][0]["mismatch"], true, "{reply}");
    let record = Store::at(client.output_dir().unwrap())
        .load(client.task.as_ref().unwrap().key())
        .unwrap();
    let kept = record.job(&id()).unwrap();
    assert_eq!(kept.expected.start, [1761650000, 123456]);
    assert_eq!(
        kept.state,
        JobState::Running.into(),
        "nothing of it was rewritten"
    );
}

#[tokio::test]
async fn listing_notes_how_far_a_job_got_when_its_identity_agrees() {
    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-start");
    let mut view = job_view(ID, "running");
    view["task"] = json!(client.task.as_ref().unwrap().key());
    note(&client, None, entry(&viewed(&view)).unwrap()).unwrap();
    view["state"] = json!("ended");
    view["how"] = json!("leader-gone");
    view["left"] = json!([{"pid": 9, "name": "node"}]);
    let listed = view.clone();
    stand_in(&client.config.socket_path, move |_| {
        Some(json!({"ok": true, "op": "job", "action": "show", "jobs": [listed]}))
    });
    let reply = list(&client, false).await.unwrap();
    assert_eq!(reply["jobs"][0]["left"][0]["name"], "node");
    assert!(reply["jobs"][0].get("mismatch").is_none());
    let record = Store::at(client.output_dir().unwrap())
        .load(client.task.as_ref().unwrap().key())
        .unwrap();
    assert!(record.job(&id()).unwrap().ended());
    assert!(!record.holds_anything());
}

#[tokio::test]
async fn another_tasks_log_is_read_only_with_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-start");
    let theirs = crate::host_session::Key::parse("3f9a1c07b2e4").unwrap();
    let task = theirs.clone();
    stand_in(&client.config.socket_path, move |request| {
        Some(match request["action"].as_str() {
            Some("show") => {
                let mut view = job_view(ID, "running");
                view["task"] = json!(task);
                json!({"ok": true, "op": "job", "action": "show", "job": view})
            }
            _ => json!({"ok": true, "op": "job", "action": "log", "id": ID, "data": "",
                "size": 0, "outputTruncated": false, "logResets": 0}),
        })
    });
    let error = log(&client, &id(), 8, None).await.unwrap_err();
    assert_eq!(error.details["reason"], "other-task");
    assert!(
        error
            .error
            .contains("atlas job log 7c2e91a04b3f --task 3f9a1c07b2e4")
    );
    assert_eq!(
        log(&client, &id(), 8, Some(&theirs)).await.unwrap()["ok"],
        true
    );
}

#[tokio::test]
async fn a_stop_the_helper_could_not_carry_out_for_every_job_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let mut person = client_in(dir.path());
    person.actor = crate::client::Actor::Viewer;
    stand_in(&person.config.socket_path, |_| {
        Some(
            json!({"ok": true, "op": "job", "action": "stop-all", "stopping": 1,
            "refused": [{"id": ID, "reason": "identity"}], "unknown": [{"id": "000000000000"}]}),
        )
    });
    let reply = person.hold(true).await.unwrap();
    assert!(
        reply["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|warning| warning
                .as_str()
                .unwrap()
                .starts_with("The helper did not stop 2 background jobs")),
        "{reply}"
    );
}

#[test]
fn a_log_out_or_uninstall_counts_what_it_stopped_and_says_what_it_could_not() {
    let mut reply = json!({"ok": true, "loggedOut": true});
    Everyone {
        asked: 2,
        left: 0,
        refused: 1,
        unknown: 1,
        unresolved: 0,
        unread: 0,
        error: None,
    }
    .say(&mut reply);
    assert_eq!(reply["jobsStopped"], 2);
    let warnings = reply["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2, "{reply}");
    assert!(
        warnings[0]
            .as_str()
            .unwrap()
            .contains("nothing was signalled")
    );
    assert!(
        warnings[1]
            .as_str()
            .unwrap()
            .contains("could not see the processes")
    );
}

/// Stop every job through a stand-in whose stop of every job is answered
/// with `stopped`, and whose list of jobs is empty.
async fn stopping_every_job_with(stopped: Value) -> Everyone {
    let dir = tempfile::tempdir().unwrap();
    let client = client_in(dir.path());
    stand_in(&client.config.socket_path, move |request| {
        Some(match request["action"].as_str() {
            Some("stop-all") => stopped.clone(),
            _ => json!({"ok": true, "op": "job", "action": "show", "jobs": []}),
        })
    });
    stop_every(&client, StopReason::Stopped).await
}

#[tokio::test]
async fn a_malformed_stop_acknowledgement_never_becomes_an_empty_successful_result() {
    for reply in [
        json!({"ok": true, "op": "job", "action": "show", "jobs": []}),
        json!({"ok": true, "op": "job"}),
        json!({"ok": true, "op": "job", "action": "stop-all", "stopping": "one"}),
        json!({"ok": true, "op": "job", "action": "stop-all", "stopping": -1}),
        json!({"ok": true, "op": "job", "action": "stop-all", "refused": {}}),
        json!({"ok": true, "op": "job", "action": "stop-all", "unresolved": [{"id": "?"}]}),
        json!({"ok": true, "op": "job", "action": "stop-all", "stopping": 1, "uncertain": true}),
    ] {
        let everyone = stopping_every_job_with(reply.clone()).await;
        assert!(everyone.error.is_some(), "{reply}");
        assert_eq!(everyone.stopped(), 0, "{reply}");
        let mut said = json!({"ok": true});
        everyone.say(&mut said);
        assert_eq!(said["jobsStopped"], 0, "{reply}");
        assert_eq!(
            said["warnings"].as_array().map(Vec::len),
            Some(1),
            "{reply}"
        );
    }

    // A complete stop of every job that leaves out what it need not say is
    // still read as the older helpers sent it.
    let everyone =
        stopping_every_job_with(json!({"ok": true, "op": "job", "action": "stop-all"})).await;
    assert!(everyone.error.is_none());
    assert!(everyone.warnings().is_empty());
}

fn unreadable_row(id: &str) -> Shown {
    shown(&json!({"id": id, "state": "unknown",
        "error": "Atlas cannot tell whether this job's process is running"}))
}

fn ended_row(id: &str) -> Shown {
    let mut ended = job_view(id, "ended");
    ended["how"] = json!("stopped");
    shown(&ended)
}

/// What [`outstanding`] comes to for one job told to stop, with the stop
/// naming `named` unreadable, and every look listing `listed(n)` at its
/// `n`th look; and how many looks there were.
async fn outstanding_after(
    named: &[JobId],
    listed: impl Fn(usize) -> Vec<Shown>,
) -> (Outstanding, usize) {
    let looks = std::cell::Cell::new(0);
    let left = outstanding(1, named, || {
        looks.set(looks.get() + 1);
        let jobs = listed(looks.get());
        async move { Ok(jobs) }
    })
    .await;
    (left, looks.get())
}

#[tokio::test(start_paused = true)]
async fn a_job_told_to_stop_whose_record_can_no_longer_be_read_is_never_counted_stopped() {
    let started = tokio::time::Instant::now();
    let (left, looks) = outstanding_after(&[], |_| vec![unreadable_row(ID)]).await;
    assert_eq!(left, Outstanding { left: 0, unread: 1 });
    assert!(
        started.elapsed() >= JOB_GRACE + BEYOND_GRACE,
        "it is looked at until the wait runs out, {looks} looks"
    );
    let everyone = Everyone {
        asked: 1,
        left: left.left,
        unread: left.unread,
        ..Everyone::default()
    };
    let mut reply = json!({"ok": true, "loggedOut": true});
    everyone.say(&mut reply);
    assert_eq!(reply["jobsStopped"], 0, "{reply}");
    assert_eq!(
        reply["warnings"],
        json!(["Atlas could not read the record of 1 background job; it may still be running"])
    );
}

#[tokio::test(start_paused = true)]
async fn a_job_whose_record_is_read_again_and_has_ended_counts_as_stopped() {
    let (left, looks) = outstanding_after(&[], |look| {
        vec![if look < 3 {
            unreadable_row(ID)
        } else {
            ended_row(ID)
        }]
    })
    .await;
    assert_eq!(left, Outstanding { left: 0, unread: 0 });
    assert_eq!(looks, 3);

    // A record the stop already named unreadable is said by the stop's own
    // count, and does not keep the wait going.
    let other = JobId::parse("000000000000").unwrap();
    let (left, looks) = outstanding_after(std::slice::from_ref(&other), |_| {
        vec![ended_row(ID), unreadable_row(other.as_str())]
    })
    .await;
    assert_eq!(left, Outstanding { left: 0, unread: 0 });
    assert_eq!(looks, 1);
}

#[tokio::test]
async fn unreadable_job_records_remain_visible_during_logout_cleanup() {
    let everyone = stopping_every_job_with(json!({"ok": true, "op": "job", "action": "stop-all",
        "stopping": 1, "unresolved": [{"id": ID}]}))
    .await;
    assert!(everyone.error.is_none());
    assert_eq!(everyone.stopped(), 1, "only the job told to stop");
    let mut reply = json!({"ok": true, "loggedOut": true});
    everyone.say(&mut reply);
    assert_eq!(reply["jobsStopped"], 1);
    assert_eq!(
        reply["warnings"],
        json!(["Atlas could not read the record of 1 background job; it may still be running"])
    );

    let everyone = stopping_every_job_with(json!({"ok": true, "op": "job", "action": "stop-all",
        "unresolved": [{"id": ID}, {"id": "000000000000"}]}))
    .await;
    assert_eq!(everyone.stopped(), 0);
    assert_eq!(
        everyone.warnings(),
        ["Atlas could not read the records of 2 background jobs; they may still be running"]
    );
}

#[tokio::test]
async fn removing_the_socket_after_a_stop_was_sent_does_not_acknowledge_its_outcome() {
    let dir = tempfile::tempdir().unwrap();
    let client = client_in(dir.path());
    std::fs::create_dir_all(client.transport.path.parent().unwrap()).unwrap();
    std::fs::write(&client.transport.path, "endpoint").unwrap();
    let (sent, request) = tokio::sync::oneshot::channel::<()>();
    let socket = client.transport.path.clone();
    // The request has gone out; then the daemon's socket is removed and the
    // read of its reply fails.
    let asked = async move {
        request.await.unwrap();
        std::fs::remove_file(&socket).unwrap();
        Err(Error::new(Code::Io, "Connection reset by peer").uncertain())
    };
    sent.send(()).unwrap();
    let everyone = stopped_every(&client, asked).await;
    assert!(!client.transport.path.exists());
    assert_eq!(
        everyone.error.as_deref(),
        Some("Connection reset by peer"),
        "an unanswered stop is never taken to have found no jobs"
    );
    assert_eq!(everyone.warnings().len(), 1);

    // Only a connection refused before anything was sent shows there is no
    // daemon, and so no job.
    let none = stopped_every(&client, async {
        Err(Error::new(Code::Io, "Could not connect to socket"))
    })
    .await;
    assert!(none.error.is_none());
    assert!(none.warnings().is_empty());
}

#[tokio::test]
async fn an_incomplete_stop_of_every_job_is_said_at_logout() {
    use atlas_core::record_folder::CLEANUP_ENTRIES;
    use atlas_daemon::daemon::job::Jobs;

    let dir = tempfile::tempdir().unwrap();
    let client = client_in(dir.path());
    let daemon = dir.path().join("daemon");
    std::fs::create_dir(&daemon).unwrap();
    let jobs = Jobs::open(
        &daemon,
        "/nonexistent".into(),
        nix::unistd::getuid().as_raw(),
    )
    .unwrap();
    // Exhaust the complete pass too; its lock file adds one more entry.
    for index in 0..CLEANUP_ENTRIES {
        std::fs::write(daemon.join(format!("jobs/unrelated-{index}")), "").unwrap();
    }
    stand_in(&client.config.socket_path, move |request| {
        Some(match request["action"].as_str() {
            Some("stop-all") => jobs.stop_all(StopReason::Stopped),
            _ => jobs.show(None),
        })
    });
    let everyone = stop_every(&client, StopReason::Stopped).await;
    let mut reply = json!({"ok": true, "loggedOut": true});
    everyone.say(&mut reply);
    assert_eq!(reply["jobsStopped"], 0);
    let warnings = reply["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{reply}");
    assert!(
        warnings[0]
            .as_str()
            .unwrap()
            .contains("a job may still be running"),
        "{reply}"
    );
}

#[tokio::test]
async fn a_job_no_tasks_record_lists_is_checked_against_the_helper() {
    let dir = tempfile::tempdir().unwrap();
    let client = agent(client_in(dir.path()), "job-stop");
    let mine = client.task.as_ref().unwrap().key().clone();
    stand_in(&client.config.socket_path, move |_| {
        let mut view = job_view(ID, "running");
        view["task"] = json!(mine);
        Some(json!({"ok": true, "op": "job", "action": "show", "job": view}))
    });
    let found = expected_for(&client, &id(), None).await.unwrap();
    assert_eq!(
        found.checked,
        Checked::Helper,
        "its own task, but no record of it"
    );
    assert_eq!(
        found.owner.as_ref(),
        client.task.as_ref().map(|task| task.key())
    );
}

#[test]
fn a_stop_preserves_older_process_records_without_a_group_after_the_leader_is_gone() {
    let mut gone = job_view(ID, "ended");
    gone["how"] = json!("leader-gone");
    gone["left"] = json!([{"pid": 4313, "name": "sleep"}]);
    let reply = stopped(&id(), &shown(&gone), Duration::ZERO);
    assert_eq!(reply["left"], gone["left"]);
    assert_eq!(
        reply["next"],
        "Atlas sent no further signals to the group once its leader was gone. The recorded processes may still be running."
    );
}

#[test]
fn a_stop_preserves_earlier_signals_and_each_group_recorded_for_the_same_pid() {
    let mut gone = job_view(ID, "ended");
    gone["how"] = json!("leader-gone");
    gone["signal"] = json!("SIGTERM");
    gone["left"] = json!([
        {"pid": 4313, "name": "sleep", "pgid": 4316},
        {"pid": 4313, "name": "sleep", "pgid": 4314},
        {"pid": 4315, "name": "node", "pgid": 4312}
    ]);
    gone["remaining"] = json!(3);
    let reply = stopped(&id(), &shown(&gone), Duration::ZERO);
    assert_eq!(reply["left"], gone["left"]);
    assert_eq!(reply["signal"], "SIGTERM");
    assert_eq!(reply["next"], LEADER_GONE);
    let listed = listed_view(&shown(&gone));
    assert_eq!(listed["left"], gone["left"]);
    assert_eq!(listed["remaining"], 3);
    assert_eq!(listed["signal"], "SIGTERM");
}

#[test]
fn every_view_the_helper_sends_reads_back_as_it_was_sent() {
    let views = [
        r#"{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"session":null,"start":[1761650000,123456],"startedAt":1,"state":"running","task":null,"uid":502}"#,
        r#"{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"session":null,"start":[1761650000,123456],"startedAt":1,"state":"running","task":null,"uid":502}"#,
        r#"{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"session":null,"signal":"SIGTERM","start":[1761650000,123456],"startedAt":1,"state":"stopping","task":null,"uid":502}"#,
        r#"{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"session":null,"signal":"SIGTERM","start":[1761650000,123456],"startedAt":1,"state":"stopping","task":null,"uid":502}"#,
        r#"{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"session":null,"signal":"SIGTERM","start":[1761650000,123456],"startedAt":1,"state":"stopping","task":null,"uid":502}"#,
        r#"{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endedAt":7,"endsAt":18446744073709551615,"exitCode":3,"exitSignal":"SIGKILL","how":"leader-gone","id":"7c2e91a04b3f","left":[{"name":"sleep","pid":4313}],"logResets":0,"name":"nc","pgid":4312,"pid":4312,"remaining":1,"session":null,"signal":"SIGTERM","start":[1761650000,123456],"startedAt":1,"state":"ended","task":"0123456789ab","uid":502}"#,
        r#"{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endedAt":7,"endsAt":18446744073709551615,"exitCode":3,"exitSignal":"SIGKILL","how":"leader-gone","id":"7c2e91a04b3f","left":[{"name":"sleep","pid":4313}],"logResets":0,"name":"nc","pgid":4312,"pid":4312,"remaining":1,"session":null,"signal":"SIGTERM","start":[1761650000,123456],"startedAt":1,"state":"ended","task":"0123456789ab","uid":502}"#,
        r#"{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":0,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"refused":"unobserved","session":null,"signal":null,"start":[1761650000,123456],"startedAt":1,"state":"stopping","task":null,"uid":502}"#,
        r#"{"error":"Atlas cannot tell whether this job's process is running","id":"0123456789ab","state":"unknown"}"#,
        r#"{"adopted":true,"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"session":null,"start":[1761650000,123456],"startedAt":1,"state":"running","task":null,"uid":502}"#,
        r#"{"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"refused":"other-account","remaining":2,"session":null,"signal":null,"start":[1761650000,123456],"startedAt":1,"state":"stopping","task":null,"uid":502}"#,
        r#"{"boot":"6A1E0000-0000-0000-0000-000000000000","endsAt":18446744073709551615,"id":"7c2e91a04b3f","logResets":0,"name":"nc","pgid":4312,"pid":4312,"session":null,"start":[1761650000,123456],"startedAt":1,"state":"running","task":null,"uid":502}"#,
    ];
    for text in views {
        let value: Value = serde_json::from_str(text).unwrap();
        let typed: Shown = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(json!(typed), value, "{text}");
    }
}

/// What [`require_none`] says of a helper whose list holds `jobs`, for a
/// helper running as this test's account.
async fn sign_in_admits(jobs: Vec<Value>) -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let mut client = client_in(dir.path());
    client.config.helper_uid = nix::unistd::getuid().as_raw();
    stand_in(&client.config.socket_path, move |_| {
        Some(json!({"ok": true, "op": "job", "action": "show", "jobs": jobs}))
    });
    require_none(&client).await
}

fn ended(left: Value) -> Value {
    let mut view = job_view(ID, "ended");
    view["boot"] = json!("6A1E0000-0000-0000-0000-000000000000");
    view["how"] = json!("leader-gone");
    view["endedAt"] = json!(30);
    view["left"] = left;
    // No group of this account's is the job's own here.
    view["pgid"] = json!(null);
    view
}

#[test]
fn an_exclusive_command_refuses_a_survivor_count_that_disagrees_with_the_job_list() {
    let mut row = ended(json!([{"pid": 4313, "pgid":4312, "name":"sleep"}]));
    row["pgid"] = json!(4312);
    row["remaining"] = json!(1);
    assert!(viewed(&row).ended_in(60001));
    row["remaining"] = json!(2);
    assert!(!viewed(&row).ended_in(60001));
}

#[test]
fn a_verified_previous_boot_never_assigns_a_reused_pid_to_an_old_job() {
    let uid = nix::unistd::getuid().as_raw();
    let pid = nix::unistd::getpid().as_raw();
    let mut row = ended(json!([{"pid":pid, "pgid":pid, "name":"fixture"}]));
    row["uid"] = json!(uid);
    row["pgid"] = row["pid"].clone();
    assert!(verified_idle(&[shown(&row)], uid));
    assert!(!verified_idle(&[shown(&row)], uid + 1));
    row["boot"] = json!("truncated");
    assert!(!verified_idle(&[shown(&row)], uid));
    row["boot"] = json!(atlas_core::process::boot().unwrap());
    assert!(!verified_idle(&[shown(&row)], uid));
}

#[test]
fn an_ended_job_needs_a_canonical_boot_identity() {
    let mut job = viewed(&ended(json!([{"pid": 4313, "pgid":4312, "name":"sleep"}])));
    job.pgid = job.pid;
    assert!(job.ended_in(60001));
    let boot = job.boot.clone();
    job.boot.truncate(35);
    assert!(!job.ended_in(60001));
    job.boot = boot.to_ascii_lowercase();
    assert!(!job.ended_in(60001));
}

#[test]
fn an_older_daemons_empty_list_cannot_prove_idleness() {
    let mut reply = json!({"ok":true,"op":"job","action":"show","jobs":[]});
    assert!(shown_from(&reply).unwrap().is_empty());
    assert_eq!(complete_from(&reply).unwrap_err().code, Code::Protocol);
    for value in [json!(false), json!("true"), Value::Null] {
        reply["checkedSupervision"] = value;
        assert_eq!(complete_from(&reply).unwrap_err().code, Code::Protocol);
    }
    reply["checkedSupervision"] = json!(true);
    assert!(complete_from(&reply).unwrap().is_empty());
}

#[test]
fn an_exclusive_command_needs_an_explicit_list_of_survivors_even_for_an_ended_job() {
    let mut reply = json!({"ok": true, "op":"job", "action": "show", "jobs": [ended(json!([]))]});
    reply["checkedSupervision"] = json!(true);
    assert_eq!(complete_from(&reply).unwrap().len(), 1);
    reply["jobs"][0].as_object_mut().unwrap().remove("left");
    assert!(shown_from(&reply).is_ok());
    assert_eq!(complete_from(&reply).unwrap_err().code, Code::Protocol);
}

#[tokio::test]
async fn a_sign_in_goes_ahead_when_every_job_ended_clean() {
    sign_in_admits(vec![]).await.unwrap();
    sign_in_admits(vec![ended(json!([]))]).await.unwrap();
}

#[tokio::test]
async fn a_sign_in_is_refused_while_a_job_may_still_run() {
    let unreadable = json!({"id": ID, "state": "unknown", "error": "unreadable"});
    let later = json!({"id": ID, "state": "paused", "shape": "later"});
    for jobs in [
        vec![job_view(ID, "starting")],
        vec![job_view(ID, "launched")],
        vec![job_view(ID, "running")],
        vec![job_view(ID, "stopping")],
        vec![ended(json!([])), unreadable],
        vec![later],
    ] {
        let refused = sign_in_admits(jobs.clone()).await.unwrap_err();
        assert_eq!(refused.code, Code::Busy, "{jobs:?}");
        assert_eq!(
            refused.error,
            "An agent's background job is still running. Stop it, or try again when it ends."
        );
        assert_eq!(refused.holder, Some(atlas_core::error::Holder::Agent));
        assert_eq!(refused.details["running"], "job");
    }
}

#[tokio::test]
async fn a_sign_in_waits_for_what_an_ended_job_left_running() {
    let mut survivor =
        atlas_core::spawn::spawn(std::process::Command::new("/bin/sleep").arg("30")).unwrap();
    let left = json!([{"pid": survivor.id(), "name": "sleep"}]);

    let refused = sign_in_admits(vec![ended(left.clone())]).await.unwrap_err();
    assert_eq!(refused.details["running"], "job");

    survivor.kill().unwrap();
    survivor.wait().unwrap();
    sign_in_admits(vec![ended(left)]).await.unwrap();
}

#[tokio::test]
async fn a_sign_in_waits_for_work_a_survivor_handed_to_a_child_before_it_exited() {
    use std::os::unix::process::CommandExt;
    let mut survivor = atlas_core::spawn::spawn(
        std::process::Command::new("/bin/sh")
            .args(["-c", "/bin/sleep 30 >/dev/null 2>&1 & echo $!"])
            .stdout(std::process::Stdio::piped())
            .process_group(0),
    )
    .unwrap();
    let pid = survivor.id();
    let mut said = String::new();
    std::io::Read::read_to_string(survivor.stdout.as_mut().unwrap(), &mut said).unwrap();
    survivor.wait().unwrap();
    let child: i32 = said.trim().parse().unwrap();
    let left = json!([{"pid": pid, "name": "sh", "pgid": pid}]);

    let refused = sign_in_admits(vec![ended(left.clone())]).await.unwrap_err();
    assert_eq!(refused.details["running"], "job");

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
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    sign_in_admits(vec![ended(left)]).await.unwrap();
}

#[tokio::test]
async fn a_sign_in_is_refused_when_the_helpers_job_list_cant_be_read() {
    let dir = tempfile::tempdir().unwrap();
    let client = client_in(dir.path());

    let refused = require_none(&client).await.unwrap_err();
    assert_eq!(refused.code, Code::Job);
    assert_eq!(
        refused.error,
        "Atlas couldn't read the helper's background jobs. Try again."
    );

    stand_in(&client.config.socket_path, |_| {
        Some(
            json!({"ok": false, "code": "job", "reason": "unobserved", "uncertain": false,
            "error": "The helper couldn't account for every job"}),
        )
    });
    assert_eq!(require_none(&client).await.unwrap_err().code, Code::Job);
}
