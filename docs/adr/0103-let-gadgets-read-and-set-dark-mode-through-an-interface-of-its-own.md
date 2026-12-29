# 103. Let gadgets read and set dark mode through an interface of its own

Date: 2026-12-29

## Status

Accepted

Amends [99. Ship the system commands as a gadget over a system-actions interface](0099-ship-the-system-commands-as-a-gadget-over-a-system-actions-interface.md)

## Context

A gadget could switch the computer between dark and light mode with the
action `toggle-dark-mode` of `system-actions` (ADR 99). It could not read
which of the two is on, and it could not ask for one of them. An action of
`system-actions` also needs a user interaction in the last 30 seconds, so a
gadget could not switch by the time of day.

## Decision

Dark mode gets the import interface `dark-mode`:

- `get` answers whether dark mode is on, or nothing where the computer has no
  dark mode we know or where it cannot be read.
- `start-set` turns it on or off and returns a request.
- `take-set` reads the outcome after the request's `completed` event.

One key in the manifest, `[permissions] dark-mode = true`, grants all of it,
and the install review shows one line for it. The SDK adds `toggle`, which
reads the mode and sets the other one.

`start-set` needs no user interaction. This is an exception to the rule that
ADR 99 sets for the actions of `system-actions`: a gadget with the permission
may set dark mode at any time.

`toggle-dark-mode` is no longer an action of `system-actions`. System Commands
uses the new interface for **Toggle Dark / Light Mode**.

## Consequences

- A gadget can switch dark mode by the time of day.
- A gadget with the permission can change the look of the computer while
  nobody uses it. The install review names the permission.
- While a change runs, the same gadget cannot start another one.
- Turning a gadget off drops the wait for a running change, not the change.
