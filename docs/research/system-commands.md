# System Commands on macOS and Linux

System Commands is the gadget that locks the screen, puts the computer to
sleep, restarts it, shuts it down, logs the user out, switches between dark and
light, empties the trash, starts the screen saver and ejects a disc. It is
compiled into the app and has entries on macOS only.

This document collects what we need to know to turn it into a WASM gadget and
to bring it to Linux: how it works today, which ways macOS and the Linux
desktops offer for each command, and what we tried. It ends with a proposal
for the structure. Nothing in the proposal is decided.

Researched on 2026-12-28 against Torchsnap `627ba23d7`. Statements marked
_(unverified)_ were not tried and have no primary source. _(field report)_
marks a finding of another project that we did not repeat. Numbers in brackets
refer to the sources at the end.

## 1. The gadget today

The gadget knows the entries and their texts. For the work it calls a port with
two functions, `available` and `run`. The app's adapter
(`crates/torchsnap-app/src/adapters/system.rs`) maps each action to one of five
platform services, and only this gadget uses them:

| Service | Commands |
|---|---|
| `UserSession` | Lock Screen, Sleep, Restart, Shut Down, Log Out |
| `DarkMode` | Toggle Dark / Light Mode |
| `Trash` | Empty Trash |
| `ScreenSaver` | Start Screen Saver |
| `DiscDrive` | Eject Disc |

On macOS each service runs a command line tool and waits for it without a
limit. On Linux all five answer "unsupported", so the gadget lists nothing.

Every service has a trait, an implementation for macOS, one that refuses, a
fake for the tests and a flag in `Features`. A flag speaks for a whole service.
That doesn't fit Linux, where a desktop can offer Log Out and no Lock Screen.

## 2. macOS

### Permission to control other apps

Sleep, Restart, Shut Down, Log Out and the dark mode switch ask the helper app
System Events to act, and Empty Trash asks the Finder. macOS lets an app do
that only after the user has agreed, once for each app it controls [5].

Apple's documentation says that an app with the hardened runtime needs the
entitlement `com.apple.security.automation.apple-events` for it, and
`NSAppleEventsUsageDescription` for the text of the question [1][2]. Our
release build uses the hardened runtime and has neither. Other projects report
that such requests then fail with error -1743 and no question appears
_(field report)_ [3][4].

The dark mode switch works in the installed 0.18.0 on a Mac with macOS 27.0.1.
We don't know whether that Mac had given its consent to an earlier version, so
a Mac that never ran Torchsnap can still behave differently. To find out, reset
the consent with `tccutil reset AppleEvents app.torchsnap` and run the command
again.

### Command by command

| Command | Today | Finding |
|---|---|---|
| Lock Screen | `pmset displaysleepnow` | Change |
| Sleep | System Events | Change to `pmset sleepnow` |
| Restart, Shut Down, Log Out | System Events | Keep |
| Toggle Dark / Light Mode | System Events | Keep |
| Empty Trash | Finder | Keep |
| Start Screen Saver | `open -a ScreenSaverEngine` | Keep |
| Eject Disc | `drutil eject` | Keep, correct a comment |

**Lock Screen** only turns the display off [6]. When the Mac locks after that
depends on the setting "Require password after screen saver begins or display is
turned off" [7]. With a delay of an hour, the Mac stays open for an hour.
`SACLockScreenImmediate` from Apple's private login framework locks at once and
asks for no permission _(field report)_ [8][9]. Hammerspoon uses it and warns
that a macOS update can remove it [10]. We found no public way that locks at
once without a new permission, so we suggest this function, with `pmset` as the
way out when it is missing.

**Sleep** can use `pmset sleepnow`, which puts the system to sleep at once [6]
and needs no consent. It is to be tried as a user without admin rights.

**Restart, Shut Down and Log Out** act without macOS asking again
_(field report)_ [12]. An app with unsaved work can stop a restart that the
login window starts [11]. That the same holds for System Events is
_(unverified)_.

**Toggle Dark / Light Mode** has no public function of its own that we could
find. Switching by hand probably ends the setting "Auto" _(unverified)_.

**Empty Trash** asks the Finder, which has a setting to warn first [13].
Whether the warning also appears for this command, and what happens with locked
items, is _(unverified)_.

**Eject Disc** opens the tray when no disc is in the drive [14]. The comment in
`disc_drive.rs` says it fails.

### To try on a Mac

1. Reset the consent, then run Toggle Dark / Light Mode and Empty Trash.
2. Leave the question for consent open for more than two minutes, then refuse.
3. Lock with a password delay of some minutes, with today's way and with
   `SACLockScreenImmediate`.
4. `pmset sleepnow` as a user without admin rights.
5. Restart with an unsaved document in TextEdit.
6. Empty Trash with the Finder's warning on, with a locked item and with an
   empty trash.
7. The dark mode switch while the appearance is set to Auto.
8. Eject Disc without a drive.

## 3. Linux

Linux has no single place for these commands. Some belong to the system, and
systemd's login manager `logind` offers them on every desktop we looked at.
Others belong to the desktop, and each desktop has its own way.

We tried them on the Fedora 45 test machines from `tools/linux-vm`, with GNOME
and KDE Plasma on Wayland and XFCE on X11. The commands ran as services of the
logged-in user, as an app started by the desktop does.

### What we found

| Command | GNOME | KDE Plasma | XFCE |
|---|---|---|---|
| Lock Screen | logind | logind | reports success, nothing locks |
| Sleep | logind | logind | logind |
| Restart, Shut Down | session manager | `org.kde.Shutdown` | session manager |
| Log Out | session manager | `org.kde.Shutdown` | session manager |
| Toggle Dark / Light Mode | `color-scheme` setting | `plasma-apply-colorscheme` | no way found |
| Empty Trash | `gio trash --empty` | `ktrash6 --empty` | `gio trash --empty` |

What the machines did, and what we only read:

- **Tried:** Lock Screen, Log Out and Empty Trash on all three, the dark mode
  switch on GNOME and KDE Plasma, Restart on GNOME.
- **Only asked for:** Sleep. logind answers that it is allowed, but the
  machines were never put to sleep.
- **Only read:** Restart and Shut Down on KDE Plasma and XFCE, and Shut Down on
  GNOME. The functions exist on the machines or in the sources.

We did not look at starting a screen saver or ejecting a disc on Linux.

### Restart and Shut Down belong to the desktop

logind restarts the computer at once. We typed text into GNOME's editor without
saving it and called logind's `Reboot`: the machine restarted without a
question, and the text editor had no chance to ask. The same call to GNOME's
session manager opened GNOME's own dialog, which named the editor with its
unsaved document.

So the desktop's session manager comes first. logind is only for a desktop
that has none we know.

### Lock Screen can fail in silence

`LockSession` of logind only sends a signal to the session. A desktop that
doesn't listen stays open, and the call still reports success. That happened on
XFCE, where no screen locker was installed. XFCE's own `xflock4` is on the
machine but was not tried without a locker.

The id of the session is `auto`. An app that the desktop starts can run outside
the session, and logind then finds the user's session by that name [16].

### Dark mode

GNOME's own switch writes `prefer-dark` or `default` into the setting
`org.gnome.desktop.interface color-scheme` [18]. The desktop portal, which apps
ask for the current scheme, followed at once.

The setting also exists on the KDE machine, but writing it changed nothing
there. `plasma-apply-colorscheme BreezeDark` did, and so did
`plasma-apply-lookandfeel`, which changes more than the colours. The user's own
colour scheme would be lost on the way back, so KDE Plasma needs a decision
about which scheme to return to.

The portal itself can only be read, not written.

### Empty Trash

`gio trash --empty` worked on GNOME and XFCE. On KDE Plasma it failed with
"Operation not supported", as the part of GNOME that knows the trash is not
installed there. `ktrash6 --empty` worked.

### How to find out what a desktop offers

`docs/development.md` asks for a check of what the session offers, not of the
desktop's name. The names on the session bus give that:

- `org.gnome.SessionManager`: Log Out, Restart and Shut Down in GNOME's way.
  Cinnamon and MATE own the same name [19][20], and we have not tried either.
  MATE has no `Reboot` there.
- `org.gnome.Shell`: the `color-scheme` setting switches the desktop.
- `org.kde.Shutdown`: Log Out, Restart and Shut Down on KDE Plasma.
- `org.xfce.SessionManager`: the same on XFCE.

logind has `CanSuspend`, `CanReboot` and `CanPowerOff`. The answers `na` and
`no` mean that a command cannot work. The others can change or ask for a
password, so the command stays listed [15]. `interactive` has to be set, or
logind refuses instead of asking.

GNOME's `Logout` takes a mode. Mode 0 shows the desktop's dialog, mode 1 shows
none, and mode 2 also ignores apps that want to stop it [17].

## 4. As a WASM gadget

A gadget can already run commands that its manifest names. That is not enough
here:

- The gadget can't ask what the computer offers, so it would list commands that
  fail.
- `gio` and `gsettings` need the user's home directory, and a gadget's command
  runs with an empty `HOME`.
- `open` is refused, so the screen saver would not start.
- The install review would show command lines instead of "restart the computer".

So the gadget needs an interface of the host, as Torchsnap Commands has for the
app's own commands (ADR 97).

An action can wait for a person: for a password, for the consent on macOS or
for the desktop's dialog. A call into a gadget may run for 120 seconds, and the
host turns the gadget off after that. The interface therefore has to let the
gadget start an action and take the result later, as `http` and `command` do
(ADR 44), or stop waiting well before the limit.

## 5. Proposal

This is where the discussion starts.

**The interface** has `available`, which lists what this computer offers, and a
request that starts one action. Each action is a permission of its own in the
manifest and one line in the install review.

**The platform** gets one service `SystemActions` with `available` and `run`
instead of the five services and their flags. macOS is one file. Linux is split
by the way a command goes, not by desktop: the session manager, logind, the
colour scheme and the trash. Each part says at the start whether its way
exists. A new desktop adds a part and changes none of the others.

**The order** would be:

1. Move the gadget to WASM with today's commands on macOS.
2. Add Linux with GNOME's ways and logind.
3. Add KDE Plasma and XFCE.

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
- [19] cinnamon-session, `cinnamon-session/main.c`
- [20] mate-session-manager, `mate-session/main.c`
