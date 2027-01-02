# 208. Judge effects by one table

Date: 2026-12-31

## Status

Accepted

## Context

A gadget's code runs only when the host calls it. The host is the part of
Torchsnap that runs the gadgets. It calls a gadget when the user runs an
action of a result or presses one of the gadget's shortcuts, for example, or
when a timer of the gadget fires. The gadget answers a call with a list of
effects. An effect is something it asks the host to do, such as `dismiss`,
which closes the launcher, or `open-view`, which shows one of its views.

Not every effect makes sense after every call. A timer that fires in the
background must not close the launcher while the user types. So something
has to decide which call may ask for what. When each place in the host that
receives effects has rules of its own, the rules can differ.

## Decision

**One table says which effects a call may ask for.** It is the function
`Effect::allowed_from` in `gadgets/gadget-ui/src/cmd.rs`. It takes the
origin of the call, such as a result action or a timer tick, and says yes or
no for an effect. All code that takes the effects of a call asks this table.
Some of its rules:

- Three effects concern the gadget as a whole: `rerun-query`, which asks for
  a new answer to the current search, and `report-problem` and
  `clear-problem`, which set and remove a note on the gadget's card in
  Settings. `clear-problem` is an effect of its own, as a `report-problem`
  without a text already stands for a problem that the gadget has no words
  for. All three pass from every call but a search. A search answers with
  rows, so none of its effects count.
- The start of the gadget, a timer tick or a changed setting may ask for
  nothing beyond these three. When a tick or a change goes to an open view,
  the view may also close itself or report a failure.
- A view that the user comes back to, or that opens without an action of the
  user, may only report a failure beyond these three.
- In a view, only a call that answers what the user typed or ran may open
  Settings.
- The end of a request that the user's action started may also ask for
  `dismiss` and for `fail`, which reports a failure. That holds for 30
  minutes after the action, and the launcher follows only when the user has
  done nothing else since (ADR 110).

**A shortcut works without the launcher.** A press reaches the gadget as the
event `shortcut(id)`, with the id from its manifest. The gadget may answer
with `open-view`, with `open-settings`, which opens its own section in
Settings, with `fail` and with the three gadget-wide effects. The others
need an open launcher, so the host drops them.

**The SDK asks the same table inside the gadget.** One call can carry
several events, such as a timer tick and the end of a request (ADR 107). The
host gets one list of effects for all of them and can't tell which event an
effect belongs to. Without a check in the gadget, a `dismiss` from the tick
could pass as one from the request and close the launcher. So the SDK checks
after each event. It lets the effects of result actions and shortcuts
through, as the host judges those itself and says which it drops.

The host still checks every call, because it can't trust a gadget.

**An answer that comes too late counts as a background call.** When a user's
action takes so long that the host stops waiting for it, its effects are
judged like those at the end of a request. One warning then names what was
applied and what was dropped.

**An effect the table refuses leaves a warning in the log**, one for each
kind of effect and call, with how many there were. The other effects of the
answer still count. The same holds for an `extension`, the case of the
gadget API that is there for effects of later versions (ADR 32). The host
knows no extension, so it drops every one.

**When a view closes while one of its calls runs, the host drops the effects
of that call.** This includes the three gadget-wide ones. It records a
`fail` among them and drops the others without a record.

## Consequences

- The table drops a new effect from every call until somebody names it
  there.
- The test harness of the SDK asks the table too. A gadget's own test fails
  when the gadget asks for an effect that the host would drop.
- The SDK does not check the calls of a view. So the host judges such a call
  as a whole, also when it carried several events.
