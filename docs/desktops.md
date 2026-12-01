# Desktops

Atlas runs agents' apps on a desktop of its own, so you keep using yours. A desktop is one of two kinds:

| Desktop      | What it is                                                                                                                                                    | Kind in the settings |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------- |
| Second Login | A hidden second macOS account on this Mac, called the helper. Setup in Atlas.app makes it. See [Getting started](getting-started.md).                         | `user`               |
| VM           | A macOS virtual machine on this Mac, with its own disk, account and screen. It shares nothing with your Mac but the `localhost` servers Atlas passes into it. | `vm`                 |

You can have one Second Login and several VMs. Agents use the same commands on both. A VM keeps agents further from your Mac: nothing of your account is there unless an agent copies it in. Second Login shares your Mac's network and speakers, and can be given copies of your sign-ins.

## Choose a desktop

Every command uses one desktop. Without a choice, it uses the settings' default. To choose another:

- `--desktop NAME` for one command, for example `atlas --desktop work screenshot`;
- `ATLAS_DESKTOP=NAME` for every command it reaches, such as an agent host started with it.

`atlas desktop list` shows each desktop, its kind and which is the default. With more than one desktop, every reply names the desktop it is for in a `desktop` field, and agents are told to act only on the one their reply names.

The settings list desktops under `[[desktops]]`, with a `default`:

```toml
default = "second-login"

[[desktops]]
name = "second-login"
kind = "user"
helper_uid = 502
socket_path = "/Users/helper/.atlas/helper/502.sock"
identity_probe = "/Users/Shared/Atlas/atlas"
input_socket = "/Users/helper/.atlas/input/input.sock"

[[desktops]]
name = "work"
kind = "vm"
id = "0123456789abcdef01234567"
```

`atlas desktop add vm` writes a VM's entry, with the identifier Atlas VM gave it. Change `default` to make another desktop the default. Settings that name one helper at the top, as setup writes them, are one Second Login called `second-login`. [Configuration](configuration.md#desktops) has the rules.

Atlas.app shows one desktop at a time, the default until you pick another. With more than one set up, click the row at the foot of the main window's sidebar, or the desktop's name beside **⋯** in the menu bar panel, and pick one: each is listed with its state. The live picture, **Take Control**, **Resume** and **Sign In to a Site…** are for the desktop shown. The sidebar lists the sessions working on every desktop; one on another desktop says which, as "On Second Login · Typing in Notes", and choosing it shows its Activity while the desktop shown stays. **Stop** stops agents on every desktop, and the menu bar shows the most urgent state of them all. Picking a desktop changes only what Atlas.app shows, never the default or the desktop an agent's command acts on.

## What a VM needs

- macOS 27 or later on this Mac, and Apple silicon.
- 70 GB free on the disk of your home folder, or 40 GB when Atlas has already downloaded macOS.
- A download of macOS from Apple, about 26 GB, the first time. Atlas keeps it for the next VM.

Each VM has 4 processors, 8 GB of memory while it runs, one 1920 × 1200 display and a 128 GB disk that uses only what the VM fills: about 28 GB once macOS is installed.

macOS runs at most two macOS VMs at once on one Mac, counting other apps' VMs. Atlas does not make or start a third one; stop a VM first.

macOS's licence allows macOS VMs for developing and testing software. A VM desktop is for that.

## Add a VM

From your own account, run:

```sh
atlas desktop add vm --name work
```

Without `--name`, the VM is called `vm`, then `vm-2` and so on. Adding takes a while:

1. Atlas.app asks you to allow it. The request says which app asked and that Atlas downloads macOS from Apple, makes a VM and opens its window once. Allow it only if you asked for this.
2. Atlas VM checks this Mac, downloads macOS, installs it and starts the VM, then puts Atlas in it. `atlas desktop list --json` shows the progress.
3. The VM's window opens on your screen, with a guide beside the VM. In the VM, System Settings opens at each page by itself: turn on Atlas for **Screen & System Audio Recording**, then **Accessibility**. Atlas in the VM restarts once after the first, and the guide says so. If macOS asks for an administrator, click the Name field in the VM, then **Fill In** in the guide: Atlas VM types the name and password into the VM for you, and never presses Return. Only your press types it. **Show the password** shows them to type yourself, without spaces; they are shown nowhere else. `atlas --desktop work status` says what it waits for.
4. macOS asks once more in the VM, whether Atlas may record the screen without asking each time: click **Allow**. The guide says so while macOS asks, hides Fill In meanwhile, and the window stays open until you answered. If you click **Open System Settings** instead, nothing was allowed and macOS asks again a moment later; after that second time the setup goes on, and macOS asks again later, when an agent first takes a screenshot.
5. Then Atlas in the VM asks System Settings and the prompts macOS left open to quit, so the VM's desktop is empty; one that stays is yours to close. The window stops taking your keyboard and mouse, and the add lets agents go on in the VM itself, under the same approval: "Setup is done. Agents can use the VM now."

If you stopped agents meanwhile, or the VM's Atlas waits for your Resume for another reason, the add says instead: "Setup is done. Resume agents from the Atlas menu bar to let them use the VM." Then choose **Resume** in the Atlas menu bar. `atlas desktop list --json` says where the setup stands in `setup`: `waiting` for the permissions (and `waiting` names them), `resuming`, then `done`. While it waits, `allowed` says which of the two permissions are on, and `allowed.asking` is true while macOS asks once more.

If the add is cut short, run the same command again: it goes on from where it got, and a cut download resumes. If you close the VM's window before both permissions are allowed, the add stops; run it again to open the window again. If the window goes behind other windows, the add says so; **Show the VM's Window** brings it forward, and so does running the add again. The add waits for the permissions, and for your answer to what macOS asks, for about half an hour, then stops with the window open.

Atlas.app's Resume is for the desktop it shows. When the new VM isn't the default, make it the default to resume it, then change the default back if you like. Agents that name no desktop use the default too.

## Agents wait for your Resume

Agents never use a VM until it is resumed there. A new VM is resumed by its add once you allowed both permissions, unless you stopped agents; a VM waits again whenever its Atlas needs your Resume, for example after its Screen Recording changed. Until then, agents get `stopped` and wait. **Stop** in Atlas.app stops agents on every desktop; **Resume** lets them go on, on the desktop Atlas.app shows. Only you resume agents.

A VM that stopped loses its connection to this Mac, and its Atlas then holds agents. When Atlas itself starts the VM, its session keeper lets agents go on again, but only when nothing else holds them: no Stop of yours or of an update, no maintenance, no action whose outcome is unknown, and no work an agent left running there. Otherwise agents wait: the start says so, and the Atlas menu bar says why and offers **Resume**. When agents still wait a moment later, a notification naming the VM tells you, with **Resume**; it goes away once they no longer wait, and its Resume acts only while they still wait for that same reason. An update of Atlas in a VM holds agents the same way, and says so.

## Watch and control a VM

A VM's live picture and control are for Atlas.app alone. With the VM as the shown desktop, Atlas.app's viewer shows it live, and **Take Control** gives you its keyboard and mouse, even while agents are stopped. Take Control is refused while an agent's command runs there. Other programs, agents among them, cannot read a VM's live picture or take control of it. Agents still take their own screenshots. `atlas --desktop work monitor --terminal` shows a VM in a terminal pane, without control, and stops when the VM's screen is not for agents to see, such as during maintenance.

## A VM's display stays awake

A VM's display never sleeps: a display asleep would give agents black pictures. Atlas sets a new VM never to sleep its display, itself or its disks, and its screen saver never to start by itself. A VM made before Atlas did so gets the same once its Atlas is updated: the screen saver setting as Atlas in it restarts, the sleep settings when the VM next starts. Atlas in the VM also keeps the display awake while it runs, whatever the VM's settings say, and wakes it before a picture. If the display still doesn't wake, a screenshot fails and says so, never a black picture: open the VM's window with `atlas desktop maintain work` and click in it.

If macOS asks something in a VM later, in an alert over its screen, `atlas --desktop work doctor` says so. Open the VM's window with `atlas desktop maintain work` and answer it yourself; agents never answer it for you.

## Sign in on a VM

**Settings › Accounts › Sign In to a Site…** works on a VM as on Second Login. The VM needs Google Chrome or Firefox. Atlas gives you control, opens the site in the VM's browser and hides the VM's screen from agents until you choose **Done** or **Cancel** and your keyboard and mouse are let go there. The account is listed with the VM it was signed in on: the same site on Second Login and on a VM are two accounts.

**Copy sign-ins into the helper** in **Settings › Privacy › Sign-Ins** works only with Second Login. Copies into a VM never take browser profiles, keychains, app sign-ins, keys or tokens, whatever you chose there.

## Maintenance

To use the VM yourself, for example to install a macOS update or an app, open it for maintenance:

```sh
atlas desktop maintain work
```

Atlas.app asks you to allow it. Agents' work there stops, and the VM's window, named after the VM, opens in front on your screen and takes your keyboard and mouse. Closing the window does not end maintenance. If you closed it, or it is behind other windows, Settings and `atlas desktop list` say so: click **Show Window** in Settings to bring it back without allowing it again. Only you can: `atlas desktop maintain work` run again only says where the window is. When you are done, end it:

```sh
atlas desktop maintain work --end
```

The window then takes no input, and agents may go on. Maintenance is refused while agents' work runs in the VM; `--restart` stops the VM and starts it again first, ending that work. `atlas desktop list --json` says the VM's macOS version and whether a newer one is out, under `macos`.

`atlas desktop start work`, or **Start** in Settings or the Atlas menu bar, starts a stopped VM. While you stopped agents there, only **Start** in Atlas.app starts it, and agents stay stopped until you resume them; `atlas desktop start` and commands that need the VM never start it then. A VM also starts by itself when a command needs it, a screenshot or a look at its windows included. While a VM is stopped and cannot be started, commands say `work is stopped.` and how to start it. If the VM's session keeper is slow to answer a Start, Atlas waits about ten seconds for it and looks once more; it says the keeper "is not running" only when nothing answers at all, and "is not answering yet" when it is there but slow.

The Atlas menu bar says when a VM is stopped, with **Start** (and, when you stopped agents there, "Start it, then Resume"), and when it is open for maintenance, with **Show Window** and **End Maintenance**; it also says when the window is closed or behind other windows.

## Atlas in the VM

`atlas update` brings Atlas in each VM to the same version as on your Mac. It stops agents on each VM it updates, and they stay stopped until you resume them. While agents' work runs on a VM, the update is refused unless you add `--allow-disrupt`. An update is refused while a VM is open for maintenance: end it first. If a VM's update failed, `atlas update --retry-vms` tries it again. A VM whose Atlas can't be updated from this Mac says so in `atlas --desktop work status`: remove it and add it again.

A VM that is stopped when you update, or whose session keeper is not running then, cannot say which Atlas it runs. `atlas update` says its update is owed, and its keeper updates it the next time the VM starts, stopping agents there for it as any update does.

**Update** beside **Atlas in the VM** in **Settings › Desktops** does the same for VMs alone, as `atlas update --vms` does: it brings Atlas in each VM to this Mac's version and installs nothing on your Mac. While the VM is open for maintenance, it says to end maintenance first, and while agents work in a VM it waits until they finish. A VM open for maintenance is left out of `atlas update --vms`, and the others are still updated; the command then fails, naming each VM whose Atlas was not updated and why. While Atlas in a VM is being updated, agents there wait until it is done, and no Resume is offered until then.

## Servers on `localhost`

Servers you run on this Mac's `localhost` (`127.0.0.1` and `::1`) in your own account can be reached at the same ports on the VM's `localhost`, so an app in the VM can use your development server. Atlas passes up to 32 ports, lowest first, and only connections to the very program that listens there. Atlas's own and macOS's own servers are never passed. A port the VM uses itself is listed as in use in `atlas --desktop work status`. Maintenance closes them until it ends.

## What a VM doesn't have

- **No App Store sign-in.** macOS doesn't allow it in a VM, so apps that need it won't run there.
- **No sound.** A VM has no sound device, so its apps make no sound, and `atlas sound` says so.
- **No log-out.** `atlas logout` is for Second Login; a VM keeps its own login.

## Remove a VM

```sh
atlas desktop remove work
```

Atlas.app asks you to allow it. Atlas stops the VM and deletes it, its settings entry and what Atlas kept of it. When it was the default, the default moves to Second Login, or to the first desktop left. The last desktop in the settings can't be removed this way. A file Atlas finds there that was not the VM's own is kept and listed, never deleted; so is a Keychain item Atlas could not delete without asking. If the removal is cut short, run it again. The macOS download stays for the next VM.

`atlas uninstall` removes every VM first, once you allow it in Atlas.app. See [Maintenance](maintenance.md#uninstall).
