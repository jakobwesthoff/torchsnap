# 214. End every call the user starts in one place and call its failure fail

Date: 2027-01-02

## Status

Accepted

## Context

The user can start a gadget's code in three ways: with an action of a
result, with a global shortcut, and with a button on the gadget's settings
page. What happens inside an open view of a gadget is not meant here, as the
calls of a view have a way of their own (ADR 215). The host, the part of
Torchsnap that runs the gadgets, calls the gadget, and the gadget answers
with effects. An effect is something it asks the host to do, such as closing
the launcher (ADR 208).

Each of these calls can also go wrong. The call itself can fail, for example
because the gadget crashes. Or the gadget runs and then says that it could
not do what the user wanted.

If each of the three ways reads the effects by itself, each gets its own
idea of what a failure is. A failed action can then stand in the log as one
that ran, and the reason why a shortcut did nothing can be missing from it.

## Decision

**One function ends every call of these three ways.** It is
`EffectHandler::finish` in `crates/torchsnap-gadget-host/src/effects.rs`. It
carries out what the host does itself, such as opening Settings. What is
left for the caller it returns as an `ActionAnswer`, for example to close
the launcher or to open a view. When the row has gone from the screen or has
no such action, the host calls no gadget and answers that nothing ran.

The caller gets one answer, even when a gadget asks for several things at
once. Opening a view wins over closing the launcher, as closing would hide
the view. Both win over a failure, as the launcher then has no footer left
to show it in. The host records a view or a failure that it left out, but
not a close.

An answer can come late. Closing then counts only for the launcher in which
the user ran the action, and not for one they have opened since. The text of
a failure goes away with its launcher. A view opens only when the user has
done nothing else in the meantime.

**A gadget reports a failure with the effect `fail`.** Its text says what
did not work and why (ADR 216). The effect has this name, and not one like
"show message", because the host shows the text as an error wherever it
shows it. There is no effect for a success. An action that worked shows it
in what it changed.

**Both kinds of failure come back as an error.** For the caller it makes no
difference whether the call failed or the gadget answered with `fail`. Where
the user reads the reason depends on how the call began:

- For an action of a result, it stands in the footer of the launcher.
- For a button on a settings page, it stands under that button (ADR 183).
- For a shortcut, it is in the log only, as no launcher is open.

**The host writes the failure to the log**, once, with what the user asked
for and the reason. The caller shows the failure and does not log it again.
It logs only what the host can't know, such as an action that was lost
before the host could end it.

A web address in this record goes without its query, the part after the `?`,
as that can hold something secret (ADR 210).

## Consequences

- A failed action, shortcut or settings button is in the log also when its
  window has closed in the meantime.
- A `fail` can also come from a view or from a call in the background. It
  may arrive when nobody can see it any more. The code that drops it writes
  its text to the log.
