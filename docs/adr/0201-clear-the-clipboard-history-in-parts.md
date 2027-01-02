# 201. Clear the clipboard history in parts

Date: 2026-12-31

## Status

Accepted

## Context

The user can delete everything in the clipboard history (ADR 193) with
"Clear history" in the settings. This takes longer the larger the history
is. Most of the time goes into the two search indexes (ADR 195), which need
the whole text of an entry again to take it out.

But the history is a gadget, and Torchsnap ends a call into a gadget after
120 seconds (ADR 111). One call may not be enough to delete everything.

## Decision

"Clear history" deletes in parts. The click only stores a request in the
database, with the time before which entries go. The gadget then deletes the
entries part by part, each part in a call of its own. When the gadget starts
and a request is still stored, it goes on with it.

**The search indexes come last.** The parts leave the indexes alone, as
their content is thrown away anyway. When the last entry of the request is
gone, SQLite builds both indexes anew from what is left. Then the database
file is rebuilt (ADR 189), and the request is deleted as the last step. A
stop before that repeats the end.

## Consequences

- The history empties bit by bit, and the settings say that the database is
  being cleaned up. Between two parts the user can open and search it.
- Until the end, the text of deleted entries can remain in the file. A
  search can also list an entry that is gone.
- When the gadget is turned off during a clear, the remaining entries stay
  in the file until it is turned on again.
- A clear that fails stays stored, and the settings say why. The gadget
  tries again when it next looks for entries that are past the storage time.
  As long as the clear keeps failing, it deletes no such entries.
- A copy made in the same second as the newest entry is deleted with the
  rest, as the request holds whole seconds.
