# 23. Let the host own a gadget's enable state and show a failed start

Date: 2026-04-05

## Status

Accepted

## Context

Every gadget has a switch in Settings that turns it on and off. Something
has to remember what the user chose, and start and stop the gadget to
match.

A gadget could do this by itself, with a flag, a settings key and a thread
that watches the key. Every gadget would then carry the same code, and each
would behave a little differently. One of them might start only once, so
that turning it on again needs a restart of Torchsnap.

A start can also fail, for example because the gadget's database can't be
opened. The user has turned the gadget on, but it does not run. Without a
word about it, the gadget would only be missing from every search.

## Decision

**The host owns the switch.** The host is the part of Torchsnap that runs
the gadgets. It stores the switch as the setting `enabled.<id>` and calls
the gadget's `enable()` and `disable()` to match it, as often as the switch
changes. The setting lies outside `gadgets.<id>.`, the only settings a
gadget can read (ADR 29). So a gadget can neither read its switch nor
change it.

**The setting is the user's choice, and whether the gadget runs is a
separate fact.** The host keeps the second one in memory. A start and a stop
go by it: a gadget that already runs is not started again, and only a gadget
that runs is stopped. The host also never does both at once. A change that
arrives during a start waits until the start has ended.

**A failed start is shown and not stored.** When `enable()` fails, the
switch stays on. The host stops asking the gadget and releases its
shortcuts. The launcher shows a notice, and Settings show the box "`<name>`
failed to start: `<reason>`" under the switch and on the gadget's page.

The reason is one line where there is one written for the user: the gadget's
own message, or what the host says about a gadget that can't be compiled.
When the gadget's code crashed during the start, it is the root cause alone,
as the full error has a stack trace of several lines. An error without such
a line is shown with all its causes. The log has the full error in every
case.

**The box has a Retry button.** It starts the gadget the same way as the
switch does, and only while the switch is on. The box reads "Retrying
`<name>`..." meanwhile. Turning the gadget off removes the box.

## Consequences

- A gadget's `enable()` and `disable()` have to work many times while
  Torchsnap runs.
- The switch can be on while the gadget does not run. Code that needs to
  know whether a gadget runs must not read the setting. The status record
  says what is wrong with a gadget (ADR 173).
- A failed start is tried again at the next start of Torchsnap, as the
  setting is still on.
- Apart from the user, only the start of Torchsnap writes `enabled.<id>`.
  It turns on a gadget that has no stored value yet, and one the user can't
  turn off (ADR 176).
