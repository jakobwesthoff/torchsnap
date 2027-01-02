# 179. Let gadgets read and set dark mode through an interface of its own

Date: 2026-12-29

## Status

Accepted

## Context

A computer can show its apps in light or in dark colours. A gadget may want
to work with that, for example to turn dark mode on in the evening.

Gadgets start actions of the computer, such as a restart, through the
interface `system-actions` (ADR 177). Dark mode does not fit in there for
two reasons. An action takes no value and returns none, so a gadget could
only toggle dark mode. It could neither read whether it is on nor ask for
one of the two. And an action needs a user action in the last 30 seconds
(ADR 169), so a gadget could not switch by the time of day.

## Decision

Dark mode has an interface of its own, `dark-mode`. A gadget can read
whether dark mode is on, and turn it on or off.

- `get` answers at once. It answers nothing where Torchsnap knows no dark
  mode on this computer or can't read it.
- `start-set` turns dark mode on or off. The system may ask the user for
  consent first, so the change is a request like an action of the computer:
  the gadget gets an event when it is done and reads the outcome with
  `take-set`.

There is no function to toggle. The gadget SDK, the library that gadgets
are written with, offers `toggle`, which reads the mode and sets the other
one.

One key in the gadget's manifest, `dark-mode = true` under `[permissions]`,
grants both reading and setting. The user sees it as one line in the
install review.

A change needs no user action before it. This is an exception to the rule
of ADR 169, and it is what lets a gadget switch by the time of day.

## Consequences

- A gadget with the permission can change the look of the computer while
  nobody uses it. The install review says that the gadget may change dark
  mode.
- While a change runs, the same gadget can't start another one.
- When the user turns the gadget off, only the wait for the outcome ends.
  A change that has started goes on.
