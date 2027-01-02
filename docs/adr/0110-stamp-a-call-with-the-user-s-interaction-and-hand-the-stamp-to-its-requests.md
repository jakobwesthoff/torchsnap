# 110. Stamp a call with the user's interaction and hand the stamp to its requests

Date: 2026-11-20

## Status

Accepted

## Context

When the user runs an action of a gadget, the gadget often can't finish it
at once. It may first have to ask a server. It starts a request for that,
its call ends, and the answer arrives in a later call (ADR 108). In that
call the gadget may want to close the launcher or show that the action
failed.

By then the user may be doing something else. They may have typed a new
query or closed the launcher and opened it again. A launcher that closes now
would answer something the user has long left behind. So Torchsnap has to
know which interaction a later call goes back to, and whether it is still
the latest one.

## Decision

**A call for the user carries a stamp, and the requests it starts inherit
it.** A stamp is the number of an interaction together with its time. The
app counts what the user does, such as typing in the launcher, running an
action, pressing a shortcut of a gadget or clicking a button on its settings
page. Each interaction takes the next number. When a request ends, the call
that tells the gadget has the stamp of the call that started the request. So
a stamp lasts through a chain of several requests.

**Other calls have no stamp.** A timer tick and a changed setting have none.
A search has none either, although the user's typing starts it. Typing only
takes a new number, so that older stamps are no longer the latest. The chain
of requests also ends at some of them, such as a sleep or the file dialog:
what a gadget does after one has no stamp, even when an action started it.

**When events share a call, the newest stamp counts for the whole call.** A
timer tick that reaches the gadget together with the end of a request
(ADR 107) therefore runs under the stamp of that request.

**A stamp is valid for 30 minutes after the interaction.** This is the
longest a command of a gadget may run. So even the result of the longest
command can still close the launcher or report a failure. The long time does
no harm, as the launcher follows only while it is shown and the stamp is
that of the latest interaction.

**Acting on the system has a shorter window.** Opening a web page or writing
to the clipboard reaches the user wherever they are by then, also outside
the launcher. Gadgets can do this only within 30 seconds of the interaction
(ADR 169).

## Consequences

- Every new kind of request needs a decision whether its end carries the
  stamp on. The function `lends_stamp` in
  `crates/torchsnap-gadget-runtime/src/runtime/requests.rs` has the list.
- Code that handles a new kind of input in the launcher has to take a new
  number from `InteractionCounter`. Otherwise an old stamp still counts as
  the latest.
- A task that a gadget's view hands over to the gadget itself starts without
  the stamp of the view.
