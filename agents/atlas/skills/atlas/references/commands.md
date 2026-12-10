# Atlas commands

Generated from `atlas --help`. Every command prints JSON when its output is not a terminal (or with `--json`) and exits non-zero on failure.

## atlas init

```text
Set Atlas up, step by step (safe to run again).

Helper account, first sign-in, permissions, the helper job and input.

Usage: atlas init [OPTIONS]

Options:
  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas doctor

```text
Check that everything is ready, and say what to fix if not

Usage: atlas doctor [OPTIONS]

Options:
      --verbose
          Include every check and the helper's full status (in --json too)

      --login-timing
          Show how long the last login of the past two hours took, step by step

  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas doctor
  atlas doctor --verbose
  atlas doctor --login-timing
```

## atlas agents

```text
Connect Claude Code and Codex, or show which are connected.

Adds a plugin that teaches the agent to use Atlas and guides setup.

Usage: atlas agents [OPTIONS] [COMMAND]

Commands:
  status   Which agents are on this Mac and whether Atlas is connected
  project  Tell a project's agents to test with Atlas: adds a short section to its AGENTS.md, and to a CLAUDE.md it has that does not include AGENTS.md
  forget   Take the Atlas section out of a project's AGENTS.md and CLAUDE.md
  install  Connect Atlas to coding agents (all installed by default)
  remove   Disconnect Atlas from coding agents
  help     Print this message or the help of the given subcommand(s)

Options:
  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas agents
  atlas agents install
  atlas agents project
```

## atlas agents status

```text
Which agents are on this Mac and whether Atlas is connected.

JSON keeps Claude Code (`claude`) and the Claude app (`claude-app`) as separate connection parts. Atlas.app groups them into one Claude row, connected only when every installed part is connected.

Usage: atlas agents status [OPTIONS]

Options:
      --brief
          One plain line for an agent's session start

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas agents project

```text
Tell a project's agents to test with Atlas: adds a short section to its AGENTS.md, and to a CLAUDE.md it has that does not include AGENTS.md

Usage: atlas agents project [OPTIONS] [DIR]

Arguments:
  [DIR]
          The project folder (default: this one)

Options:
  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas agents forget

```text
Take the Atlas section out of a project's AGENTS.md and CLAUDE.md

Usage: atlas agents forget [OPTIONS] [DIR]

Arguments:
  [DIR]
          The project folder (default: this one)

Options:
  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas agents install

```text
Connect Atlas to coding agents (all installed by default).

Use --claude --app together to connect both Claude parts. Select only the parts installed on this Mac. JSON reports each part's result by id.

Usage: atlas agents install [OPTIONS]

Options:
      --claude
          Only Claude Code

      --codex
          Only Codex

      --opencode
          Only opencode

      --pi
          Only Pi

      --cursor
          Only Cursor

      --app
          Only the Claude app

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas agents remove

```text
Disconnect Atlas from coding agents.

Use --claude --app together to disconnect both Claude parts.

Usage: atlas agents remove [OPTIONS]

Options:
      --claude
          Only Claude Code

      --codex
          Only Codex

      --opencode
          Only opencode

      --pi
          Only Pi

      --cursor
          Only Cursor

      --app
          Only the Claude app

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas menubar

```text
Show the helper in the menu bar, to watch it or take control.

The menu bar runs on its own, so the terminal can close. Quit it from its menu; that stops its viewer and releases control.

Usage: atlas menubar [OPTIONS]

Options:
      --port <PORT>
          Local port for the viewer it opens
          
          [default: 8765]

      --render <DIR>
          Instead, draw the panel in light and dark to PNGs in DIR and exit

      --login <on|off|status>
          Instead, turn "Open at Login" on or off, or report it
          
          [possible values: on, off, status]

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas screenshot

```text
Save a screenshot of the helper's screen, an app's windows or a region.

Reports origin and pointsPerPixel: the image's pixel (px, py) is the display point (origin.x + px × pointsPerPixel, origin.y + py × pointsPerPixel). With --app the picture holds the app's windows, its sheets, panels and open menus with a small margin; overlapping lists other apps' windows in front of them (take a full screenshot to see those).

Usage: atlas screenshot [OPTIONS]

Options:
      --app <APP>
          Application name: the one process of that name with a window, or the app in front

      --pid <PID>
          Exact process ID, for apps with several processes

      --region <X,Y,W,H>
          Only this part of the display: X,Y,W,H in display points, widened to whole points. With --app or --pid, it must show one of the app's windows

      --window <N>
          Only window N, by its number from atlas windows (or a listing's windows)

      --max-dimension <MAX_DIMENSION>
          Shrink the longer side to at most this many pixels; 0 keeps the full size. Without it: at most 1456 and one pixel per display point

      --new-file
          Save a new file even when nothing changed since the last screenshot

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas windows

```text
List the helper's windows, front to back.

Every app's windows, floating panels and alerts. --all adds menus, the menu bar, the Dock and other system layers.

Usage: atlas windows [OPTIONS]

Options:
      --app <APP>
          Only windows of this app

      --title <TITLE>
          Only windows whose title contains this

      --all
          Include menus, the menu bar, the Dock and other system layers

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas windows --app TextEdit
```

## atlas elements

```text
List an app's buttons, fields and other elements.

Lists accessibility elements of the app's windows: role, name, value, click point (at) and size, with each window listed once; also the items of a menu the app has open (menu: true, with a check mark as mark) and, while the app is in front, its menu bar titles. more says how many matching elements were left out. look names this listing: atlas click --ref LOOK.INDEX clicks one of its elements, and atlas element acts on one.

Usage: atlas elements [OPTIONS]

Options:
      --app <APP>
          Application name: the one process of that name with a window, or the app in front

      --pid <PID>
          Exact process ID, for apps with several processes

      --role <ROLE>
          Only elements with this accessibility role, for example AXButton

      --name <NAME>
          Only elements with this exact title, label text, description or identifier; repeat it for elements with any of several names

      --window <N>
          Only elements of window N, by its number from atlas windows (or a listing's windows)

      --page
          Only what a web page shows, without the browser's own controls

      --max <MAX>
          Show at most this many elements
          
          [default: 50]

      --values
          Show only each element's role, name, value and state

      --full
          Show every attribute the scan read, as it read it

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas elements --app TextEdit --role AXButton
```

## atlas apps

```text
List the apps open in the helper.

Lists apps with a Dock icon and menu bar apps that are not part of macOS; `more` says how many other processes were left out.

Usage: atlas apps [OPTIONS]

Options:
      --all
          List every process, macOS's own background ones too

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas status

```text
Show the helper: who it is, where it is and what it may do

Usage: atlas status [OPTIONS]

Options:
  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas activity

```text
List what this agent session did in the helper.

Its recent actions, its screenshots, the copies open made that are still there, the environment plans it applied and not yet rolled back, whether an action of its own is unknown, and each task it named with ATLAS_TASK=NAME. Claude Code, Codex, opencode and Pi name their session themselves; elsewhere set ATLAS_SESSION=NAME. Without a session, or with --all, every session's. It only reads: it works while another agent or the person has control, or after a Stop.

Usage: atlas activity [OPTIONS]

Options:
      --all
          Every session's, not only this one's

      --session <KEY>
          Another session's, by the key --all lists

      --limit <N>
          How many recent actions to list: 10 unless given, at most 50
          
          [default: 10]

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas activity
  atlas activity --all
```

## atlas click

```text
Click a point, or exactly one element of an app.

Click at display point X Y (origin + screenshot pixels × pointsPerPixel), on the element --ref LOOK.INDEX names from atlas elements, or on exactly one accessibility element of an app with --app and --name/--role. Named input brings its target forward, then checks the same point before clicking. With X Y, --app or --pid selects the app, and --window selects a particular window. A blocked or unreadable target refuses the click. No app is launched.

Usage: atlas click [OPTIONS] [X] [Y]

Arguments:
  [X]
          Display point X (origin + screenshot pixels × pointsPerPixel)

  [Y]
          Display point Y

Options:
      --app <APP>
          Application name: the one process of that name with a window, or the app in front

      --pid <PID>
          Exact process ID, for apps with several processes

      --window <N>
          Bring window N (from atlas windows) forward and check the point. Nothing is sent if it is still covered or unreadable

      --name <NAME>
          Exact element title, label text, description or identifier

      --role <ROLE>
          Accessibility role, for example AXButton

      --ref <LOOK.INDEX>
          An element from atlas elements, as its look and index: clicks that very element where it is now. One gone or changed is refused; look again

      --button <BUTTON>
          Which mouse button
          
          [default: left]
          [possible values: left, middle, right]

      --count <COUNT>
          Clicks in a row, 1 to 5: 2 for a double click
          
          [default: 1]

      --modifiers <MODIFIERS>
          Comma-separated: cmd, ctrl, alt, shift, fn

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas click --app TextEdit --name Save
  atlas click --app TextEdit --ref 8123abc.12
  atlas click 1200 880
```

## atlas element

```text
Act on an element from atlas elements through Accessibility.

Does ACTION to the element --ref names, found again and proven the same first. No pointer or key event is sent and nothing takes focus, though the app may move focus itself. check, uncheck, expand and collapse send nothing (performed: 0) when it already is so. verification says whether it reads as asked afterwards: matched, mismatch or not-checked (a press is never checked). An element of a web page, an action the element does not support, and a password field's value are refused: click and type in a web page. No app is launched.

Usage: atlas element [OPTIONS] --ref <LOOK.INDEX> <ACTION>

Arguments:
  <ACTION>
          What to do

          Possible values:
          - press:            Press a button, menu item or other control
          - set-value:        Set a field's or slider's value (--value)
          - check:            Leave a checkbox or radio button checked
          - uncheck:          Leave a checkbox unchecked
          - pick:             Select one option of a list, table, tab group or open menu (--option)
          - expand:           Leave an outline row, disclosure or pop-up expanded
          - collapse:         Leave it collapsed
          - scroll-into-view: Scroll its view until it shows the element

Options:
      --ref <LOOK.INDEX>
          The element, from atlas elements, as its look and index

      --value <TEXT>
          The value set-value sets: text, or a number for a slider

      --option <LOOK.INDEX>
          The option pick selects, from the same listing, as LOOK.INDEX

      --app <APP>
          Application name: the one process of that name with a window, or the app in front

      --pid <PID>
          Exact process ID, for apps with several processes

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas element press --ref 8123abc.12
  atlas element set-value --ref 8123abc.4 --value "hello"
  atlas element pick --ref 8123abc.7 --option 8123abc.9
```

## atlas type

```text
Type text.

The text is typed as given: a real newline or tab in it (a line break inside the quotes, or on standard input) arrives as a line break or tab, while the two characters \n are typed as they are. Long text is typed in parts without breaking characters, and Atlas keeps control until the last part, so no other input lands in between. With --app or --pid, bring the app forward; --window selects a particular document and --field establishes its named field where supported. Check focus before every 16 characters. A blocked or unreadable target refuses the text. No app is launched.

Usage: atlas type [OPTIONS] [TEXT]

Arguments:
  [TEXT]
          The text to type

Options:
      --stdin
          Read the text from standard input instead

      --app <APP>
          Application name: the one process of that name with a window, or the app in front

      --pid <PID>
          Exact process ID, for apps with several processes

      --window <N>
          Bring window N (from atlas windows) forward; refuse if a sheet blocks it or its focus cannot be proved

      --field <NAME>
          Establish a named field where supported, as atlas elements --name matches it, then check its focus before sending

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas type "hello"
```

## atlas key

```text
Press keys, for example cmd+s or escape.

Keys are pressed in order: `key cmd+s` or `key escape return`. A key is a letter, digit or punctuation mark, or one of return, tab, space, escape, backspace, forwarddelete, left, right, up, down, home, end, pageup, pagedown and f1 to f12; the plus key is written + on its own or at the end of a chord (cmd++). Named input brings the target forward and checks it before the first key. Later keys only check the app, since a key may move the window or field on purpose. A blocked or unreadable target refuses input. No app is launched.

Usage: atlas key [OPTIONS] <KEYS>...

Arguments:
  <KEYS>...
          Keys or chords such as cmd+s, escape, return, shift+tab

Options:
      --app <APP>
          Application name: the one process of that name with a window, or the app in front

      --pid <PID>
          Exact process ID, for apps with several processes

      --window <N>
          Bring window N (from atlas windows) forward; refuse if a sheet blocks it or its focus cannot be proved

      --field <NAME>
          Establish a named field where supported, as atlas elements --name matches it, then check its focus before sending

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas key cmd+s
  atlas key escape return
```

## atlas move

```text
Move the pointer to a point

Usage: atlas move [OPTIONS] <X> <Y>

Arguments:
  <X>
          Display point X

  <Y>
          Display point Y

Options:
  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas move 640 400
```

## atlas drag

```text
Drag from one point to another.

What is dragged (a window, a slider's knob, a selection) moves by exactly the distance between the points; the button itself is released up to one point past the end, in the direction of travel, never off the display. Drag-and-drop onto a target (selected text, files, list items) does not begin in the helper: macOS starts such a drag only from a real mouse. With --app or --pid, bring the target forward, then check that app at both ends. --window selects the starting window. A blocked or unreadable target refuses the drag; no app is launched.

Usage: atlas drag [OPTIONS] <FROM_X> <FROM_Y> <TO_X> <TO_Y>

Arguments:
  <FROM_X>
          Start point X

  <FROM_Y>
          Start point Y

  <TO_X>
          End point X

  <TO_Y>
          End point Y

Options:
      --button <BUTTON>
          Which mouse button
          
          [default: left]
          [possible values: left, middle, right]

      --app <APP>
          Application name: the one process of that name with a window, or the app in front

      --pid <PID>
          Exact process ID, for apps with several processes

      --window <N>
          Only if window N (from atlas windows) is the top one at the start point. Nothing is sent otherwise

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas drag 100 200 400 200
```

## atlas scroll

```text
Scroll at a point.

Scroll at X Y by lines, as a mouse wheel's notches (about 10 points each, as the app has it); negative values scroll up or left. With --app or --pid, bring the target forward and check the same point; --window selects a particular window. A blocked or unreadable target refuses the scroll. No app is launched.

Usage: atlas scroll [OPTIONS] <X> <Y>

Arguments:
  <X>
          Display point X

  <Y>
          Display point Y

Options:
      --dx <DX>
          Lines to scroll sideways, at most 100; negative scrolls left
          
          [default: 0]

      --dy <DY>
          Lines to scroll, at most 100; negative scrolls up
          
          [default: 0]

      --app <APP>
          Application name: the one process of that name with a window, or the app in front

      --pid <PID>
          Exact process ID, for apps with several processes

      --window <N>
          Bring window N (from atlas windows) forward and check the point. Nothing is sent if it is still covered or unreadable

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas scroll 640 400 --dy 3
```

## atlas input

```text
Send several actions at once (a JSON array, or @path/to/actions.json).

Each action is an object with a "type": move {x, y}; click {x, y, button?, count?, modifiers?}; drag {fromX, fromY, toX, toY, button?}; scroll {x, y, dx?, dy?}; type {text}; key {key}; wait {ms}; and, as atlas element does them, press, check, uncheck, expand, collapse and scroll-into-view {ref}, set-value {ref, value} and pick {ref, option}, first in their batch. Up to 32 actions that finish within two seconds; coordinates are display points, a click is 1 to 5 clicks, a scroll at most 100 lines, text at most 256 characters, a wait at most 250 ms. With --app or --pid, each action is checked before it starts, as type, key, click, scroll and drag check it, and a move at its point. Example: [{"type":"click","x":200,"y":120},{"type":"type","text":"hi"}]

Usage: atlas input [OPTIONS] <ACTIONS>

Arguments:
  <ACTIONS>
          A JSON array of actions, or @path/to/actions.json

Options:
      --app <APP>
          Application name: the one process of that name with a window, or the app in front

      --pid <PID>
          Exact process ID, for apps with several processes

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas input @actions.json
```

## atlas open

```text
Open an app, files or URLs in the helper

Usage: atlas open [OPTIONS] [FILE|URL]...

Arguments:
  [FILE|URL]...
          Files or URLs to open

Options:
      --app <APP>
          The app to open (or to open the targets with)

      --env <NAME=VALUE>
          A variable for the app's environment when it launches (repeat for more)

  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas open --app TextEdit
  atlas open ./build/Debug/MyApp.app --env DEBUG=1
  atlas open --app "Google Chrome" https://example.com
```

## atlas close

```text
Quit an app in the helper and remove the copies `open` made for it.

The app quits at once, without asking to save: save first (key cmd+s). --all quits every app left open, another agent's too: use it only when the person asks. Atlas and macOS's own in /System/Library (Finder among them) stay.

Usage: atlas close [OPTIONS] <--app <APP>|--all>

Options:
      --app <APP>
          The app's name, as `atlas apps` lists it

      --all
          Quit every app left open, another agent's too (not Atlas or macOS's own)

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas close --app TextEdit
```

## atlas cleanup

```text
See what this task left in the helper, and clean it up with --apply.

Lists the copies into the helper this task applied, the apps it installed, the copies it opened and the apps running from them. With --apply it quits those apps, rolls the copies into the helper back newest first, moves the installs aside in the helper (held, and removed after 7 days), removes the copies, and reports what it kept and why. Run it again to finish what is left. Apps opened by name that still run are listed, not quit.

Usage: atlas cleanup [OPTIONS]

Options:
      --apply
          Do it; otherwise only show what would be done

      --session <KEY>
          An ended session's work, by the key atlas activity --all shows

      --task <KEY>
          Only one task, by the key atlas activity shows for it

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas cleanup
  atlas cleanup --apply
  atlas cleanup --session 3f9a1c07b2e4 --apply
```

## atlas wait

```text
Wait for a window to appear (or, with --gone, to close)

Usage: atlas wait [OPTIONS]

Options:
      --app <APP>
          A window of this app, or with --name or --role, an element of it

      --title <TITLE>
          A window whose title contains this

      --gone
          Wait for the window (or element) to close or go instead

      --name <NAME>
          An element with this exact title, label text, description or identifier

      --role <ROLE>
          An element with this accessibility role, for example AXButton

      --state <STATE>
          What the element must be: there (the default), gone, enabled or visible

          Possible values:
          - exists:  At least one element matches
          - gone:    No element matches any more
          - enabled: The one element matching says it is enabled
          - visible: The one element matching is on screen

      --value <TEXT>
          Wait instead for the element to hold exactly this value

      --pid <PID>
          Exact process ID of the app, for apps with several processes

      --timeout <TIMEOUT>
          Seconds, at most 86400 (a day)
          
          [default: 10]

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas wait --app TextEdit
  atlas wait --title Save --gone
```

## atlas run

```text
Run a command in the helper and print its output.

The command starts in the helper's home and finds programs where readiness looks for them: the helper's .local/bin and .cargo/bin, Homebrew, /usr/local/bin and the system folders. It is stopped after --timeout seconds (20 unless given, at most 600). Other agents may act while it runs; recovery, restart and updates answer busy until it ends. Atlas exits 1 when the command's exit code is not 0 or it was stopped, with the reply still ok. For a server or worker that must keep running, use atlas job start.

Usage: atlas run [OPTIONS] -- <COMMAND>...

Arguments:
  <COMMAND>...
          The program and its arguments, after `--`

Options:
      --timeout <SECONDS>
          Seconds before the command is stopped, 1 to 600
          
          [default: 20]

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas run -- /bin/sh -c 'ls "$HOME/atlas-work"'
  atlas run --timeout 300 -- xcodebuild test-without-building -xctestrun Tests.xctestrun
```

## atlas job

```text
Keep a server or worker running in the helper, and stop it.

A job starts in the helper's home like run, in a session and process group of its own, and keeps running after this command returns, for up to --timeout seconds. Atlas also ends it when the person stops agents and when the helper comes on screen. Stopping checks that it is still the same process, then ends its group and says what is left. A process the job starts that calls setsid leaves the job's group and session. Atlas never stops it. If Atlas did not see it before its parent exited, it may also be missing from reports.

Usage: atlas job [OPTIONS] <COMMAND>

Commands:
  start  Start a job and print its id
  list   List this task's jobs; --all lists every job in the helper
  log    Print the end of a job's output
  stop   Stop a job: TERM, then KILL after --grace seconds
  help   Print this message or the help of the given subcommand(s)

Options:
  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas job start --name web -- /usr/bin/python3 -m http.server 8000
  atlas job list
  atlas job log 7c2e91a04b3f
  atlas job stop 7c2e91a04b3f
```

## atlas job start

```text
Start a job and print its id

Usage: atlas job start [OPTIONS] -- <COMMAND>...

Arguments:
  <COMMAND>...
          The program and its arguments, after `--`

Options:
      --name <NAME>
          A short name to know it by; the program's name unless given

      --timeout <SECONDS>
          Seconds before Atlas stops it, 1 to 86400
          
          [default: 3600]

  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas job list

```text
List this task's jobs; --all lists every job in the helper

Usage: atlas job list [OPTIONS]

Options:
      --all
          

  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas job log

```text
Print the end of a job's output

Usage: atlas job log [OPTIONS] <ID>

Arguments:
  <ID>
          

Options:
      --bytes <BYTES>
          Bytes from the end, at most 1048576
          
          [default: 16384]

      --task <KEY>
          Read a job of another task, after that task's session was lost

  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas job stop

```text
Stop a job: TERM, then KILL after --grace seconds

Usage: atlas job stop [OPTIONS] <ID>

Arguments:
  <ID>
          

Options:
      --grace <GRACE>
          Seconds between TERM and KILL, 1 to 60
          
          [default: 5]

      --task <KEY>
          Stop a job of another task, after that task's session was lost

  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas collect

```text
Copy files a task made in the helper into a private folder here.

Each FILE is a regular file owned by the helper, in its home (a path relative to it) or in /tmp, that has not changed for two seconds. The reply gives each copy's path, size and SHA-256. The file in the helper is left as it is.

Usage: atlas collect [OPTIONS] <FILE>...

Arguments:
  <FILE>...
          Files in the helper, at most 16

Options:
      --max-size <SIZE>
          The largest file accepted, such as 200M (64M unless given, at most 1G)
          
          [default: 64M]

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas collect atlas-work/report.pdf
  atlas collect --max-size 200M atlas-work/build.zip
```

## atlas readiness

```text
Check that tools and apps are ready in the helper

Usage: atlas readiness [OPTIONS]

Options:
      --tool <NAME>
          A command-line tool to check (repeat for more)

      --app <NAME>
          An app to check (repeat for more)

  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas readiness --tool git
  atlas readiness --tool git --app Xcode
```

## atlas environment

```text
Copy selected settings and files into the helper.

Preview a one-way copy into the helper. The TOML manifest lists [[files]] tables: source (absolute or relative to the manifest), target (an ASCII path inside the helper's home) and optional executable. Quit apps that write these files before applying. A different file already in the helper, or one changed there after Atlas copied it, is a conflict; a target inside, around or differing only in case from another, or from a file copied earlier, is refused. Rollback undoes it, leaves a file changed in the helper since as it is, and deletes the copies Atlas kept for it. Accounts, sign-ins and running apps' databases are never copied.

Usage: atlas environment [OPTIONS] [MANIFEST]
       atlas environment <COMMAND>

Commands:
  profile   Freeze selected files, exported variables and readiness requirements
  run       Run a command with the selected helper environment and helper tool paths
  apply     Copy a previewed plan into the helper (or finish one that stopped)
  list      List copies into the helper and their state, newest first
  rollback  Show what undoing a copy would do, or undo it with --apply
  discover  Inspect selected tools, apps, variables and reference paths without launching them
  help      Print this message or the help of the given subcommand(s)

Arguments:
  [MANIFEST]
          TOML manifest listing only the files to provision

Options:
      --apply
          Apply the previewed changes; otherwise inspect without changing selected files

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas environment profile

```text
Freeze selected files, exported variables and readiness requirements

Usage: atlas environment profile [OPTIONS] <PROFILE>

Arguments:
  <PROFILE>
          TOML profile (version = 2) of files, tools, applications, environment and references

Options:
      --apply
          Apply it; otherwise only preview

  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas environment run

```text
Run a command with the selected helper environment and helper tool paths.

It is stopped after --timeout seconds (20 unless given, at most 600).

Usage: atlas environment run [OPTIONS] -- <COMMAND>...

Arguments:
  <COMMAND>...
          The program and its arguments, after `--`

Options:
      --timeout <SECONDS>
          Seconds before the command is stopped, 1 to 600
          
          [default: 20]

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas environment apply

```text
Copy a previewed plan into the helper (or finish one that stopped)

Usage: atlas environment apply [OPTIONS] <ID>

Arguments:
  <ID>
          The ID the preview printed

Options:
  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas environment list

```text
List copies into the helper and their state, newest first.

Shows each plan's ID, state and the files it copies, never their contents, and which session made it. Plans rolled back completely are left out unless --all.

Usage: atlas environment list [OPTIONS]

Options:
      --all
          Include plans rolled back completely

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas environment rollback

```text
Show what undoing a copy would do, or undo it with --apply

Usage: atlas environment rollback [OPTIONS] <ID>

Arguments:
  <ID>
          The ID the copy printed

Options:
      --apply
          Undo the copy; otherwise show what undoing it would do

  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas environment discover

```text
Inspect selected tools, apps, variables and reference paths without launching them

Usage: atlas environment discover [OPTIONS]

Options:
      --tool <TOOLS>
          A tool by its bare command name, such as cat

      --app <APPS>
          An app by its name, such as Safari

      --env <ENVIRONMENT>
          Report only whether the named variable is defined, never its value

      --reference <REFERENCES>
          Check existing access without changing permissions

  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas install-app

```text
Install an app into the helper's Applications folder for this task.

Copies an .app from this Mac into ~/Applications in the helper, never over anything already there, registers it so atlas open --app NAME finds it, and records it, so that atlas cleanup --apply moves it aside in the helper once the task is done, unless it changed meanwhile. Settings and data the app writes in the helper stay.

Usage: atlas install-app [OPTIONS] <PATH>

Arguments:
  <PATH>
          The .app to install

Options:
  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas install-app ./build/Release/Probe.app
  atlas open --app Probe
```

## atlas verify-native

```text
Check that native Save and Open dialogs work in the helper.

Exercises real Save/Open dialogs with the AppKit fixture and records the outcome.

Usage: atlas verify-native [OPTIONS]

Options:
      --fixture <FIXTURE>
          The compiled DesktopFixture test app, where the helper can run it
          
          [default: /Users/Shared/AtlasTests/DesktopFixture]

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas switch

```text
Lock the screen so you can switch to the helper.

You log in on the lock screen; Atlas never sees a password.

Usage: atlas switch [OPTIONS] [ACCOUNT]

Arguments:
  [ACCOUNT]
          The account you will choose on the lock screen (the helper by default)

Options:
      --lock
          Just lock the screen

      --list
          List the accounts you can switch to

      --yes
          Lock without asking first

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas monitor

```text
Watch and control the helper in Atlas's viewer or a terminal pane.

The native viewer starts the menu bar when needed. --terminal uses its own uncached viewer and requires a terminal with Kitty graphics. Terminal mode uses installed settings by default, including from a checkout; --config or ATLAS_CONFIG selects another helper explicitly.

Usage: atlas monitor [OPTIONS]

Options:
      --terminal
          Draw the helper inside this terminal using Kitty graphics

      --read-only
          Observe only; never offer keyboard or mouse control

      --max-dimension <PIXELS>
          Override automatic Retina-aware capture sizing (320–4096 pixels)

      --capture-backend <BACKEND>
          Capture with sck (default), one ScreenCaptureKit stream, or cg, a CoreGraphics capture per picture

      --app <APP>
          Show only this app's front window, for example TextEdit. Needs --terminal or --pipe

      --pipe
          Send the --app window's pictures to standard output and read input from standard input, for a program that draws them itself

      --port <PORT>
          Local port for the native viewer
          
          [default: 8765]

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas monitor
  atlas monitor --terminal
  atlas monitor --terminal --read-only
  atlas monitor --port 8800
```

## atlas restart

```text
Restart the helper after something went wrong.

Confirms a new hidden helper before clearing an action of unknown outcome. Defers while another session is active; --allow-disrupt permits interrupting it.

Usage: atlas restart [OPTIONS]

Options:
  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas logout

```text
Log the helper out.

Its apps quit as at any log-out; one asking to save holds it up. --force ends the session anyway. You log in to the helper again to use it.

Usage: atlas logout [OPTIONS]

Options:
      --force
          End the helper's session without asking its apps

      --yes
          Log out without asking first

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas logout
  atlas logout --force
```

## atlas start-input

```text
Start (or reset) the helper's input service

Usage: atlas start-input [OPTIONS]

Options:
  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas update

```text
Update Atlas, checking its signature first.

Verifies the release's checksum, Developer ID signature and version, then moves the helper onto it. Defers while another session or a background job is active; --allow-disrupt permits interrupting it.

Usage: atlas update [OPTIONS]

Options:
      --allow-unnotarized
          Accept a signed release that is not notarized

      --force
          Reinstall even when the release is not newer

      --version <VERSION>
          Install this release tag instead of the latest

      --check
          Only say whether a newer release is out; install nothing

      --retry-vms
          Try again to bring a VM's Atlas to this build when that failed before

      --vms
          Only bring each VM's Atlas to this Mac's build: nothing is checked for or installed on this Mac

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas uninstall

```text
Remove Atlas from this Mac (asks first).

The helper is logged out first. Its account and files stay unless you pass --remove-helper; the app goes to the Trash.

Usage: atlas uninstall [OPTIONS]

Options:
      --keep-config
          Keep configuration, setup records and logs

      --yes
          Do not ask

      --remove-helper
          Also delete the helper account and its files, once it is logged out

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas uninstall
  atlas uninstall --remove-helper
```

## atlas install

```text
Put this build where the helper can run it

Usage: atlas install [OPTIONS]

Options:
  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas setup

```text
Inspect the helper's setup, or finish it (advanced).

Without flags, report the helper account, configuration, endpoints and services without changing anything. --apply finishes or re-checks the first setup atlas init started: Atlas's own signed helper daemon runs as a managed LaunchAgent on a private socket directory, and every step is recorded so an interruption resumes.

Usage: atlas setup [OPTIONS]

Options:
      --helper <HELPER>
          Helper account short name. Defaults to the configured helper

      --apply
          Finish or re-check the first setup in the managed private layout

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas desktop

```text
Add a VM desktop, list every desktop, or start, maintain or remove a VM

Usage: atlas desktop [OPTIONS] <COMMAND>

Commands:
  add       Add a desktop, once you allow it in Atlas.app. Asked again, an add cut short goes on from where it got
  remove    Remove a VM desktop, once you allow it in Atlas.app: the VM, its settings entry and what Atlas kept of it. Asked again, a removal cut short goes on from where it got
  list      Every desktop, by kind: a VM's power, whether Atlas reaches it, and whether it is still being added
  start     Start a VM, as a command that needs it running does: never while it is being removed, handed to a new build or under maintenance, nor while you stopped agents there (start it from Atlas.app then)
  maintain  Open a VM's window for your own maintenance, once you allow it in Atlas.app: it takes your keyboard and mouse, and agents wait until you end it with --end
  help      Print this message or the help of the given subcommand(s)

Options:
  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas desktop list
  atlas desktop add vm --name work
  atlas desktop maintain work
  atlas desktop maintain work --end
  atlas desktop remove work
```

## atlas desktop add

```text
Add a desktop, once you allow it in Atlas.app. Asked again, an add cut short goes on from where it got

Usage: atlas desktop add [OPTIONS] <COMMAND>

Commands:
  vm    A macOS VM on this Mac
  help  Print this message or the help of the given subcommand(s)

Options:
  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas desktop remove

```text
Remove a VM desktop, once you allow it in Atlas.app: the VM, its settings entry and what Atlas kept of it. Asked again, a removal cut short goes on from where it got

Usage: atlas desktop remove [OPTIONS] [NAME]

Arguments:
  [NAME]
          The VM's name, as atlas desktop list shows it

Options:
      --id <ID>
          The VM's identifier instead, as its removal names it

  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas desktop list

```text
Every desktop, by kind: a VM's power, whether Atlas reaches it, and whether it is still being added

Usage: atlas desktop list [OPTIONS]

Options:
  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas desktop start

```text
Start a VM, as a command that needs it running does: never while it is being removed, handed to a new build or under maintenance, nor while you stopped agents there (start it from Atlas.app then)

Usage: atlas desktop start [OPTIONS] <NAME>

Arguments:
  <NAME>
          The VM's name, as atlas desktop list shows it

Options:
  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas desktop maintain

```text
Open a VM's window for your own maintenance, once you allow it in Atlas.app: it takes your keyboard and mouse, and agents wait until you end it with --end

Usage: atlas desktop maintain [OPTIONS] <NAME>

Arguments:
  <NAME>
          The VM's name, as atlas desktop list shows it

Options:
      --end
          End the maintenance: the window takes no input again, and agents may go on

      --restart
          Stop the VM and start it again first, ending any work there

  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas config

```text
Show where Atlas keeps its settings, sockets and screenshots

Usage: atlas config [OPTIONS]

Options:
  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches
```

## atlas sound

```text
Show whether apps in the helper can be heard, or turn their sound off or on.

Atlas keeps apps in the helper silent on your speakers unless you turn their sound on.

Usage: atlas sound [OPTIONS] [STATE]

Arguments:
  [STATE]
          off keeps them silent; on lets them play
          
          [possible values: on, off]

Options:
  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas sound
  atlas sound on
  atlas sound off
```

## atlas agent-guide

```text
Print the guide agents read to use Atlas (all of it by default)

Usage: atlas agent-guide [OPTIONS]

Options:
      --skill
          Print the short version the agent plugins load (SKILL.md), which lists the rest

      --commands
          Print every command and its options (Markdown)

      --errors
          Print what each error code means and what to do (Markdown)

  -h, --help
          Print help

Global options:
      --json
          Print JSON (the default when the output is not a terminal)

      --allow-disrupt
          Permit service restarts while other sessions or background jobs are active. A controller or an unfinished action can still block the restart

      --config <FILE>
          Use another settings file

      --desktop <NAME>
          Use another desktop, by its name in the settings, for this command only. `ATLAS_DESKTOP` names one for every command it reaches

Examples:
  atlas agent-guide
  atlas agent-guide --skill
  atlas agent-guide --errors
```
