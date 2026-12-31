# 77. Let gadgets open and copy only within 30 seconds of a user action

Date: 2026-12-22

## Status

Accepted

Amends [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

Amended by [97. Ship the app's commands as a gadget that asks for each one](0097-ship-the-app-s-commands-as-a-gadget-that-asks-for-each-one.md): the app's commands, such as quitting, need a recent user action too.

Amended by [99. Ship the system commands as a gadget over a system-actions interface](0099-ship-the-system-commands-as-a-gadget-over-a-system-actions-interface.md): starting an action of the computer, such as a restart, needs a recent user action too.

Amended by [106. List and open applications and settings panes through one interface](0106-list-and-open-applications-and-settings-panes-through-one-interface.md): opening an application or a settings pane needs a recent user action too.

Amended by [120. Let a gadget with a permission of its own learn of every clipboard change](0120-let-a-gadget-with-a-permission-of-its-own-learn-of-every-clipboard-change.md): hearing of a copy and reading it needs no recent user action.

Amended by [123. Run every gadget as a WASM component](0123-run-every-gadget-as-a-wasm-component.md): the rule holds for every gadget, as none is built into the app.

## Context

A gadget with `schemes = ["https"]` under `[permissions.opener]` and a 50 ms
timer could open 20 browser tabs a second, or replace the clipboard 20 times
a second, with nobody pressing a key.

ADR 44 gives a call the stamp of the user interaction it answers. A stamp
lives for 30 minutes, which is meant for `show-message` and `dismiss` only.
In ADR 44 a settings action carries no stamp.

## Decision

`open-url`, `open-path`, `reveal-path` and `clipboard.write` need a user
interaction in the last 30 seconds. The host reads it from the stamp of the
running call. The 30 seconds count from the key press or the click, also for
the result of a request that the action started. Without such a stamp the
call fails with `denied`, the text is `needs a user action`, and the gadget's
console gets a warning.

The rule is for WASM gadgets. Built-in gadgets and the links the user clicks
in a view do not go through it.

The click on an `action` item of a settings page takes a stamp, and the
settings action carries it. The requests the action starts inherit it, as
those of any other action do.

## Consequences

- What has no stamp cannot open or write: a timer, a setting change, the
  start, a plain search, and what follows a sleep or the file dialog.
- A gadget cannot clear a secret it copied after a wait. The rule makes no
  exception for an empty write.
- A result that takes longer than 30 seconds cannot be opened or copied by
  itself. The user needs another action for it.
- A task that a gadget starts for a view's `to_gadget` message has no stamp.
  A task of the view itself has one.
- One interaction allows any number of calls for 30 seconds.
- A gadget that may run `open`, `pbcopy` or Torchsnap's own `--trigger` through
  `command` gets around the rule. The user sees the binaries a gadget may run
  when they install it.
- The fakes of the gadget SDK do not check the rule.
