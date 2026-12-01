//! Views of looking after Atlas itself: agents, switching, updates,
//! removal and the menu bar's login item.
use super::{Rendered, card, items, strings, style, text};
use crate::ui::table;
use atlas_core::error::Code;
use serde_json::Value;

fn agent_name(id: &str) -> &str {
    match atlas_agents::Agent::named(id) {
        Some(agent) => agent.display_name(),
        None if id == atlas_agents::claude_app::ID => "Claude app",
        None => id,
    }
}

pub(super) fn agents(value: &Value) -> String {
    let agents: Vec<&Value> = items(&value["agents"]).collect();
    let rows: Vec<Vec<String>> = agents
        .iter()
        .map(|agent| {
            let state = if agent["installed"] != true {
                format!("{} not installed", style::unknown())
            } else if agent["error"].is_string() {
                format!("{} not answering", style::warn())
            } else if agent["connected"] == true {
                format!("{} connected", style::ok())
            } else {
                format!("{} not connected", style::unknown())
            };

            let version = agent["version"]
                .as_str()
                .and_then(|version| version.split_whitespace().find(|word| word.contains('.')))
                .unwrap_or("");

            vec![
                agent_name(agent["agent"].as_str().unwrap_or("?")).to_owned(),
                version.to_owned(),
                state,
            ]
        })
        .collect();

    let mut lines = vec![table::render(&["AGENT", "VERSION", "ATLAS"], &rows)];

    if agents.iter().any(|agent| {
        agent["installed"] == true && agent["connected"] != true && agent["error"].is_null()
    }) {
        lines.push(format!(
            "\nTo connect: {}",
            style::cmd("atlas agents install")
        ));
    }

    lines.join("\n")
}

/// Which instruction files now carry the Atlas section.
pub(super) fn agents_project(value: &Value) -> String {
    let mut lines = Vec::new();
    let mut changed = false;

    for file in items(&value["files"]) {
        let path = file["path"].as_str().unwrap_or("?");
        let name = std::path::Path::new(path)
            .file_name()
            .map_or(path.into(), |name| name.to_string_lossy());

        let line = match file["change"].as_str() {
            Some("added") => format!("Added Atlas to {name}"),
            Some("updated") => format!("Updated Atlas in {name}"),
            Some("removed") => format!("Took Atlas out of {name}"),
            Some("absent") => format!("{name} has no Atlas section"),
            _ => format!("{name} already has Atlas"),
        };

        changed |= matches!(file["change"].as_str(), Some("added" | "updated"));
        lines.push(format!("{} {}", style::ok(), text::printable(&line)));
    }

    if changed {
        lines.push(style::dim(
            "Agents working here will now test changes in the helper.",
        ));
    }
    if lines.is_empty() {
        lines.push(format!("{} No Atlas section here", style::ok()));
    }
    for warning in items(&value["warnings"]) {
        lines.push(style::dim(text::printable(
            warning.as_str().unwrap_or_default(),
        )));
    }

    lines.join("\n")
}

pub(super) fn agents_change(value: &Value) -> Rendered {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut connected = false;

    for agent in items(&value["agents"]) {
        let name = agent_name(agent["agent"].as_str().unwrap_or("?"));

        if agent["ok"] == true {
            connected |= agent["connected"] == true;
            let state = if agent["connected"] == true {
                "connected"
            } else {
                "disconnected"
            };
            out.push(format!("{} {name} {state}", style::ok()));
        } else {
            err.push(card(
                &format!("{name}: {}", agent["error"].as_str().unwrap_or("failed")),
                Some(Code::Agents),
                false,
            ));
        }
    }

    for agent in items(&value["agents"]) {
        if agent["ok"] == true && agent["restart"] == true {
            let words = agent["agent"]
                .as_str()
                .and_then(atlas_agents::Agent::named)
                .and_then(|agent| agent.metadata().restart)
                .unwrap_or("Quit and reopen the Claude app for this to take effect.");
            out.push(style::dim(words));
        }
    }

    if connected {
        out.push(style::dim("New sessions know how to use Atlas."));
        out.push(format!(
            "In each project, {} tells its agents to test with it.",
            style::cmd("atlas agents project")
        ));
    }

    Rendered {
        out: out.join("\n"),
        err: err.join("\n"),
    }
}

pub(super) fn switch(value: &Value) -> String {
    if let Some(accounts) = value["accounts"].as_array() {
        if accounts.is_empty() {
            return "No other account to switch to.".to_owned();
        }

        let rows: Vec<Vec<String>> = accounts
            .iter()
            .map(|account| {
                vec![
                    text::printable(account["realName"].as_str().unwrap_or("")).into_owned(),
                    text::printable(account["name"].as_str().unwrap_or("?")).into_owned(),
                    if account["helper"] == true {
                        "helper"
                    } else {
                        ""
                    }
                    .to_owned(),
                ]
            })
            .collect();

        return table::render(&["NAME", "ACCOUNT", ""], &rows);
    }

    match value["choose"].as_str() {
        Some(name) => format!(
            "{} Screen locked. Click Switch User and choose {}.",
            style::ok(),
            text::printable(name)
        ),
        None => format!("{} Screen locked.", style::ok()),
    }
}

/// `Atlas-0.3.0-macos.zip` as `0.3.0`.
fn version(name: &str) -> &str {
    name.strip_prefix("Atlas-")
        .and_then(|rest| rest.strip_suffix("-macos.zip"))
        .unwrap_or(name)
}

pub(super) fn update(value: &Value) -> Rendered {
    if value["vmsOnly"] == true {
        // Each VM's line, and the failure's card when one was not updated.
        return super::beside_failure(vms_updated(&value["vms"]), value);
    }
    if value["updated"] == false {
        let installed = value["version"].as_str().unwrap_or("");
        let available = version(value["available"].as_str().unwrap_or(installed));
        return Rendered::out(if available.is_empty() || available == installed {
            format!("{} Atlas {installed} is up to date", style::ok())
        } else {
            format!(
                "{} Atlas {installed} is installed; {available} is not newer. --force installs it anyway.",
                style::ok()
            )
        });
    }

    let helper = &value["helper"];

    if value["ok"] != true {
        let step = match helper["failedStep"].as_str() {
            Some("install") => "installing the shared command",
            Some("restart") => "restarting the helper",
            Some("start-input") => "starting input",
            Some("setup --apply") => "checking the setup",
            _ => "moving the helper onto it",
        };

        let reason = helper["failure"]["error"]
            .as_str()
            .or_else(|| helper["error"].as_str())
            .or_else(|| value["error"].as_str())
            .unwrap_or("it did not finish");

        return Rendered::err(format!(
            "{}\n  {} Fix that, then run atlas update again to finish.",
            card(
                &format!("The app was updated, but {step} failed: {reason}"),
                None,
                false,
            ),
            style::dim("→")
        ));
    }

    let to = version(value["to"].as_str().unwrap_or(""));

    // Nothing was set up yet, so there was no helper to move.
    if helper["next"] == "atlas init" {
        return Rendered::out(format!(
            "{} Updated Atlas to {to}\n  Run {} to set up the helper.",
            style::ok(),
            style::cmd("atlas init")
        ));
    }

    let mut lines = vec![if value["resumed"] == true {
        format!("{} Finished the earlier update", style::ok())
    } else {
        format!("{} Updated Atlas to {to}", style::ok())
    }];

    let refreshed = helper["agents"]["refreshed"]
        .as_array()
        .map(Vec::len)
        .unwrap_or(0);
    let mut facts = vec!["the helper runs it now".to_owned()];

    if refreshed > 0 {
        facts.push("agent plugins refreshed".to_owned());
    }

    lines.push(format!("  {}", style::dim(facts.join(" · "))));

    Rendered::out(lines.join("\n"))
}

pub(super) fn uninstall(value: &Value) -> String {
    if value["cancelled"] == true {
        return format!(
            "{} The uninstall is called off\n  {}",
            style::ok(),
            style::dim("Atlas stays. VMs it removed stay removed; the others are as they were.")
        );
    }
    let mut lines = vec![format!("{} Atlas is removed", style::ok())];

    if let (Some(_), Some(command)) = (
        value["kept"]["helperAccount"].as_str(),
        value["kept"]["remove"].as_str(),
    ) {
        lines.push(format!(
            "  To delete the helper account too: {} (it's logged out, so this is safe).",
            style::cmd(command)
        ));
    }

    lines.join("\n")
}

pub(super) fn desktop_added(value: &Value) -> String {
    let name = text::printable(value["added"]["name"].as_str().unwrap_or("the VM")).into_owned();
    let added = format!(
        "{} The VM \u{201c}{name}\u{201d} is added to {}",
        style::ok(),
        text::printable(value["settings"].as_str().unwrap_or("the settings")),
    );
    // A VM the add resumed itself needs nothing more of the person.
    match value["next"].as_str() {
        Some(next) => format!("{added}\n  {}", style::dim(text::printable(next))),
        None => added,
    }
}

pub(super) fn desktop_maintained(value: &Value) -> String {
    let name = text::printable(value["desktop"].as_str().unwrap_or("the VM")).into_owned();
    if value["maintenance"] == "on" {
        // A window closed, or behind others, is no window taking input.
        let first = match value["window"].as_str() {
            Some("closed") => format!(
                "{} The VM \u{201c}{name}\u{201d} is under maintenance and agents wait, but its \
                 window is closed.",
                style::warn()
            ),
            Some("hidden") => format!(
                "{} The VM \u{201c}{name}\u{201d} is under maintenance and agents wait, but its \
                 window is behind other windows.",
                style::warn()
            ),
            _ => format!(
                "{} The window of the VM \u{201c}{name}\u{201d} takes your keyboard and mouse; \
                 agents wait.",
                style::ok()
            ),
        };
        let mut lines = vec![first];
        if let Some(pending) = value["pending"].as_str() {
            lines.push(format!("  {}", text::printable(pending)));
        }
        lines.push(format!(
            "  {}",
            style::dim(text::printable(value["next"].as_str().unwrap_or_default()))
        ));
        return lines.join("\n");
    }
    if value["already"] == true {
        return format!(
            "{} No maintenance of the VM \u{201c}{name}\u{201d} is kept; agents may go on.",
            style::ok()
        );
    }
    format!(
        "{} Maintenance of the VM \u{201c}{name}\u{201d} ended: its window takes no input, and \
         agents may go on.",
        style::ok()
    )
}

/// What `atlas update --vms` brought each VM's Atlas to, a line each.
fn vms_updated(vms: &Value) -> String {
    let lines: Vec<String> = vms
        .as_array()
        .into_iter()
        .flatten()
        .map(vm_updated)
        .collect();
    if lines.is_empty() {
        return format!("{} No VM's Atlas needs an update.", style::ok());
    }
    lines.join("\n")
}

/// What one VM's Atlas came to under `atlas update --vms`, by its state:
/// updated only when it was.
fn vm_updated(vm: &Value) -> String {
    let name = text::printable(vm["desktop"].as_str().unwrap_or("A VM")).into_owned();
    let why = vm["why"]
        .as_str()
        .or_else(|| vm["error"].as_str())
        .or_else(|| vm["next"].as_str())
        .map(|why| text::printable(why).into_owned());
    let (mark, said) = match (vm["ok"] == true, vm["state"].as_str()) {
        (true, Some("updated")) => (style::ok(), format!("{name}'s Atlas is updated.")),
        (true, Some("current")) => (
            style::ok(),
            format!("{name}'s Atlas is already on this Mac's build."),
        ),
        (true, Some("updating" | "staging")) => (
            style::unknown(),
            format!("{name}'s Atlas is being updated."),
        ),
        (true, Some("newer")) => (
            style::warn(),
            format!("{name} runs a newer Atlas than this Mac."),
        ),
        (true, Some("unknown")) => (
            style::warn(),
            format!("Which Atlas {name} runs cannot be told, so it was not updated."),
        ),
        _ => (style::warn(), format!("{name}'s Atlas was not updated.")),
    };
    match why {
        Some(why) if !matches!(vm["state"].as_str(), Some("updated" | "current")) => {
            format!("{mark} {said}\n  {why}")
        }
        _ => format!("{mark} {said}"),
    }
}

pub(super) fn desktop_started(value: &Value) -> String {
    let name = text::printable(value["desktop"].as_str().unwrap_or("the VM")).into_owned();
    if value["started"].is_null() {
        return format!(
            "{} The VM \u{201c}{name}\u{201d} is running already.",
            style::ok()
        );
    }
    let started = format!("{} The VM \u{201c}{name}\u{201d} is started.", style::ok());
    match value["held"].as_str() {
        Some(_) => {
            format!("{started}\n  Agents wait until you resume them from the Atlas menu bar.")
        }
        None => started,
    }
}

pub(super) fn desktop_removed(value: &Value) -> String {
    let name = text::printable(value["removed"]["name"].as_str().unwrap_or("the VM")).into_owned();
    let mut lines = vec![format!(
        "{} The VM \u{201c}{name}\u{201d} is removed from {}",
        style::ok(),
        text::printable(value["settings"].as_str().unwrap_or("the settings"))
    )];
    if let Some(default) = value["default"].as_str() {
        lines.push(format!(
            "  The default desktop is now \u{201c}{}\u{201d}.",
            text::printable(default)
        ));
    }
    let kept: Vec<&str> = strings(&value["kept"]).collect();
    if !kept.is_empty() {
        lines.push(format!("{} Atlas kept:", style::warn()));
        lines.extend(
            kept.iter()
                .map(|path| format!("    {}", text::printable(path))),
        );
        lines.push(format!(
            "  {}",
            text::printable(value["keptWhy"].as_str().unwrap_or_default())
        ));
    }
    let left: Vec<&Value> = items(&value["left"]).collect();
    if !left.is_empty() {
        lines.push(format!("{} Left in the Keychain:", style::warn()));
        lines.extend(left.iter().map(|item| {
            format!(
                "    {} {}",
                text::printable(item["service"].as_str().unwrap_or("?")),
                text::printable(item["account"].as_str().unwrap_or("?"))
            )
        }));
        lines.push(format!(
            "  {}",
            text::printable(value["leftNext"].as_str().unwrap_or_default())
        ));
    }
    lines.join("\n")
}

pub(super) fn desktops(value: &Value) -> String {
    let rows: Vec<Vec<String>> = items(&value["desktops"])
        .map(|desktop| {
            let mut name = text::printable(desktop["name"].as_str().unwrap_or("?")).into_owned();
            if desktop["default"] == true {
                name.push_str(" (default)");
            }
            if desktop["kind"] != "vm" {
                return vec![
                    name,
                    "Second Login".to_owned(),
                    String::new(),
                    String::new(),
                ];
            }
            let state = match desktop["lifecycle"].as_str() {
                Some("adding") => format!("{} being added", style::unknown()),
                Some("removing") => format!("{} being removed", style::unknown()),
                _ if desktop["reach"]["reachable"] == true => format!("{} reachable", style::ok()),
                _ => format!("{} not reachable", style::unknown()),
            };
            let power = desktop["power"]["state"].as_str().unwrap_or("unknown");
            let power = if desktop["power"]["confirmed"] == false && power != "unknown" {
                format!("{power}, last known")
            } else {
                power.to_owned()
            };
            vec![name, "VM".to_owned(), power, state]
        })
        .collect();
    if rows.is_empty() {
        return "No desktops yet. Run atlas init, or atlas desktop add vm.".to_owned();
    }
    table::render(&["NAME", "KIND", "POWER", "STATE"], &rows)
}

pub(super) fn login(value: &Value) -> String {
    if value["available"] == false {
        return format!(
            "{} Open at Login needs Atlas.app in /Applications",
            style::unknown()
        );
    }

    if value["enabled"] == true {
        format!("{} The menu bar opens at login", style::ok())
    } else {
        format!("{} The menu bar does not open at login", style::unknown())
    }
}

pub(super) fn menubar(value: &Value) -> String {
    if value["alreadyRunning"] != true {
        return String::new();
    }

    format!(
        "{} The menu bar is already running. Click Atlas at the top of the screen; quit it from its menu.",
        style::ok()
    )
}

pub(super) fn monitor() -> String {
    format!(
        "{} The viewer is open. Watch the helper there, or take control.",
        style::ok()
    )
}
