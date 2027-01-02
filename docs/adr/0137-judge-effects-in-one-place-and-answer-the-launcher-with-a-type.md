# 137. Judge effects in one place and answer the launcher with a type

Date: 2026-12-31

## Status

Accepted

Amends [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

Amended by [143. End every call the user starts in one place and call its failure fail](0143-end-every-call-the-user-starts-in-one-place-and-call-its-failure-fail.md): a failure is the `Err` and no longer a case of `ActionAnswer`, a shortcut honours `fail`, and the host judges settings actions too.

Amended by [144. Part the effects of a call without a result type and ask the launcher with requests](0144-part-the-effects-of-a-call-without-a-result-type-and-ask-the-launcher-with-requests.md): a call's effects are parted into allowed and dropped ones without a result type, and what a background call asks of the launcher is a type too.

## Context

A gadget answers its calls with effects, such as `dismiss` or `open-view`.
Which of them mean something depends on the call they answer. One table
says so, `Effect::allowed_from`, but the host also had copies of it written
by hand. It handed the effects of a result action to the launcher as a
list, and the launcher had rules of its own for reading it.

## Decision

The host judges the effects of every call by the table. For a result action
it answers the launcher with one `ActionAnswer`: keep open, dismiss, open a
view, or show a message as the action's failure. A view wins over a dismiss
and over a message, and a dismiss wins over a message.

The SDK keeps asking the same table on the guest side for the gadget's
own calls, such as a timer tick or a setting change. It judges per event,
as the host gets one list per call and can't tell the events apart. Without
the guest's judgement a `dismiss` from a timer tick could close the
launcher when the tick shares a call with the answer to a user's action,
and an `open-view` from a task could be judged as the action's. The host
judges again, per call, because it can't trust a guest.

The host alone judges result actions, shortcuts and the calls of a view.

Effects the table does not honour are one `gadget.effect` record per kind
and call, with the fields `effect` and `count`. Two cases are written
differently: extensions the host does not know share one record with only
`count`, and a late answer names what it dropped in its `gadget.lane` line.

## Consequences

- The launcher translates the answer and has no rules about effects.
- The host's rules for a result action are tested without the app.
- A call of a view is judged as a whole, also when it took several events.
