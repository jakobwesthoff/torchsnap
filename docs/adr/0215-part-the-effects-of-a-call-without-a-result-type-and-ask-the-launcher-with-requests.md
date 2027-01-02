# 215. Part the effects of a call without a result type and ask the launcher with requests

Date: 2027-01-02

## Status

Accepted

## Context

A gadget answers a call with effects, things it asks the host to do. The
host is the part of Torchsnap that runs the gadgets. Two questions decide
what becomes of an effect. May this call ask for it? One table answers that
(ADR 208). And who carries it out? The host can do some effects itself, such
as `report-problem`, which sets a note on the gadget's card in Settings.
Others, such as `dismiss`, which closes the launcher, need the app and its
windows.

The host could give the result a type of its own for each kind of call, with
a field for every sort of effect. But each caller would take that type apart
again at once.

One kind of call needs more care: a background call, which nobody waits for.
It can still ask something of the launcher. For example, the user runs an
action, the action starts a request, and when the request ends the gadget
asks to close the launcher. If the app gets this as a plain list of effects,
it needs code for effects that can never be in it.

## Decision

**Effects stay a plain list, parted in two.** Whoever takes the effects of a
call parts them with the table into those the call may ask for and those to
drop. The function `record_dropped` then writes the dropped ones to the log.
No type holds the two lists.

For a view, which draws the gadget's own content in the launcher, the host
parts the allowed effects once more. It carries out the gadget-wide ones
itself, such as `report-problem`. The rest goes to the app, as a list of
effects again. A view may ask for nearly every effect, so a type of its own
would only repeat the list of all effects.

One rule about views is not in the table. A view can answer with new content
that the host refuses, as it breaks a rule. An effect that sets the search
text or selects a row of that content is then dropped too, because the user
never sees the content. This rule depends on the single call and not on
where the call comes from, so it stands next to the table, in `ViewCall`.

**A background call asks the launcher with a `LauncherRequest`.** There are
two: `Dismiss`, and `Fail`, which shows a failure in the footer. The host
makes them out of the effects in `EffectHandler::apply`, in one `match` that
names every effect. There it also carries out the gadget-wide effects
itself, and it drops what is neither, with a warning. So the app gets
nothing but what the launcher can do.

Each request comes with a stamp, which says which interaction of the user
the call goes back to (ADR 110). Without a stamp there is nothing that a
request could answer, so the host drops the effect, and the app needs no
code for a missing stamp.

**Each side checks the part of the stamp it knows.** The runtime, the code
that calls into the gadget, checks once that the stamp is not too old. Only
the app knows what the user did last. So the launcher checks that the stamp
is that of the latest interaction, and does nothing if it is not.

## Consequences

- A new effect does not compile until the host says what a background call
  and a call of the user do with it. The table has no such guard. It allows
  a new effect nowhere until somebody names it there.
- A new request to the launcher needs a case in `LauncherRequest`, and the
  launcher does not compile until it handles that case.
