# 167. Leave the global shortcuts on Linux to the desktop

Date: 2026-12-22

## Status

Accepted

## Context

A global shortcut is a key combination that works no matter which app the
user is in. Torchsnap has one that opens the launcher, and a gadget can have
one too, such as the clipboard history. On macOS the user records the keys
in the settings, and Torchsnap registers them with the system.

On Linux no single way to register a shortcut works everywhere. The crate
that does it on macOS, `global-hotkey`, knows only X11 there, the older
window system. On a desktop that uses Wayland, the newer one, such a
shortcut may not work. GNOME, for example, does not pass the keys on while
the user is in an app that runs on Wayland itself. Wayland desktops can
offer an interface of their own for this, the `GlobalShortcuts` portal, but
not all of them do.

The user can set up a shortcut in the desktop itself, though, and have it
run a command.

## Decision

Torchsnap registers no global shortcut on Linux. The user sets up a shortcut
in the desktop that runs `torchsnap`. While Torchsnap is running, this
second start only tells it to show or hide the launcher. The shortcut of a
gadget works the same way, with the option `--trigger`. ADR 154 says what
each command does.

Where the user records the keys on macOS, the settings and the welcome
window explain this on Linux. The page of a gadget shows the whole command
for its shortcut.

The code asks the field `global_shortcut` of `Features` whether Torchsnap
registers shortcuts, and not which system it runs on. Using the portal
where a desktop has it is a todo,
`01KPV9HWX9RS2HRDBJCVH1YPWP-register-the-global-shortcut-on-wayland-through-the-globalshortcuts.md`.

## Consequences

- After the installation on Linux, no key opens the launcher until the user
  has set one up in the desktop.
- Torchsnap does not know which keys the user has chosen, so the settings
  can't show them.
- Each press starts a program. With the AppImage this takes longer than with
  the tarball, as each start mounts the AppImage again.
