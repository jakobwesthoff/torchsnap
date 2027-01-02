# 216. Tell the user what did not work and why in one sentence

Date: 2027-01-02

## Status

Accepted

## Context

When an action or a view of a gadget fails, the launcher shows the user a
line of text in its footer. A gadget's page in Settings does the same under
the item that failed. Part of this text comes from the gadget and part from
the host, the part of Torchsnap that runs the gadgets.

Without a common form, the parts do not fit together. If the launcher puts
"failed" behind the title of the result, and the gadget only names the step
it was at, the user reads "Safari failed: open URL: not found". A text can
also name a function of the code, which means nothing to the user. And the
same failure can read one way in the launcher and another way in Settings.

## Decision

**The user reads one sentence that says what did not work and why.** Its
form is `Could not <do what>: <reason>`, such as "Could not change the
network: no ZeroTier token is configured". It has no full stop and names
nothing that exists only in the code. Where "Could not" reads wrong, a plain
sentence takes its place, such as "The gadget is turned off". A gadget that
does not start, or that stays off after its crashes, has texts of its own
(ADR 23, ADR 186).

**Whoever knows what was tried writes the sentence.**

- For an action that is the gadget. It writes the whole sentence into the
  effect `fail`, with which it reports a failure (ADR 214).
- The host writes it when the call itself fails, for example because the
  gadget crashes, and for what it does itself, such as opening a view. An
  error of the gadget becomes the reason.
- When a gadget reports a failure with `fail` but without a text, the host
  says "The gadget did not say what went wrong", wherever the failure is
  shown.

**The launcher puts a name in front**, as `<name>: <sentence>`. This is the
title of the result whose action the user ran, or else the name of the
gadget. A page in Settings shows the sentence alone, as the name of the
gadget already stands on the page.

## Consequences

- A failure that the gadget reports reads the same in the launcher and in
  Settings. When a call takes too long the two can differ, as each waits for
  its own time (ADR 107, ADR 183).
- The host does not check how a gadget words its text. A gadget that passes
  on a bare error shows the user a bare error. When a call fails with an
  empty text, the sentence has no reason.
- The reason can still have the words of the operating system or of a
  library. When the host refuses what a view wants to show, the reason names
  the broken rule in words for the author of the gadget.
- The record of a failed action in the log has a start of its own, such as
  "Could not run the entry `<id>`:", and repeats the sentence behind it.
- `docs/development.md` says how this sentence, a log message and the reason
  inside an error differ in form.
