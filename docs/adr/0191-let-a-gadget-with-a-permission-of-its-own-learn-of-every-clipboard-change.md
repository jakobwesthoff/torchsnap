# 191. Let a gadget with a permission of its own learn of every clipboard change

Date: 2026-12-30

## Status

Accepted

## Context

A clipboard history keeps what the user copies, so that they can paste it
again later. To build one as a gadget, the gadget has to hear of each copy
in any app and read its content.

This is sensitive, as people copy private things. A gadget that merely puts
a text on the clipboard must not be able to collect what the user copies
without the user knowing. A copy can also be far larger than the memory a
gadget has, for example a big picture.

## Decision

A gadget can watch the clipboard when its manifest asks for a permission of
its own, `clipboard-watch = true`. The install review tells the user that
the gadget can read everything they copy, in any app. The permission to
write to the clipboard does not include this.

**An event, then the content.** A gadget tells the host, the part of
Torchsnap that runs it, what it wants to hear about. Beside its timers it
can list `clipboard` there. Then it gets the event `clipboard-changed` for
each copy. The event itself carries nothing. The gadget takes the copy with
the function `take-change`.

A copy can have several formats, such as a text with and without its
formatting. The gadget gets each one as a blob, a handle to bytes that the
host keeps (ADR 187). So a large copy does not have to fit into its memory.
The copy also says what its app told about it, such as that the content is
short-lived.

**Secrets never arrive.** An app can mark what it puts on the clipboard as
secret, as password managers can. The host passes such a copy on to no
gadget. It also leaves out what a gadget wrote with the mark `own-write`.
The clipboard history, for example, sets it when it puts an old entry back
on the clipboard. No permission lifts this.

**Copies arrive at any time.** The event needs no recent user action in
Torchsnap, unlike a write to the clipboard (ADR 169), as the user copies in
other apps.

**All gadgets share one watch and one queue.** The host watches the
system's clipboard only while a gadget wants to hear of it, and the gadgets
share the bytes of a copy. All waiting copies together hold at most 512 MiB.
When a new copy needs room, the oldest one goes, and the log names the
gadgets that miss it. There is no limit on how many copies wait.

**A copy waits for one call.** It stays in the queue until the gadget takes
it, or until the call that brought its event has returned. No time limit
applies, but the bound above can remove a copy earlier.

**A failed watch is a note, not an error.** When the host can't watch the
clipboard, the gadget runs on without hearing of copies, and its page in
Settings says why.

## Consequences

- A gadget with this permission gets every password that no app marks as
  secret. Some clipboard managers on Linux, such as Clipman on Xfce, also
  put a marked password back on the clipboard without its mark. Torchsnap
  does not notice that.
- A gadget that may run a program such as `pbpaste` or `wl-paste` (ADR 44)
  reads the clipboard without this permission, secrets included. The
  install review names the program.
- A gadget that may watch and write the clipboard can replace a copy it has
  just read, within 30 seconds of a user action.
- A gadget that is slow to take its copies can lose some. As the queue is
  shared, it can also push out a copy that another gadget has not taken
  yet. So an event can find no copy.
- When a gadget crashes, the copies that waited for it are lost.
- On Linux, the app that holds a copy has to send its content. A format is
  missing when that app answers too slowly. The limits and their reasons are
  in `crates/torchsnap-clipboard/src/linux/limits.rs`.
