# Troubleshooting

Start with the exact error and `atlas doctor --json`. Read `ready`, `nextSteps` and any warnings before choosing a fix. This page groups common symptoms by task; the [bundled error-code reference](../agents/atlas/skills/atlas/references/troubleshooting.md) remains the complete list of codes.

If an operation reports `uncertain: true`, go directly to [unknown outcomes](#an-actions-outcome-is-unknown). It may have changed something even though no successful reply arrived.

## The command is missing or uses the wrong settings

If your shell says `atlas` is not found, check that Atlas.app is installed and that `~/.local/bin` is on `PATH`. Follow the [PATH instructions](getting-started.md#install).

If Atlas says it is not set up, inspect `atlas config` and any `--config` argument or `ATLAS_CONFIG` value you selected. An installed app uses `~/.config/atlas.toml`, while a development executable may use a checkout-local file. See [Configuration](configuration.md).

For `config-invalid`, read the filename and parse error. Repair that file rather than creating a second configuration with a guessed helper UID. Unknown TOML keys can cause a refusal.

## The helper is logged out or on screen

After a Mac restart, the helper needs one login before it can run tasks. Log in to that account, then switch back to your own account without logging the helper out. Run `atlas doctor --json` again. Do not rerun `atlas init` merely because the helper is logged out.

If the helper is currently on screen, return to your own account. Atlas refuses automated input while the helper is the foreground login. If a command was interrupted by the switch, inspect its effects before continuing.

A `not-ready` message during switching can mean an old login has not closed or another login is still starting. Read the message and let that transition finish. For a deleted account whose login remains open, Atlas's **Settings > Desktops**, with Second Login selected, offers the supported close step with your approval. Do not retry account switching in a loop.

## macOS names another account at your screen

The menu bar panel warns when macOS thinks another account is at your screen. A service in your login may keep restarting and slowly slow the Mac. Choose **Lock Screen**, then **Switch User**, and log back in as yourself. **OK** hides the note for this app session, until Atlas sees macOS name your account again.

## Screen Recording or Accessibility is denied

Open Atlas in the helper account and follow its instructions for **System Settings > Privacy & Security**. Allow Screen Recording for pictures and Accessibility for input, then switch back to your own account and check readiness.

The person must grant these permissions. Do not edit the privacy database or replace the signed helper with an unsigned build. Run Atlas commands from your own shell, not through `atlas run` inside the helper.

## A shell or connection is blocked

`blocked` often means an agent's sandbox cannot connect to a local socket or write Atlas's own files. The helper itself may be ready. Compare the command from your normal terminal, using the same configuration. If that works, use the host's supported approval or permission controls for the Atlas command and the exact paths it needs. Do not rerun setup or relax Atlas's session checks.

For `transport`, check whether the helper is logged in and read `doctor`. If the error explicitly marks the outcome uncertain, use recovery below. For an ordinary read that failed without uncertainty, one retry is reasonable; repeated failure needs diagnosis, not an input retry loop.

## Another controller has control, or agents are stopped

`busy` means another controller holds the helper, and `holder` says who: `person` when the person has control in a viewer, `agent` when another Atlas command, usually another agent's, is running, or a command an agent started with `run` is still running. Other agents may act while such a command runs; recovery, restart, log-out and updates answer `busy` until it ends. A suspended `atlas run` (Control-Z or `SIGSTOP`) keeps its command running and blocks recovery until it is resumed or killed. When `busy` carries `waited`, the agent's command already waited that long, up to 30 seconds by default; try again later, or pass a longer `--wait` (`--wait 0` answers at once). `busy` with `running: "command"` and no `waited` comes at once: 8 commands agents started already run, or recovery met one that runs, and a longer `--wait` does not change that. If the person selected **Take Control**, they must use **Give Back** or **Control-Shift-Esc** before agents can take over. While the person signs the helper in to an account, every look at its screen (screenshots, elements, windows, waits and the live picture) answers `busy` with `holder` `person` too, until they choose **Done** or **Cancel**.

`focus-changed` and `collect` carry a `reason`, and a refused cleanup step says why it was blocked. The [bundled error-code reference](../agents/atlas/skills/atlas/references/troubleshooting.md) gives each value and its next step.

`job` means a background job was refused or is still stopping; `reason` says why. `other-task` names the task whose job it is: stop it with `--task KEY` only to clean up after that task's session was lost. After `unobserved` for one job, Atlas could not read that job's processes and sent it nothing; try again. A stop of every job that answers `unobserved` with `uncertain: true` is different: Atlas could not read every job record, so the jobs it could read may already be stopping, and others may still run. `atlas job list --all` refuses until the records can be read again. After `identity` or `other-account`, nothing was signalled: the process is no longer the one Atlas started, or part of it runs as another account. Tell the person, and never end it another way. `still-stopping` means Atlas keeps stopping it; `atlas job list` shows when it has ended. A job whose first process is gone ends `leader-gone`: Atlas signals nothing of it and lists what still runs in `left`, in the job's group or out of it. A process a job starts that calls `setsid` leaves its group and its session, so Atlas never stops it and may not list it. When the person's Stop, a log-out or an uninstall says some jobs could not be stopped, their processes no longer matched them, could not be seen, or their records could not be read, and nothing was signalled to those jobs; `atlas job list --all` shows them. When it says Atlas could not confirm that every background job was stopped, the jobs it knew may already be stopping and others may still run.

`stopped` means the person stopped agents. Their Stop also ends background jobs. Ask them what they want next; only they resume agent work. Pausing the picture is different: the helper continues working while its displayed image is paused. See [Using Atlas](using-atlas.md#take-control-or-stop-agents).

## An agent waits for you, or is told no

When the helper is signed in to an account Atlas lists, Atlas asks you before an agent sends anything there: a message, a post, a merge, a payment or a deletion. Looking, clicking around and typing drafts never ask; Atlas asks at the step that sends, where it lands then. Until you answer, the agent gets `waiting-for-person` and does other work. When that step was the first of its command, nothing was sent, and the agent runs the same command again. When earlier steps already ran, the agent is told what ran and, once you allow the step, sends only the rest: Just This Once then covers that one step, once, for two minutes, and nothing is sent twice. If Atlas had to stop partway through typing, the agent is told to look at the field first. Answer in the Atlas menu bar or the viewer. When you say no, or the account is Look Only, the agent gets `denied`, and that step isn't sent. Change an account's level in **Settings › Accounts**.

## Several agents at once

Several agents can use one helper. Their input and other changes take turns, one at a time; programs agents start with `atlas run` (up to 8) keep running beside them. Between one agent's commands another may bring its own window forward, so agents pass `--app NAME` to `type`, `key`, `scroll`, `drag` and coordinate `click`: Atlas then sends nothing and answers `focus-changed` when another app would get the input. `--app` checks the app, not the window; in an app two agents share, `--window NUMBER` checks the window too. Agents close only what they opened. Subagents share their parent's session, so each one beside its siblings runs every command, cleanup included, with its own `ATLAS_TASK=NAME`.

An unknown outcome blocks every agent until it is recovered. Only an agent that owns every unknown action, or you, should run `atlas restart`. The `uncertain` refusal says so with `yours: true`, and names the other sessions in `causedBy`; an agent never restarts over `yours: false` or a step that says to wait.

## An agent's host stopped an Atlas command

Agent hosts stop shell commands that run past their time limit (see [Agent connections](agents.md#several-agents-and-time-limits)). When Atlas is stopped with TERM, HUP or INT, it lets the step under way finish for up to 3 seconds and exits with 128 plus the signal's number. Acknowledgement received during that grace counts. A failure it prints then has the code `interrupted`; a command that finished in time prints its ordinary successful result with that same nonzero exit status. Confirmed partial typing also has a known outcome. What finished stands, so read the result rather than the exit status alone, and do not repeat it. A step still unacknowledged then, such as a long `run`, stays unknown and needs `atlas restart`. A forced kill gives Atlas no chance to settle a change still under way, but even KILL need not leave an unknown action if the change finished before later observation or output. Pi kills at once at its limit, and Codex kills a command still running when its turn ends. Claude Code instead moves a command to the background at its limit, where it keeps running. A missing reply gives no permission to retry: inspect the helper and follow the [unknown-outcome recovery guidance](#an-actions-outcome-is-unknown), without deleting pending files or repeating a possibly completed change. Unknown input blocks every agent. The agent whose command was stopped runs `atlas doctor` and restarts only when its step says every unknown action is its own: a stopped command may have been only waiting.

## An action's outcome is unknown

An uncertain result means the action may or may not have happened. Do not repeat it or remove its pending-action files. Until it is recovered, `doctor` reports `ready: false`, with a last step that says to run `atlas restart` when the action was the asking session's own, or to wait or tell the person when it may be another's.

1. Stop sending changes. Keep the error and command that produced it.
2. If the helper can answer, take a screenshot and inspect it. If it is logged out or needs a person to approve a permission, complete that prerequisite first.
3. Follow the supported recovery instruction, normally `atlas restart`. It confirms a new hidden helper before clearing the pending outcome. If recovery fails, read `doctor` and resolve the reported cause.
4. Inspect the app or files again and decide what remains to do. A cleared recovery state does not prove the earlier action had no effect.

For a partial environment transaction, keep its plan ID and follow the [environment guide](environment.md#conflicts-and-interrupted-work). For an interrupted logout, do not assume the session is still logged in: the logout may finish after the reply is lost.

## Doctor says macOS names another account as the one at your screen

This happens after the helper was logged in through Screen Sharing instead of at the screen. macOS then treats the helper as the account at your screen, and a macOS service in your own login restarts over and over, which slowly slows your Mac. Logging the helper out does not change it back. Lock your screen, choose Switch User and log back in as yourself. From then on, log the helper in at the screen with `atlas switch`.

## A VM desktop is not ready

Run `atlas desktop list` and `atlas --desktop NAME status` for the VM, replacing `NAME` with its name. [Desktops](desktops.md) covers adding and using a VM.

- **A VM can't be made.** "A VM needs macOS 27 or later on this Mac", "A VM needs a Mac with Apple silicon" and "This Mac needs 70 GB free to make a VM" are checked before anything is downloaded or changed. Free the space and run the add again. "This Mac already runs 2 macOS VMs, as many as it may" counts other apps' VMs too: stop one first.
- **"Atlas cannot reach NAME now: …"** Atlas's connection to the VM is not running or not answering yet; the rest says why. Run `atlas desktop list` to see it.
- **"NAME is a VM desktop: this works only with Second Login."** The command is Second Login's alone. Run it with `--desktop` and your Second Login's name, or do without it on the VM.
- **"NAME is still being added."** The add is under way or was cut short. Run `atlas desktop add vm` again to go on; `status` says what the VM waits for, such as a permission in its window.
- **The window was closed, or Atlas is not allowed yet.** Run the add again: it opens the VM's window again. Allow Screen & System Audio Recording and Accessibility for Atlas there, as macOS asks.
- **"Setup is done. Resume agents from the Atlas menu bar to let them use the VM."** The add did not let agents go on itself, as you stopped them or the VM's Atlas waits for your Resume. Choose **Resume** in Atlas.app while it shows the VM: pick the VM at the foot of the main window's sidebar, or beside **⋯** in the menu bar panel, first.
- **"Atlas has not heard yet whether the VM let agents go on."** Run the add again: it asks the VM what came of it, and goes on.
- **`stopped` on a VM.** You stopped agents, an update stopped them, or the VM's Atlas waits for your Resume. Only you resume them, in Atlas.app.
- **Agents wait during maintenance.** While `atlas desktop maintain` keeps the VM open for you, agents can't use it. End it with `atlas desktop maintain NAME --end`.
- **"NAME's live picture shows only in the Atlas app."** and **"Only the Atlas app can do this on NAME."** A VM's live picture and control are Atlas.app's alone. Watch it there, or read-only with `atlas --desktop NAME monitor --terminal`.
- **"Atlas shows OTHER now. Only the person switches it to NAME, in the Atlas app."** `atlas monitor` opens only the desktop Atlas.app shows. Pick NAME at the foot of the main window's sidebar, or beside **⋯** in the menu bar panel, then run it again.
- **"Install Google Chrome or Firefox in NAME to sign it in to a site"** A sign-in on a VM needs one of those browsers in the VM.
- **"Copying your sign-ins works only with Second Login."** A VM never takes copies of your sign-ins.

## A native dialog does not respond, or a browser is blank

Native Save and Open panels can be inert without authenticated Screen Sharing. Compact `doctor` warns even when `ready` is true; `capabilities.nativeDialogs` in `doctor --verbose` reports a dated check, not the current connection. A definitely disabled named control returns `code: input`, `uncertain: false`, and sends no input. Cancel Save/Open with Escape and create files through `atlas run` or open them directly with `atlas open --app TextEdit PATH`. Use a fresh filename in the helper's writable home, outside Desktop/Documents/Downloads and the read-only `/Users/Shared/Atlas/Open`. Cmd+S can save an existing writable file in place; verify bytes with `run`. Raw coordinate clicks and Return can still report success while a panel ignores them: do not retry an inert confirmation or wait indefinitely. A file workaround does not qualify the panel flow.

Use Google Chrome or Firefox for a web app in the hidden helper. Safari and other WebKit views can remain blank without Screen Sharing. Treat a blank page as untested and do not retry it. Pass `--app` when opening a URL so the default browser does not decide the result. `capabilities.webContent` in `doctor --verbose` is static guidance, not proof that the page loaded. See [practical limits](using-atlas.md#settings-and-practical-limits).

If a named click fails, run `atlas elements --app NAME` and check its role and label. A hidden or ambiguous element is refused. When a name matches nothing or several elements, the error's `candidates` lists up to five with their role, name and click point. When the scan was incomplete, its `scan` says why. `withheld` among its reasons means the app handed back itself instead of its windows, as macOS apps do while the Mac's screen is locked: the list then holds only the menu bar, so ask the person to unlock the Mac. Use fresh screenshot coordinates only after inspecting the target.

## The picture is stale or a viewer pane fails

Check whether the picture is paused before treating a still image as a failure. Switch it to **Live** and read the status. A `stale-frame` result means the capture belongs to an older display state; take a new screenshot before sending coordinates.

If the native viewer works but an embedded card fails, check the host and connection route in [Agent connections](agents.md). A card saying the view is unavailable can be a host capability or routing issue. It does not by itself mean Screen Recording is denied. A still screenshot also does not establish that the live view works.

Cursor's embedded view establishes private authority before enabling person-operated controls because the tested IDE exposes app-only control schemas to its agent. Use **Controls** to expand its inline card. If the view says its authority expired or is unavailable, reload the view; Atlas will not silently reauthorize a stale card. Close unused cards if the connection has reached its view limit. Unconfirmed cleanup remains retained for recovery. The Agent CLI offers observations and uses the native viewing route. Person-operated embedded control qualification is still in progress.

For Activity or Screenshots errors, keep the pane's exact message. Check the corresponding observation where available, such as `atlas activity`, and compare the native viewer with the embedded card. Avoid reinstalling the helper merely because one host cannot load a pane.

If `monitor` reports `port-in-use`, choose a free local port with `atlas monitor --port PORT`, replacing `PORT` with that number. Do not stop an unrelated process just to free the default port.

## The agent cannot find Atlas

Run `atlas agents status` and confirm the intended host is connected. Refresh it using the host-specific steps in [Agent connections](agents.md), then start a new task. Claude Desktop must restart to read changed MCP settings. An old task can retain its earlier tools.

For Cursor, Configured means the registration is intact, not that the running window loaded it. Reload the window and check Customize for Atlas. Local plugin imports may be disabled by enterprise policy, or a marketplace installation named `atlas` may take precedence. A local registration does not connect tools running in a remote VM. Keep Cursor's normal trust and tool approvals in place; approve the specific Atlas operation through those controls.

If a Cursor connection was interrupted, status reports that fact without repairing files. Run `atlas agents install --cursor` or `atlas agents remove --cursor` to recover. If it reports personal or changed files, inspect them and move the conflicting plugin aside yourself before reconnecting. Atlas preserves those files and does not silently replace a personal plugin.

Tool availability and helper readiness are separate. Check both before changing the connection. Do not overwrite a conflicting plugin entry without understanding which installation owns it.

## Update or uninstall did not finish

For an update, keep its failure message and check whether the failure was downloading, verifying or moving the helper to the new app. A failed handover has a resumable update record: fix the named cause and follow the instruction to run `atlas update` again. Do not bypass signature checks.

For uninstall, read what was removed and what stayed. Atlas stops before deleting a helper account it cannot identify or confirm as logged out. Settings that cannot be loaded can leave the helper job in place. Agent-host disconnection can also fail independently and appear in warnings.

If a removal step has an unknown outcome, do not repeat it blindly. Preserve the report and check whether Atlas.app and the command still exist and whether the helper is still logged in. Use the unknown-outcome steps above when the remaining installation can recover. If it cannot, keep the evidence and report the exact failed step rather than clearing files manually. See [Maintenance](maintenance.md) for retention and reinstall choices.

When reporting a problem, include the Atlas version, command or pane, exact error and relevant readiness result. Remove private paths, account details and application content before sharing logs or screenshots. Report security issues through the [security policy](../SECURITY.md).
