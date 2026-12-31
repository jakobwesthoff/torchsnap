# 131. Clear the clipboard history in parts and list 262,144 entries

Date: 2026-12-31

## Status

Accepted

Amends [122. Write the clipboard history as a WASM gadget that starts empty](0122-write-the-clipboard-history-as-a-wasm-gadget-that-starts-empty.md)

## Context

"Clear history" deleted the whole history in one call of the gadget. The host
ends a call after 120 seconds (ADR 45), and the time of the deletion grows
with the history. Most of it goes into taking each text out of the two search
indexes, as FTS5 has to be handed the whole text again.

The list left out every entry behind the newest 200,000.

## Decision

**"Clear history" is stored as a request** with the time before which entries
go. The gadget deletes them in parts, each in a call of its own, with the
messages that also delete expired entries. A request that is still there when
the gadget starts goes on.

**The search indexes are rebuilt at the end.** The parts leave them alone, as
both are thrown away anyway. When the last entry of the request is gone, FTS5
builds them anew from what is left, the database is vacuumed and the request
is deleted.

**A list holds the newest 262,144 entries** and reads their keys in one query.
The host refuses a list higher than 2^24 points, and this many compact rows
stay below that. A search returns at most as many.

## Consequences

- The history empties part by part, and Settings says that the database is
  cleaned up. It can be opened and searched between two parts.
- Until the end, the text of deleted entries can remain in the file. A search
  for it can list an entry that is gone, or a copy made since.
- A copy made in the same second as the newest entry goes with the rest, as
  does one made after the clock was set back behind it.
- When the gadget is turned off during a clear, the entries that are left stay
  in the file until it is turned on again.
- A clear that fails stays stored. Settings says why, and the next run of the
  retention timer goes on with it.
- While the end of a clear keeps failing, the storage time deletes nothing:
  a run of the timer deletes only what the request covers.
- Entries behind the newest 262,144 are reached by a search that matches
  fewer.
