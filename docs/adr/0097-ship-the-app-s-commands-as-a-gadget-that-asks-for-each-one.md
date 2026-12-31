# 97. Ship the app's commands as a gadget that asks for each one

Date: 2026-12-27

## Status

Accepted

Amends [25. Deliver updates through a signed feed on torchsnap.app, with an own client that installs by the atomic swap on macOS and links the release page on Linux](0025-deliver-updates-through-a-signed-feed-on-torchsnap-app-with-an-own-client-that-installs-by-the-atomic-swap-on-macos-and-links-the-release-page-on-linux.md)

Amends [37. Collect flat log records only while the dev console is enabled](0037-collect-flat-log-records-only-while-the-dev-console-is-enabled.md)

Amends [77. Let gadgets open and copy only within 30 seconds of a user action](0077-let-gadgets-open-and-copy-only-within-30-seconds-of-a-user-action.md)

Amended by [100. Keep the gadget with the app's commands always on](0100-keep-the-gadget-with-the-app-s-commands-always-on.md): the user can't turn the gadget off.

## Context

Torchsnap puts entries of its own into the launcher: Quit Torchsnap,
Settings, Check for Updates and Developer Tools. They came from a gadget
compiled into the app. It answered with a host effect, a type only it built,
which the gadget host turned into a call of the app.

## Decision

The four entries come from a bundled WASM gadget, Torchsnap Commands. It keeps
the id `app-torchsnap-builtin-commands` and the ids of its entries.

The host offers the commands as the import interface `app-commands`, with one
function per command: `quit`, `open-settings`, `check-for-updates` and
`open-developer-tools`. A manifest names each command it may run under
`[permissions] app-commands`, and an unknown name refuses the manifest. The
install review shows one line for each. Every gadget may ask for them.

A call needs its command granted and a user interaction in the last 30
seconds, as ADR 77 has it for opening and copying.

Settings list the gadget with a switch, like every bundled gadget. A
disabled or crashed Torchsnap Commands gadget gets no special case.

The launcher keeps leaving out the Developer Tools entry while the console
is off.

`HostEffect` is gone, and "Commands" is no longer a name reserved for a
native gadget.

## Consequences

- The user can turn the four entries off.
- A third-party gadget can ask to quit the app, open its windows or check for
  updates. The install review names what it asks for.
- While the console is off, the app ignores `open-developer-tools`. ADR 37
  says that of the host effect this call replaces.
- A quit can reach the Torchsnap Commands gadget while its own call still
  runs. The quit turns the gadget off as it does every other, and the caller of the
  entry may be told that the gadget was turned off. The app has closed its
  windows by then.
- ADR 25 describes the Check for Updates entry as `Command::CheckForUpdates`
  with a `HostEffect`. The entry now calls `check-for-updates`, and its texts,
  icon, keywords and action are unchanged.
