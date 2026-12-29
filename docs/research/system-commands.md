# System Commands on macOS and Linux

System Commands is the gadget that locks the screen, puts the computer to
sleep, restarts it, shuts it down, logs the user out, switches between dark and
light, empties the trash, starts the screen saver and ejects a disc. It works
on macOS and on Linux, and lists the commands the computer can carry out.

This document says how each command is carried out, why that way was chosen,
and what we tried. Read it before you change a command or add a desktop.

Researched on 2026-12-28, the gadget's state against Torchsnap `627ba23d7`, on
macOS 27.0.1 and on Fedora 45. Statements marked _(unverified)_ were not tried
and have no primary source. _(field report)_ marks a finding of another project
that we did not repeat. Numbers in brackets refer to the sources at the end.

## 1. The gadget

System Commands is a WASM gadget that ships with the app. It knows the entries
and their texts. For most of the work it uses the host's interface
`system-actions`, which lists what this computer offers and starts one action
(ADR 99). Toggle Dark / Light Mode uses the interface `dark-mode`, which reads
the mode and sets it (ADR 103). The app's adapter
(`crates/torchsnap-app/src/adapters/system.rs`) calls one of five platform
services for each command:

| Service | Commands |
|---|---|
| `UserSession` | Lock Screen, Sleep, Restart, Shut Down, Log Out |
| `DarkMode` | Toggle Dark / Light Mode |
| `Trash` | Empty Trash |
| `ScreenSaver` | Start Screen Saver |
| `DiscDrive` | Eject Disc |

Every service has a trait, an implementation for macOS, one for Linux, one that
refuses and a fake for the tests. `Features` has a flag for each command of
`UserSession` and one for each other service, so a desktop can offer Log Out
and no Lock Screen.

## 2. macOS

Each service runs a command line tool and waits for it without a limit.

### Permission to control other apps

Restart, Shut Down, Log Out and the dark mode switch ask the helper app System
Events to act, and Empty Trash asks the Finder. macOS lets an app do that only
after the user has agreed, once for each app it controls [5].

We tried this with Torchsnap 0.18.0 on macOS 27.0.1, after
`tccutil reset AppleEvents app.torchsnap`. macOS asked when the command ran.
After **Don't Allow** the command did nothing until the user turned it on under
**Privacy & Security**, **Automation**. With it on, Toggle Dark / Light Mode
worked. So the `osascript` way needs no entitlement and no usage text of its
own, although Apple's documentation asks an app with the hardened runtime for
`com.apple.security.automation.apple-events` and
`NSAppleEventsUsageDescription` [1][2], and other projects report error -1743
without them _(field report)_ [3][4].

### Command by command

| Command | How |
|---|---|
| Lock Screen | `pmset displaysleepnow` |
| Sleep | `pmset sleepnow` |
| Restart, Shut Down, Log Out | System Events |
| Toggle Dark / Light Mode | System Events |
| Empty Trash | Finder |
| Start Screen Saver | `open -a ScreenSaverEngine` |
| Eject Disc | `drutil eject` |

**Lock Screen** only turns the display off [6]. When the Mac locks after that
depends on the setting "Require password after screen saver begins or display is
turned off" [7]. With a delay of an hour, the Mac stays open for an hour.
`SACLockScreenImmediate` from Apple's private login framework locks at once and
asks for no permission _(field report)_ [8][9]. Hammerspoon uses it and warns
that a macOS update can remove it [10]. We keep `pmset`.

**Sleep** uses `pmset sleepnow`, which puts the system to sleep at once [6] and
needs no consent. It was not tried as a user without admin rights.

**Restart, Shut Down and Log Out** act without macOS asking again
_(field report)_ [12]. An app with unsaved work can stop a restart that the
login window starts [11]. That the same holds for System Events is
_(unverified)_.

**Toggle Dark / Light Mode** has no public function of its own that we could
find. Torchsnap reads the mode from the preference `AppleInterfaceStyle`, which
needs no permission, and asks System Events to set the other one. Switching by
hand probably ends the setting "Auto" _(unverified)_.

**Empty Trash** asks the Finder, which has a setting to warn first [13].
Whether the warning also appears for this command, and what happens with locked
items, is _(unverified)_.

**Eject Disc** opens the tray when no disc is in the drive [14].

## 3. Linux

Linux has no single place for these commands. Some belong to the system, and
systemd's login manager `logind` offers them on every desktop we looked at.
Others belong to the desktop, and each desktop has its own way.

We tried them on the Fedora 45 test machines from `tools/linux-vm`, with GNOME
and KDE Plasma on Wayland, and XFCE, MATE and Cinnamon on X11. The commands ran
as services of the logged-in user, as an app started by the desktop does.

### How each command is carried out

| Command | GNOME | KDE Plasma | XFCE |
|---|---|---|---|
| Lock Screen | logind `LockSession` | logind | `xflock4` |
| Sleep | logind `Suspend` | logind | logind |
| Restart, Shut Down, Log Out | session manager | `org.kde.Shutdown` | session manager |
| Toggle Dark / Light Mode | `color-scheme` setting | the global theme | left out |
| Empty Trash | `gio trash --empty` | `ktrash6 --empty` | `gio trash --empty` |
| Start Screen Saver | `org.gnome.ScreenSaver` | `org.freedesktop.ScreenSaver` | left out |
| Eject Disc | `eject` | `eject` | `eject` |

MATE and Cinnamon descend from GNOME and go the same ways as GNOME, with three
differences:

- **Start Screen Saver** goes to `org.mate.ScreenSaver` or
  `org.cinnamon.ScreenSaver`.
- **Restart** and **Shut Down** call `RequestReboot` and `RequestShutdown` on
  MATE, since its session manager has no `Reboot`.
- **Toggle Dark / Light Mode** is left out.

A desktop without one of these session managers gets what logind and the tools
offer. Restart, Shut Down and Log Out then end the session without a question.

### What we tried

First we made each call by hand, with `busctl` and the tools. Then we ran the
built app in the same machines, typed each command into the launcher and pressed
Return:

- **On every desktop,** the launcher listed the commands named above, and each
  one did what it says. The disc drive was tried with a disc in it.
- **Restart with unsaved text in an editor:** every desktop but XFCE stopped to
  ask. On GNOME we also cancelled the dialogs of Restart and Log Out, and on
  MATE and Cinnamon that of Log Out. The launcher showed no error.
- **Lock Screen on XFCE:** without a screen locker, the launcher said that the
  command failed. We did not try it with one.

XFCE has an app of its own named "Log Out", which opens XFCE's dialog. The App
Launcher lists it, so the launcher shows two rows with that name there.

After the machine slept, the guest did not answer on MATE and Cinnamon, and
booted anew on GNOME. The virtual machine's firmware or graphics are the likely
reason _(unverified)_.

### Restart and Shut Down belong to the desktop

logind restarts the computer at once. We typed text into GNOME's editor without
saving it and called logind's `Reboot`: the machine restarted without a
question, and the text editor had no chance to ask. The same call to GNOME's
session manager opened GNOME's own dialog, which named the editor with its
unsaved document. So the desktop's session manager comes first, and logind only
serves a desktop that has none we know.

KDE Plasma lets the editor ask whether to save, and shows a notification that
names the app that did not close: "Logging out anyway in 2 minutes", with
**Cancel Logout** and **Log Out Anyway**.

XFCE restarted at once. The unsaved text in Mousepad was lost without a
question. The launcher's **Confirm destructive actions** setting is what asks
first there.

MATE restarts at once when nothing is open. With unsaved text in the editor,
the editor asked whether to save, and MATE named it as "still running", with
**Cancel** and **Reboot Anyway**. MATE's `Shutdown` opens a dialog that offers
both restarting and shutting down, so Torchsnap doesn't use it.

Cinnamon always asks first, in a dialog that counts down for 60 seconds.

GNOME's dialog counts down for 60 seconds too. When the user cancels it, the
call fails with "Operation was cancelled", which Torchsnap does not show as an
error. GNOME's `Logout` takes a mode: 0 shows the desktop's dialog, 1 shows
none, and 2 also ignores apps that want to stop it [17].

### Log Out without a session manager we know

logind's `TerminateSession` ends the session of any desktop. It asks the
programs of the session to end, and systemd stops those that are still there
after a time limit, 45 seconds on Fedora 45. We tried it on two desktops that
don't need it: Cinnamon's session was gone within 12 seconds, MATE's after 30.
No app gets to ask about unsaved work.

### Lock Screen can fail in silence

`LockSession` of logind only sends a signal to the session. A desktop that
doesn't listen stays open, and the call still reports success. That happened on
XFCE, where no screen locker was installed. XFCE's own `xflock4` exits with 1
there, so Torchsnap uses it on XFCE and shows that failure.

The id of the session is `auto`. An app that the desktop starts can run outside
the session, and logind then finds the user's session by that name [16]. In a
shell over SSH, `auto` is the SSH session itself, so try the call with
`systemd-run --user`.

### Dark mode

GNOME's own switch writes `prefer-dark` or `default` into the setting
`org.gnome.desktop.interface color-scheme` [18]. The desktop portal, which apps
ask for the current scheme, followed at once. The portal itself can only be
read. The setting also exists on the KDE machine, but writing it changed
nothing there.

KDE Plasma switches between two global themes, one for light and one for dark.
A global theme holds the colours, the icons, the window style and more. Its own
switch reads the keys `LookAndFeelPackage`, `DefaultLightLookAndFeel` and
`DefaultDarkLookAndFeel` of the group `KDE` in `kdeglobals`, then runs
`plasma-apply-lookandfeel -a` with the theme that is not in use [19].
Torchsnap does the same. Both directions worked in 1 to 3 seconds, and
colours, icons and the portal followed.

Torchsnap takes dark mode as on while `LookAndFeelPackage` names that dark
theme. Another dark theme, applied by hand, reads as light.

What follows the theme follows it here too, as with KDE's own switch:

- An icon theme chosen by hand is replaced.
- Without the two keys, the switch takes Breeze and Breeze Dark, so a
  distribution's own theme is not restored.
- The automatic switch by the time of day is turned off, since the tool does
  that unless it gets `--keep-auto`.

We found no way to switch XFCE, MATE or Cinnamon in one step. Their themes for
light and dark are chosen one by one.

### Screen saver

GNOME's screen saver blanks the screen, and locks it when the user turned the
lock on. `org.freedesktop.ScreenSaver.SetActive` refuses on GNOME. KDE Plasma
locks the screen. XFCE had no screen saver service installed.

### Empty Trash

`gio trash --empty` worked on GNOME and XFCE. On KDE Plasma it failed with
"Operation not supported", as the part of GNOME that knows the trash is not
installed there. `ktrash6 --empty` worked.

### Eject Disc

`eject` unmounts a mounted disc first, and opens an empty tray. With a file on
the disc open, it fails with "target is busy". It takes the drive's name, as
without one it looks for `/dev/cdrom`, which the machines did not have.
UDisks2 refuses a mounted disc, so it would need an unmount before.

Torchsnap looks for the drive in `/sys/class/block` when the command runs, so a
drive plugged in later works. Without a drive, the command says so.

### How Torchsnap finds out what a desktop offers

`docs/development.md` asks for a check of what the session offers, not of the
desktop's name. The names on the session bus give that:

- `org.gnome.SessionManager`: Log Out, Restart and Shut Down in GNOME's way.
  Cinnamon and MATE own the same name [20][21]. `org.mate.SettingsDaemon` tells
  MATE from the others.
- `org.gnome.Shell`: the `color-scheme` setting switches the desktop.
- `org.gnome.ScreenSaver`, `org.mate.ScreenSaver` and
  `org.cinnamon.ScreenSaver`: the desktop's screen saver.
- `org.kde.ksmserver`: KDE Plasma runs. `org.kde.Shutdown` itself only starts
  when it is first called.
- `org.xfce.SessionManager`: XFCE runs.

logind has `CanSuspend`, `CanReboot` and `CanPowerOff`. The answers `na` and
`no` mean that a command cannot work. The others can change or ask for a
password, so the command stays listed [15]. `interactive` has to be set, or
logind refuses instead of asking.

## 4. Why the host offers the actions

A gadget can already run commands that its manifest names. That is not enough
here:

- The gadget can't ask what the computer offers, so it would list commands that
  fail.
- `gio` and `gsettings` need the user's home directory, and a gadget's command
  runs with an empty `HOME`.
- `open` is refused, so the screen saver would not start.
- The install review would show command lines instead of "restart the computer".

So the host has an interface for them, as it has one for the app's own commands
(ADR 97). An action can wait for a person, for longer than a call into a gadget
may run, so the gadget starts it and takes the result later (ADR 44).

## 5. Structure

ADR 99 and 103 record the gadget and its two interfaces, and ADR 101 and 102 how
Linux picks the way of each command. `docs/development.md` says under "Linux
desktops" where a new desktop's ways go.

These have to stay the same, or users lose their usage history: the gadget id
`app-torchsnap-system-commands` and the ids of its entries. Two entry ids read
differently from their titles, `shutdown` and `toggle-appearance`.

## Sources

macOS:

- [1] <https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.automation.apple-events>
- [2] <https://developer.apple.com/documentation/bundleresources/information-property-list/nsappleeventsusagedescription>
- [3] <https://github.com/hausfold/pounce/pull/134>
- [4] <https://github.com/anthropics/claude-code/issues/52712>
- [5] `AppleEvents.h` in the macOS SDK, `AEDeterminePermissionToAutomateTarget`
- [6] <https://keith.github.io/xcode-man-pages/pmset.1.html>
- [7] <https://support.apple.com/guide/mac-help/mh11784/mac>
- [8] <https://github.com/mysticcoders/volant/pull/101>
- [9] <https://github.com/carboncmdr/cmux/pull/173>
- [10] <https://github.com/Hammerspoon/hammerspoon/blob/master/extensions/caffeinate/libcaffeinate.m>
- [11] <https://developer.apple.com/library/archive/qa/qa1134/_index.html>
- [12] <https://gist.github.com/atifazad/6afd3cbedb8819dd7ed7be92dec2dc0d>
- [13] Finder's scripting dictionary, `warns before emptying`
- [14] <https://keith.github.io/xcode-man-pages/drutil.1.html>

Linux:

- [15] `man org.freedesktop.login1`
- [16] systemd, `src/login/logind-dbus.c`
- [17] gnome-session, `org.gnome.SessionManager.xml`
- [18] gnome-shell, `js/ui/status/darkMode.js`
- [19] powerdevil, `applets/brightness/plugin/darkmodecontrol.cpp`
- [20] cinnamon-session, `cinnamon-session/main.c`
- [21] mate-session-manager, `mate-session/main.c`
