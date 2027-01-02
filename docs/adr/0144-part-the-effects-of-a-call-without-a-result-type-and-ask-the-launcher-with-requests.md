# 144. Part the effects of a call without a result type and ask the launcher with requests

Date: 2027-01-02

## Status

Accepted

Amends [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

Amends [137. Judge effects in one place and answer the launcher with a type](0137-judge-effects-in-one-place-and-answer-the-launcher-with-a-type.md)

## Context

A gadget answers a call with effects, such as `dismiss` or `rerun-query`. Two
questions decide what becomes of an effect: may the call ask for it, and who
carries it out. The host answered both with one result type per kind of call,
and every caller took that type apart again at once.

A background call, such as the end of a request the user's action started,
can ask the launcher to close or to show a failure. The app got these as a list
of effects of any kind, with a stamp of the user's interaction that could be
missing. So it had code for effects and for a missing stamp that the host had
ruled out. The host also checked the age of the stamp a second time, right
after the runtime had done so.

## Decision

**Effects stay a plain list.** Whoever takes the effects of a call parts them
with `Effect::allowed_from(origin)` into the allowed and the dropped ones. The
origin (`CallOrigin`) says where the call comes from, such as a result action
or a timer tick. `record_dropped` writes one warning per kind of dropped
effect. No type holds the two lists.

A call of a view parts its allowed effects once more, into the gadget-wide ones,
which the host carries out, and those of the view. The `set-query` and `select`
of a tree the host refused are dropped too. That rule is about one call and not
about its origin, so it stands beside the table, in `ViewCall`.

**The background asks the launcher with `LauncherRequest`**, which is `Dismiss`
or `Fail`. `ShellServices::ask_launcher` takes these requests with the stamp of
the interaction, which is always there. The host makes them in one `match` over
`Effect` that names every case. There it carries out the gadget-wide effects
itself, and it records an effect that is neither as dropped.

**The runtime alone checks the age of a stamp** before the effects of a call
count. The launcher still compares the stamp with the latest interaction, as
only the app knows that one.

The effects of a view go to the app as a list of `Effect`. A view may ask for
nearly every effect, so a type of its own would repeat the enum.

## Consequences

- A new effect does not compile until the host says what a background call and
  a call of the user do with it. The table has no such guard: it allows a new
  effect nowhere until somebody names it there.
- A new request to the launcher needs a case in `LauncherRequest`, and the
  launcher's `match` does not compile without it.
