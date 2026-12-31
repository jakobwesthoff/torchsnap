# 99. Ship the system commands as a gadget over a system-actions interface

Date: 2026-12-28

## Status

Accepted

Amends [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

Amends [77. Let gadgets open and copy only within 30 seconds of a user action](0077-let-gadgets-open-and-copy-only-within-30-seconds-of-a-user-action.md)

Amended by [101. Offer each system command on Linux where the session has a way for it](0101-offer-each-system-command-on-linux-where-the-session-has-a-way-for-it.md): Linux offers the actions too, each where the session has a way for it.

Amended by [103. Let gadgets read and set dark mode through an interface of its own](0103-let-gadgets-read-and-set-dark-mode-through-an-interface-of-its-own.md): `toggle-dark-mode` is no longer an action of `system-actions`, as dark mode has an interface of its own, which needs no recent user action.

## Context

System Commands puts the actions of the computer into the launcher, such as
Lock Screen, Restart and Empty Trash. It was compiled into the app and ran
them through a port of the built-in gadgets. A WASM gadget could not offer
them: it cannot ask what the computer offers, and the install review would
show command lines where the user needs to read "restart the computer".

An action can wait for a person, for the consent on macOS for example, and a
call into a gadget may run for 120 seconds (ADR 44).

## Decision

The entries come from a bundled WASM gadget, System Commands. It keeps the id
`app-torchsnap-system-commands`, the ids of its entries, their titles, icons,
keywords and destructive marks. Settings list it with a switch, like every
bundled gadget.

The host offers the actions as the import interface `system-actions` with one
enum of the nine actions:

- `available` lists what this computer offers, whether the manifest names it
  or not.
- `start` begins one action and returns a request.
- `take` reads the outcome after the request's `completed` event.

The requests are those of ADR 44, in the same table as HTTP requests and
commands, with their cancel and their stamp. The completion of an action
carries the stamp as that of a network request does, so the gadget can close
the launcher or show a failure once the system answered.

A manifest names each action it may start under `[permissions]
system-actions`, and an unknown name refuses the manifest. The install review
shows one line for each. `start` needs the action granted and a user
interaction in the last 30 seconds, as ADR 77 has it for opening and copying.
An action the computer does not offer is an error.

The platform keeps its five services `UserSession`, `DarkMode`, `Trash`,
`ScreenSaver` and `DiscDrive`. `Features` has one flag for each of the five
session commands.

On macOS, Sleep runs `pmset sleepnow`.

## Consequences

- The user can turn the system commands off.
- A third-party gadget can ask to restart the computer. The install review
  names what it asks for.
- Turning a gadget off drops the wait for a running action, not the action,
  and its outcome is thrown away. Quitting does not wait for an action.
- While an action runs, the same gadget cannot start it again.
- On Linux the computer offers no action, so the gadget has no entries.
- No system command is compiled into the app, and "System Commands" is
  no longer a name reserved for a native gadget.
