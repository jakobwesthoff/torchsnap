# 196. Overwrite what the user removes from the clipboard history

Date: 2026-12-31

## Status

Accepted

## Context

The clipboard history (ADR 193) can hold things the user does not want to
keep, such as a private message. When they remove such an entry, its text
should be gone from the disk and not only from the list.

Torchsnap has SQLite, the database of the history, overwrite deleted content
(ADR 188). But the history also keeps the words of its texts in two search
indexes (ADR 195). A text that is taken out of such an index stays in the
file at first, until SQLite merges that part of the index with others.

## Decision

When the user removes an entry, its text is overwritten in the indexes too.
The gadget turns on SQLite's option `secure-delete` of the indexes for this.
An entry that moves to the front, for example because the user copied it
again, leaves its old place in the indexes in the same way.

Entries that go by themselves are deleted without the option, as that is
much faster. These are the ones the user's storage time no longer covers,
and the ones that make room for a new copy.

**A clean-up removes the rest.** When the user changes the storage time in
the settings, the gadget deletes what the new time no longer covers. Then it
merges each index into one part, which drops the text of deleted entries,
and has the database file rebuilt (ADR 189). The statistics in the settings
say so until this is done.

## Consequences

- The words of an entry that went by itself can stay in the file until
  SQLite merges that part of the index or a clean-up runs.
- The history does not answer while the database is cleaned up. Copies made
  in that time wait until it is done (ADR 191).
