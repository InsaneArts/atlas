//! Read-only evidence of two logins displacing each other's Bluetooth audio
//! connections. The live messages need not survive in the log store.
use crate::{
    account::FIRST_USER_UID,
    bounded,
    process::{self, Instance},
};
use std::{process::Command, time::Duration};

const ACCESSORY: &str = "/System/Library/CoreServices/audioaccessoryd";
const AUDIO: &str = "/usr/sbin/coreaudiod";
const FILTER: &str = r#"process == "coreaudiod" AND subsystem == "com.apple.bluetooth" AND category == "BTAudio" AND eventMessage BEGINSWITH "XPC incoming connection from ""#;

type Agent = (u32, Instance);

/// Only the verdict is shown. Never include log messages or IDs in a report.
#[derive(Debug, PartialEq, Eq)]
pub enum Check {
    Quiet,
    Inconclusive,
    Competing([Agent; 2]),
}

impl Check {
    pub fn summary(&self) -> &'static str {
        match self {
            Self::Quiet => "No sustained Core Audio connection loop observed.",
            Self::Inconclusive => "Could not verify Core Audio activity across logins.",
            Self::Competing(_) => {
                "Core Audio is busy and two accounts keep alternating Bluetooth audio registrations."
            }
        }
    }
}

fn output(command: &mut Command, seconds: u64) -> Option<String> {
    let result = bounded::output_with_limit(
        command.env("LC_ALL", "C"),
        Duration::from_secs(seconds),
        1024 * 1024,
    )
    .ok()?;
    if !result.status.success() || !result.stderr.is_empty() {
        return None;
    }
    String::from_utf8(result.stdout).ok()
}

#[derive(PartialEq)]
struct Snapshot {
    audio: Instance,
    busy: bool,
    agents: Vec<Agent>,
}

fn listed<'a>(text: &'a str, path: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    text.lines().filter_map(move |line| {
        let mut fields = line.split_whitespace();
        let pid = fields.next()?;
        let cpu = fields.next()?;
        (fields.next()? == path && fields.next().is_none()).then_some((pid, cpu))
    })
}

fn service(pid: &str) -> Option<process::Info> {
    let info = process::info(pid.parse().ok()?).ok()??;
    (info.ppid == 1 && !info.zombie && !info.stopped).then_some(info)
}

fn agent((pid, _): (&str, &str)) -> Option<Agent> {
    let info = service(pid)?;
    (info.uid >= FIRST_USER_UID && info.ruid == info.uid).then_some((info.uid, info.instance))
}

fn snapshot() -> Option<Snapshot> {
    let text = output(
        Command::new("/bin/ps").args(["-axww", "-o", "pid=,pcpu=,comm="]),
        1,
    )?;
    let (pid, cpu) = listed(&text, AUDIO).next()?;
    let mut agents = listed(&text, ACCESSORY)
        .map(agent)
        .collect::<Option<Vec<_>>>()?;
    agents.sort_by_key(|agent| agent.0);
    Some(Snapshot {
        audio: service(pid)?.instance,
        busy: cpu.parse::<f32>().ok()? >= 20.0,
        agents,
    })
}

/// A brief burst, a single caller or a succession of new PIDs isn't the
/// sustained back-and-forth seen with two long-lived agents.
fn classify(before: &Snapshot, after: &Snapshot, stream: &str) -> Check {
    let [a, b] = before.agents.as_slice() else {
        return Check::Inconclusive;
    };
    if before != after || a.0 == b.0 {
        return Check::Inconclusive;
    }
    alternating(stream, before.audio.pid, [*a, *b])
}

fn alternating(stream: &str, audio: i32, agents: [Agent; 2]) -> Check {
    let [(_, a), (_, b)] = agents;
    let mut last = None;
    let mut count = 0;
    let mut repeats = 0;
    let mut first = None;
    let mut span = 0.0;
    let prefix = format!(" coreaudiod[{audio}:");
    for line in stream.lines().filter(|s| s.contains(&prefix)) {
        let Some((second, pid)) = caller(line) else {
            return Check::Inconclusive;
        };
        if ![a.pid, b.pid].contains(&pid) {
            return Check::Quiet;
        }
        // Compact times end in SS.mmm. Allow a minute boundary.
        span = (second - *first.get_or_insert(second)).rem_euclid(60.0);
        repeats += usize::from(last == Some(pid));
        last = Some(pid);
        count += 1;
    }
    // The live stream can drop individual events. Require at least 90%
    // of transitions to alternate, even when both agents are busy.
    if count == 0 {
        Check::Inconclusive
    } else if count >= 50 && (1.0..=4.0).contains(&span) && repeats * 10 < count {
        Check::Competing(agents)
    } else {
        Check::Quiet
    }
}

fn caller(line: &str) -> Option<(f64, i32)> {
    let second = line.get(17..23)?.parse().ok()?;
    let (_, message) =
        line.split_once("] [com.apple.bluetooth:BTAudio] XPC incoming connection from ")?;
    let (_, pid) = message.rsplit_once(" ")?;
    Some((second, pid.parse().ok()?))
}

/// Call off the async runtime. Sample only while Core Audio is busy and
/// two accounts have agents. Discard partial and stale observations.
pub fn check() -> Check {
    observe().unwrap_or(Check::Inconclusive)
}

fn observe() -> Option<Check> {
    let before = snapshot()?;
    if !before.busy || before.agents.len() < 2 {
        return Some(Check::Quiet);
    }
    if before.agents.len() != 2 {
        return None;
    }
    let stream = output(
        Command::new("/usr/bin/log").args([
            "stream",
            "--style",
            "compact",
            "--timeout",
            "3s",
            "--predicate",
            FILTER,
        ]),
        4,
    )?;
    Some(classify(&before, &snapshot()?, &stream))
}

#[cfg(test)]
#[path = "audio_tests.rs"]
mod tests;
