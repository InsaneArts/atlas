//! Views of what a task installs and cleans up: an install, a cleanup's
//! preview, the steps a run took, and what was kept on purpose apart from
//! what failed.
use super::{Rendered, beside_failure, items, printable_strings, style, text};
use serde_json::Value;

/// A cleanup's preview or run: one line per step, then the apps opened by
/// name it leaves to the agent. A run that did not finish says why on
/// standard error, its steps still on standard output.
pub(super) fn cleanup(value: &Value) -> Rendered {
    let steps = value["steps"].as_array().map_or(&[][..], Vec::as_slice);
    let preview = value["preview"] == true;
    let mut lines = Vec::new();

    if steps.is_empty() {
        lines.push(format!("{} Nothing to clean up in the helper", style::ok()));
    } else {
        if preview {
            lines.push(format!(
                "Cleaning up would take these steps ({} does it):",
                style::cmd("atlas cleanup --apply")
            ));
        } else if value["ok"] == true {
            lines.push(format!("{} Cleaned up", style::ok()));
        }
        lines.extend(steps.iter().map(|entry| step(entry, preview)));
    }

    let left: Vec<String> = items(&value["left"])
        .filter_map(|left| left["app"].as_str())
        .map(|app| text::printable(app).into_owned())
        .collect();
    if !left.is_empty() {
        lines.push(style::dim(format!(
            "Apps Atlas did not quit: {}.",
            left.join(", ")
        )));
    }

    beside_failure(lines.join("\n"), value)
}

/// An app installed into the helper: where it went, whether it opens by
/// its name yet, and what takes it away.
pub(super) fn install_app(value: &Value) -> String {
    let app = text::printable(value["app"].as_str().unwrap_or("the app")).into_owned();
    let mut line = format!("{} Installed {app}", style::ok());
    if let Some(path) = value["path"].as_str() {
        line.push_str(&format!(" at {}", text::printable(path)));
    }
    if value["registered"] == false {
        line.push_str(&format!(
            "\n  {}",
            style::dim(
                "macOS has not registered it yet: atlas open --app NAME opens it from where it is"
            )
        ));
    }
    line.push_str(&format!(
        "\n  {}",
        style::dim("atlas cleanup --apply moves it aside once the task is done, unless it changed")
    ));
    line
}

/// One step: its number, what it does and to what, and how far it got.
fn step(step: &Value, preview: bool) -> String {
    let n = step["n"].as_u64().unwrap_or(0);
    if preview {
        match step["keep"].as_str() {
            Some("browser-in-use") => {
                return format!("  {n}. Wait for the browser to quit · its windows may be in use");
            }
            Some("needs-step") => return format!("  {n}. Wait for the earlier step to finish"),
            _ => {}
        }
    }
    let what = match step["do"].as_str() {
        Some("quit") => {
            let apps: Vec<String> = items(&step["apps"])
                .map(|app| {
                    format!(
                        "{} ({})",
                        text::printable(app["app"].as_str().unwrap_or("an app")),
                        app["pid"]
                    )
                })
                .collect();
            if apps.is_empty() {
                "Quit what runs from this task's copies".to_owned()
            } else {
                format!("Quit {}", apps.join(", "))
            }
        }
        Some("close-window") => {
            let app = text::printable(step["app"].as_str().unwrap_or("the app"));
            let target = match step["window"].as_i64() {
                Some(window) => format!("window {window} of {app}"),
                None => format!("a window of {app}"),
            };
            if preview && step["present"] == false {
                format!("Already closed · {target}")
            } else if preview && let Some(keep) = step["keep"].as_str() {
                format!("Keep {target} · {}", reason(keep))
            } else if preview && step["shown"] == false {
                format!("Leave {target} open · {}", reason("not-shown"))
            } else if preview
                && !matches!(step["state"].as_str(), Some("done" | "kept"))
                && (step["present"] != true || step["shown"] != true)
            {
                format!("Check {target} · its status is unknown")
            } else {
                format!("Close {target}")
            }
        }
        Some("undo-plan") => {
            let targets = printable_strings(&step["targets"]);
            let id = step["planId"].as_str().unwrap_or("?");
            if targets.is_empty() {
                format!("Roll back copy {id} into the helper")
            } else {
                format!(
                    "Roll back copy {id} into the helper ({})",
                    targets.join(", ")
                )
            }
        }
        Some("remove-install") => format!(
            "Move {} from Applications aside in the helper",
            text::printable(step["app"].as_str().unwrap_or("the app"))
        ),
        Some("check-outputs") => "Check the copies of collected files are still kept".to_owned(),
        Some("find-jobs") => "Check for background jobs".to_owned(),
        Some("stop-job") => format!(
            "Stop background job {} ({})",
            step["id"].as_str().unwrap_or("?"),
            text::printable(step["name"].as_str().unwrap_or("job"))
        ),
        Some("remove-copy") => {
            let path = text::printable(step["path"].as_str().unwrap_or("?")).into_owned();
            match step["app"].as_str() {
                Some(app) => format!("Remove the copy at {path} ({})", text::printable(app)),
                None => format!("Remove the copy at {path}"),
            }
        }
        other => other.unwrap_or("step").to_owned(),
    };

    let state = step["state"].as_str();
    let reason = step["reason"].as_str().map(reason);
    let mark = match state {
        Some("done") => style::ok(),
        Some("kept") => style::warn(),
        Some("failed" | "blocked") => style::fail(),
        Some("uncertain") => style::unknown(),
        _ => " ".to_owned(),
    };
    let said = match (state, reason) {
        (Some("done"), _) if step["alreadyGone"] == true => " · already gone".to_owned(),
        (Some("done"), _) if step["held"].is_string() => format!(
            " · held at {}; removed after {} days",
            text::printable(step["held"].as_str().unwrap_or_default()),
            atlas_client::environment::HELD_DAYS
        ),
        (Some("kept"), Some(reason)) => format!(" · kept: {reason}"),
        (Some("failed"), _) if step["do"] == "find-jobs" && step["reason"] == "daemon" => {
            " · Atlas couldn't verify every background job. Check the helper's Atlas version and try again.".to_owned()
        }
        (Some("failed"), Some(reason)) if step["retry"] == true => {
            format!(" · couldn't: {reason}; try again")
        }
        (Some("failed"), Some(reason)) => format!(" · couldn't: {reason}"),
        (Some("blocked"), Some(reason)) => format!(" · not run: {reason}"),
        (Some("blocked"), None) => " · not run".to_owned(),
        (Some("uncertain"), _) => " · outcome unknown".to_owned(),
        _ => String::new(),
    };
    let mut line = format!("{mark} {n}. {what}{}", style::dim(said));
    for file in items(&step["notKept"]) {
        let source = match file["source"].as_str().filter(|source| !source.is_empty()) {
            Some(source) => text::printable(source).into_owned(),
            None => "files a collection whose receipt is gone kept".to_owned(),
        };
        line.push_str(&format!(
            "\n     {}",
            style::dim(format!("not kept here, so kept in the helper: {source}"))
        ));
    }
    if let Some(left) = super::process_history(&step["left"]) {
        line.push_str(&format!("\n     {}", style::dim(left)));
    }
    line
}

/// Why a step was kept or failed, in words.
fn reason(reason: &str) -> &str {
    match reason {
        "changed" => "changed since it was installed",
        "replaced" => "something else is there now",
        "another-session" => "another session made it",
        "label-unreadable" => "Atlas cannot tell whose it is",
        "kept-targets" => "the helper changed some of its files since",
        "other-volume" => "it could not be moved aside without copying",
        "unreadable" => "Atlas cannot read its record of it",
        "timeout" => "it did not quit in time",
        "still-open" => "the window is still open",
        "shared-window" => "someone else may be using the window",
        "not-shown" => "the window is minimized, hidden or on another Space",
        "in-use" => "still in use",
        "browser-in-use" => "a browser may have windows in use",
        "io" => "the file system refused",
        "helper" => "the helper could not do it",
        "needs-step" => "a step before it is not done",
        "stopped" => "agents are stopped",
        "output-not-kept" => "a collected copy is missing or changed",
        "still-stopping" => "the job has not ended yet",
        "identity" => "the job is no longer the process Atlas started",
        "other-account" => "part of the job runs as another account",
        "daemon" => "the helper could not be reached",
        other => other,
    }
}
