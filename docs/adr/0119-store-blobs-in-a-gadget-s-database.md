# 119. Store blobs in a gadget's database

Date: 2026-12-30

## Status

Accepted

Amends [10. Give every gadget its own SQL database and file storage, confined to its own state directory](0010-give-every-gadget-its-own-sql-database-and-file-storage-confined-to-its-own-state-directory.md)

Amends [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

Amends [59. Give gadgets batch statements, transactions and file readers](0059-give-gadgets-batch-statements-transactions-and-file-readers.md)

Amended by [125. List the keys of a gadget's blobs](0125-list-the-keys-of-a-gadget-s-blobs.md): a gadget can list the keys of its blobs, which this record says it cannot.

## Context

A gadget gets large content as a blob, a handle to bytes the host keeps
(ADR 116). A gadget that wants to keep such content needs a place to store
it under a key, without loading the bytes into its own memory. The content
also has to commit together with the gadget's own rows, which describe it.

## Decision

**Blobs live in the gadget's own database.** The host creates two tables
there, `torchsnap_blob` and `torchsnap_blob_chunk`, when it opens the
database and before the gadget's first migration runs. A blob is one row in
the first table. Its content lies in the second, in chunks of 1 MiB, so a
read loads only the chunks it covers. A trigger deletes the chunks with the
row. The code for these tables is in `torchsnap-gadget-sql`, the crate that
the host and the SDK's test fake share for a gadget's SQL.

**The tables belong to the host.** A gadget's statements and migrations
fail when they use a name that starts with `torchsnap_blob`. The host's own
statements on these tables run on the gadget's connection and under the
gadget's rules, with one exception: the statement itself and the host's
trigger may use the reserved names. The rules stay on because a gadget can
point a foreign key at a blob table, and the host's delete then sets off
the gadget's triggers. Such a trigger may do no more than it may in a call
of the gadget.

**Writes belong to the gadget's transaction.** Inside a transaction a
gadget stores a blob, as a copy of another blob or piece by piece, and
deletes one by its key. A key holds one blob, and the gadget can open it
once the write is finished. When a write fails, the host removes what was
written, so the key is free again. A call that is out of time cannot remove
it, so the host ends the call, and the rollback takes the blob along. A
gadget writes at most one blob piece by piece at a time, and its transaction
does not commit while that writer is open.

**A copy goes chunk by chunk.** The source of a copy can be a blob of the
same database, and one thread holds that database (ADR 45). So the host
sends the thread each chunk as a job of its own, and the reads of the source
get their turn between two writes. A copy also stops between two chunks when
the call runs out of time.

**A full database keeps room to delete.** A write of a blob leaves a
reserve free: 1 % of the database's maximum size, and never less than 1 MiB.
A write that would use the reserve fails as `full`. The host refuses it
before SQLite runs out of room, so SQLite rolls nothing back, and the
gadget can delete entries and try again in the same transaction. When the
host knows the size of the content, it checks all of it before the first
chunk. The reserve holds for blobs only. A gadget's own rows can still fill
the database.

**A read never makes the database unusable.** When a gadget's statement
does not end in time, the host gives it up and does not use the gadget's
database again (ADR 45). A read of a blob must not end that way: a picture
that waits behind a long statement would take the database with it. A read
that reaches its deadline, or whose gadget is turned off, therefore ends
only its own job and reports that it was stopped. The caller can try again.
A handle keeps no database open. Once the blob's row is deleted or the
database is closed, a read answers that the content is gone.

## Consequences

- A gadget can keep content far larger than its memory next to the rows that
  describe it.
- A blob stays until the gadget deletes it. A gadget that deletes its own
  row and not the blob keeps the bytes, and it cannot list its keys.
- A rename of a gadget's table to a reserved name goes through, and the
  gadget can no longer reach that table. A database that already holds a
  table of a reserved name keeps it.
- A gadget can block its own deletes of blobs with a foreign key onto a blob
  table and a trigger the rules refuse.
- A trigger of the gadget can read the gadget's own blobs while the host
  deletes one: through a common table expression named like the host's
  trigger, through a count in an unnamed subquery (row counts only), and
  through the rebuild of an FTS5 table whose content is a blob table. It
  cannot write them.
- A gadget can hang a temporary trigger on the host's table through a rename
  in `temp` and leave chunks without a row in its own database.
- A statement that waits behind a stuck read can be given up although it
  never ran.
- A read of a blob's bytes that runs out of SQL memory or meets an I/O
  error rolls the gadget's open transaction back, and the gadget learns of
  it as after a statement of its own (ADR 62). The read itself fails with
  an error, and the gadget keeps running.
- Opening a blob is different. When `open-blob` needs more SQL memory than
  the gadget may use, the gadget crashes (ADR 115), as after a statement of
  its own.
