# Command-line guide

The `atlas` command checks the helper, observes its desktop and sends actions to apps there. Run it from your own account. This page helps you choose a command and interpret its result; the [generated command reference](../agents/atlas/skills/atlas/references/commands.md) lists every public command's exact options.

## Find a command

`atlas` alone or `atlas --help` shows the command groups. Add `--help` at any level to read its options without performing the operation:

```sh
atlas --help
atlas screenshot --help
atlas agents install --help
atlas environment rollback --help
```

### Get started

| Command   | Use it to                                                                                                                                                                                                                      |
| --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `init`    | Set up the helper interactively. See [Getting started](getting-started.md).                                                                                                                                                    |
| `doctor`  | Check readiness and read the next steps. In JSON mode, a ready helper answers only `ready` and any warnings. `--verbose` includes every check and the full status; `--login-timing` reports the recent login's timing instead. |
| `agents`  | Show or change [agent connections](agents.md).                                                                                                                                                                                 |
| `menubar` | Start the menu bar panel. `--login on`, `--login off` and `--login status` manage Open at Login.                                                                                                                               |

`atlas agents status` reports connections, and `atlas agents status --brief` gives a short session summary. `install` and `remove` accept host selectors. `project DIR` adds project instructions; `forget DIR` removes Atlas's sections. See the [connection guide](agents.md) for the selectors and refresh steps.

`--cursor` selects the local Cursor connection. Its status checks registration files; verify actual loading in a fresh Cursor session. An owned Cursor registration can be removed even if the host has already been uninstalled.

### Look at the helper

| Command      | Use it to                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `screenshot` | Save a PNG and report its path, origin and coordinate scale. `capture` is an alias; `--app` or `--pid` shows one app's windows, `--region X,Y,W,H` one part of the display, and `--max-dimension` limits the longer image edge (0 for the full size). Unless it is given, a picture has at most one pixel per display point and at most 1456 px on its longer side, so a Retina display costs no more than a standard one. When nothing changed since the last screenshot of the same view, the reply says `unchanged: true` and names the earlier file; `--new-file` saves a new one anyway. |
| `windows`    | List windows, optionally filtered by `--app`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `elements`   | Inspect accessibility elements by app, role or name: 50 at most (`--max` changes it). Repeat `--name` for any of several names; `--page` keeps only what a web page shows; `--values` keeps each element's role, name, value and state; `--full` shows every attribute. A `--name` that matches nothing lists the closest names in `candidates`, and with several names `unmatched` says which. `look` names the listing for `click --ref LOOK.INDEX`.                                                                                                                                        |
| `apps`       | List running helper apps and their names: apps with a Dock icon and menu bar apps that are not part of macOS. `--all` adds macOS's own background processes.                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `status`     | Inspect the helper's identity, session and permissions.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `activity`   | List what this agent session did in the helper: recent actions, screenshots, open copies, applied environment plans and unknown outcomes. `--all` lists every session's; `--session KEY` another one's. Claude Code, Codex, opencode and Pi name their session themselves; set `ATLAS_SESSION=NAME` elsewhere. Each task named with `ATLAS_TASK=NAME` is listed with what it left.                                                                                                                                                                                                            |

Use `doctor` to decide whether a task can start. Use the observation commands to decide what to do inside an app. A screenshot's pixels are not necessarily display points: the display point for pixel (px, py) is `origin` + pixel × `pointsPerPixel`, and `origin` is 0,0 for a full screenshot.

Read web pages with `atlas elements --app "Google Chrome" --name LABEL`, or the whole page without the browser's controls with `--page`; use named
clicks and `type --field LABEL`, and screenshots to check visibility. Secure field
values are omitted. Default listings omit empty groups before applying `--max`; only `scanned`
counts them. `--full` and filters keep them. `scanIncomplete` and `scan` report unread content or limits.

### Act in the helper

| Command   | Use it to                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| --------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `click`   | Bring a named element or window forward, check it, then click. With a point, `--app` sends it only into that app, `--window` only into that window. With `--ref LOOK.INDEX` from `elements`, it clicks that very element, or refuses when it is gone or changed.                                                                                                                                                                                                                                                                                   |
| `element` | Act on an element of a listing, `--ref LOOK.INDEX` from `elements`, through Accessibility: `press`, `set-value --value TEXT`, `check`, `uncheck`, `pick --option LOOK.INDEX`, `expand`, `collapse` or `scroll-into-view`. No pointer or key event is sent and nothing takes focus; an element already as asked is left alone. `verification` says whether it reads as asked afterwards: `matched`, `mismatch` or `not-checked`. An unsupported action or a password field's value is refused, never clicked instead.                               |
| `type`    | Type text from an argument or `--stdin`. `--app` sends it only into that app, `--window` selects a document and `--field` establishes a named field where supported.                                                                                                                                                                                                                                                                                                                                                                               |
| `key`     | Press keys or chords such as `cmd+s` or `escape return`. `--app` sends them only into that app; `--window` and `--field` are checked before the first key.                                                                                                                                                                                                                                                                                                                                                                                         |
| `move`    | Move the pointer to a display point.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `drag`    | Drag between two points. Native file and item drag and drop is not supported. `--app` sends it only into that app, `--window` only from that window.                                                                                                                                                                                                                                                                                                                                                                                               |
| `scroll`  | Scroll at a point with `--dx` or `--dy`. `--app` sends it only into that app, `--window` only into that window.                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `input`   | Send a bounded JSON array of actions, directly or from `@actions.json`. `--app` sends them only into that app.                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `open`    | Open an app, file or URL in the helper. `--app` selects an app; `--env NAME=VALUE` passes a launch variable. Atlas requests a separate Chromium window for web pages and reports `window` when it can claim one for this task.                                                                                                                                                                                                                                                                                                                     |
| `close`   | Quit an app by display name, bundle filename (with or without `.app`), bundle ID or the full path it runs from. `--all` quits every app left open, including other agents' apps. An agent session keeps other sessions' copies.                                                                                                                                                                                                                                                                                                                    |
| `cleanup` | See what this task left in the helper; `--apply` quits what runs from its copies and installs, closes verified browser windows still exclusive to this task, rolls its copies into the helper back newest first, moves its installs aside in the helper (held, then removed after 7 days), removes its copies, and reports what it kept; apps opened by name that still run are listed, not quit. `--session KEY` covers an ended session's work, `--task KEY` one task.                                                                           |
| `wait`    | Wait for a matching window to appear or, with `--gone`, disappear.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `run`     | Run a command as the helper and return its output and process result. Add `--exclusive` to make every other action wait until the command ends. For a server or worker that must keep running, use `job start`.                                                                                                                                                                                                                                                                                                                                    |
| `job`     | `job start -- PROGRAM ARGS` starts a server or worker in the helper, in a session and process group of its own, and returns its `id` (`--name`, `--timeout` up to a day, an hour unless given). `job list` shows this task's jobs (`--all` every job), `job log ID` the end of its output (`--task KEY` for another task's job), and `job stop ID` sends TERM, then KILL if necessary after `--grace` seconds to the verified group and reports its process history. The person's Stop, the helper coming on screen and its time limit end it too. |
| `collect` | Copy regular files the helper owns, in its home or `/tmp`, into Atlas's private folder and reply with each copy's path, size and SHA-256. At most 16 files and 1 GiB a call, 64 MiB a file unless `--max-size` allows up to 1G. The files in the helper are left as they are.                                                                                                                                                                                                                                                                      |

If the name matches different running apps, or builds of one app at different paths, `close --app` refuses to quit any of them. The refusal lists their `paths`; pass the one you mean to `--app`. When the app has already quit, the command fails with `input` unless it successfully removes leftover copies. A successful cleanup without a running app reports `closed: false` and lists the removed copies.

Check the screen before acting, and verify the effect afterward. The [daily use guide](using-atlas.md) shows a complete open, inspect, act and close sequence. `close --all` is broader than closing the app you are testing: it includes ordinary app bundles and non-Apple menu bar apps, another agent's too, while leaving Atlas and macOS system apps alone.

`run` takes the program after `--`. The command starts in the helper's home. Quote a shell expression so that the helper's shell, rather than your own shell, expands its variables:

```sh
atlas run -- /bin/sh -c 'ls "$HOME/atlas-work"'
```

This example expects an `atlas-work` folder in the helper. A missing folder is a child-command failure. The default command timeout is 20 seconds; `--timeout` accepts 1 to 600 seconds. An agent keeps the timeout, plus any wait for its turn and about 10 seconds for Atlas to stop the command and send its output, under its host's shell time limit (see [Agent connections](agents.md#several-agents-and-time-limits)). See [Helper files and environment](environment.md) for tool paths and selected variables.

When opening web pages with `--app`, Atlas looks for one new visible window in the same browser process. Chrome, Chrome Canary, Chromium, Brave and Edge support this workflow. For a browser installed by the task, the reply can include both the verified installation `path` and the new `window` number. A path alone does not grant permission to close a window. A browser that restores multiple windows can leave no clear match, and Atlas claims no window while another task's background job may still run. Check the returned `window` number and preview `atlas cleanup` before applying it.

Cleanup presses the window’s own Accessibility close button. It leaves a shared window open. Using viewer control, running a command in another task or opening a link that could reuse the window may mark it as shared. Missing ownership history also protects a window. If a window is minimized, hidden, or its close button cannot be identified, bring it back into view and retry cleanup. Atlas never quits the whole browser to close a claimed window.

When a supported browser runs from a copy or install the task owns, cleanup leaves the browser running to protect other windows. The preview marks the quit step with `"keep": "browser-in-use"`. If a browser reopened after a completed quit, dependent steps show the same reason. Applying cleanup leaves that step and dependent work unfinished. After the browser quits, run `atlas cleanup --apply` again to resume the same receipt.

Named input follows the rules in the [bundled limits reference](../agents/atlas/skills/atlas/references/limits.md).

Within a session, `screenshot`, `elements` and `windows` remember the on-screen windows and their process instances. Untargeted points from a later `click`, `scroll`, `drag` (at its start) or `move` use the window that was on top at that point, through the same window checks. An explicit `--app` or `--window` bypasses this memory; named controls, fields, keys and typing are unchanged. With nothing remembered, or when the point was not on an app window, behavior is unchanged. An identified window that closed, changed owner or cannot be validated as the same process instance refuses input; a changed helper session also refuses. After a window moves, look again. Redrawn content in the same window is not detected. Coordinates remain display points, including for cropped screenshots: convert pixels using `origin` and `pointsPerPixel` above.

A job's `left` list records processes Atlas saw outside the job's group or in it after the leader was gone. Each entry gives the process ID (`pid`), name and, when available, the process group ID (`pgid`) at the time. The same PID can appear in several groups. A recorded process may since have exited. For a job that ended with `leader-gone`, `remaining` counts entries in `left`.

Atlas tracks up to 256 process identities and 512 distinct process and group pairs per job. When the list of pairs is full, Atlas first drops those whose process and group have ended. If a new observation still cannot fit, Atlas keeps supervising the leader. After the job ends, Atlas cannot rule out surviving work on the same boot. Restarting the daemon preserves that uncertainty. A new macOS boot rules out work from the earlier boot.

Atlas verifies the leader before each signal to the job's group. Once the leader is gone, Atlas sends no further signals to that group. An earlier signal may already have reached it. A descendant that calls `setsid` leaves the job's group and session. Atlas can miss it if its parent exits before Atlas observes it.

### Prepare the helper

| Command         | Use it to                                                                                                                                                                                                                              |
| --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `readiness`     | Check selected tools with `--tool` and apps with `--app`. Tool checks execute a `--version` probe; app sign-in and launch are not verified.                                                                                            |
| `environment`   | Preview and apply selected files or an environment profile. `list` shows every copy into the helper and its state, never its contents.                                                                                                 |
| `install-app`   | Install an `.app` into the helper’s `~/Applications` for this task. Atlas never overwrites an existing app. The task’s `open --app NAME` verifies the installed bundle and reports its `path` after confirming the running executable. |
| `verify-native` | Exercise real Save/Open dialogs with the compiled DesktopFixture app and record the result. This performs UI actions.                                                                                                                  |

Installing requires an agent session or `ATLAS_SESSION`. Use the bundle filename with or without `.app`, the bundle name or display name from `Info.plist`, or the bundle ID. If the install changed, moved, or conflicts with a running copy, check `atlas apps --all --json` and `atlas cleanup` before retrying. Atlas can report a failed verification after macOS has accepted the launch.

`cleanup --apply` moves an unchanged install aside for seven days. The `held` path ends in `bundle` so macOS does not rediscover it as an application. To restore it, copy that folder to an unused location in the helper under its original filename including `.app`. Older held copies already have that suffix. Atlas also asks Launch Services to forget the held copy. Registration changes can fail. Only a current task install pins a launch to its verified path.

`environment MANIFEST` previews files. Its public subcommands are `discover`, `profile`, `apply`, `list`, `rollback` and `run`. See the [environment guide](environment.md) before applying or undoing a plan. `verify-native --fixture PATH` is for a prepared native test session; see [Contributing](../CONTRIBUTING.md).

### Take over or recover

| Command       | Use it to                                                                                      |
| ------------- | ---------------------------------------------------------------------------------------------- |
| `switch`      | Show the login window so you can choose another login. `--list` only lists accounts.           |
| `monitor`     | Open Atlas's native viewer, or use `--terminal` for a Kitty graphics terminal pane.            |
| `restart`     | Recover the helper and confirm a new hidden session before clearing an unknown action outcome. |
| `logout`      | Log the helper out. Apps quit and you must log in again before using it.                       |
| `start-input` | Start or reset the helper's input service.                                                     |

Coordinate switching, locking and logging out with the person at the Mac. `logout --force` can discard unsaved work. Do not use recovery to repeat an action whose outcome is unknown. Follow [Troubleshooting](troubleshooting.md).

### Look after Atlas

| Command       | Use it to                                                                                                                                                                                  |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `update`      | Check or install a verified release.                                                                                                                                                       |
| `uninstall`   | Remove Atlas, with separate choices for keeping configuration or deleting the helper account.                                                                                              |
| `install`     | Put the current executable where the helper can run it. This is not the public download installer.                                                                                         |
| `setup`       | Inspect setup, or finish or re-check the first setup `init` started. This is an advanced repair command.                                                                                   |
| `config`      | Show the selected settings and resolved paths.                                                                                                                                             |
| `sound`       | Show whether apps in the helper can be heard; `on` lets them play, `off` keeps them silent.                                                                                                |
| `agent-guide` | Print the Markdown guide supplied to agents. `--skill` prints the short version the agent plugins load, `--commands` every command and its options, `--errors` what each error code means. |

See [Maintenance](maintenance.md) before updating, removing or repairing Atlas. See [Configuration](configuration.md) for settings selection and storage paths.

## Global options and output

`--config FILE` selects a settings file and takes precedence over `ATLAS_CONFIG`. `--json` requests JSON output. Both are global options, so you can put them before or after a subcommand, but before the `--` that begins a child command's arguments.

`--allow-disrupt` permits service replacement while other sessions or background
jobs are active. It applies to updates, restarts and setup repairs; it preserves
controller exclusion and pending-outcome checks. Without it, another session's
Atlas use within two minutes, a holder, a waiter, a running command or a
background job defers replacement. The caller's own recent activity is excluded.
`update --force` only permits reinstalling a release that is not newer. See
[Maintenance](maintenance.md) for examples.

Ordinary command results are readable text in a terminal and JSON when redirected or piped. `ATLAS_JSON` can override that default; explicit `--json` wins. Help, version and `atlas agents status --brief` output are text, and `atlas agent-guide` prints Markdown. Interactive setup and commands that open a UI are not a stream of JSON results.

In JSON mode, each result is one line of JSON. A returned action result goes to stdout, including a result with `ok: false`. Command, configuration and connection errors go to stderr. On failure, read both streams. Do not assume an empty stdout means nothing happened. Every failure carries `next`, one sentence on what to do about it, and `busy` carries `holder`: `person` or `agent`. Commands that change the helper first wait up to 30 seconds for another Atlas command, in the order they began (`--wait SECONDS` or `ATLAS_WAIT`, up to 600, 0 for none), and `busy` then carries `waited`, the seconds waited. They never wait while the person has control or has stopped agents. `busy` names the agent session that has control in `heldBy`, `focus-changed` the session that last used the app in front in `lastUsedBy`, and the `uncertain` refusal says in `yours` whether the unknown action was this session's.

The process exits with status 0 for success, 1 for a failed result or execution error, and 2 for invalid command syntax. A command that changes the helper and is stopped by SIGTERM, SIGHUP or SIGINT exits with 128 plus the signal's number (143, 129 or 130), even when it printed its own result, and a failure it prints has the code `interrupted`. Two useful exceptions to treating `ok` as success are:

- `doctor` can return `ok: true` with `ready: false`, and exits 1.
- `run` can return `ok: true` because the child ran, but exits 1 if `exitCode` is nonzero or `timedOut` is true. Inspect those fields and the child's output.

For a script, capture both channels without retrying automatically. This read-only example keeps the doctor's output for inspection:

```sh
atlas_check_dir=$(mktemp -d)
if atlas doctor --json >"$atlas_check_dir/stdout.json" 2>"$atlas_check_dir/stderr.txt"; then
  cat "$atlas_check_dir/stdout.json"
else
  atlas_exit=$?
  cat "$atlas_check_dir/stdout.json" "$atlas_check_dir/stderr.txt" >&2
  printf 'Atlas exited with status %s\n' "$atlas_exit" >&2
fi
printf 'Check output: %s\n' "$atlas_check_dir"
```

Inspect the result before deciding what to do next. An `uncertain: true` error means the action may have happened. Preserve its evidence, observe if possible and follow the [recovery steps](troubleshooting.md#an-actions-outcome-is-unknown).
