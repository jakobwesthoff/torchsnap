# 190. Store blobs in a gadget's database

Date: 2026-12-30

## Status

Accepted

## Context

Some content is too large for a gadget's memory, for example a picture that
the user copied. A gadget handles such content as a blob. The bytes stay in
the host, the part of Torchsnap that runs the gadgets, and the gadget holds
a handle to them (ADR 187).

A gadget that wants to keep a blob needs a place to store it under a key,
without loading the bytes. It also keeps rows of its own that describe the
content, such as the time of the copy. The blob and those rows have to be
saved together, or neither of them.

## Decision

**Blobs live in the gadget's own database.** So a blob commits in the same
transaction as the rows that describe it. Whenever the host opens the
database, it creates two tables for blobs if they are missing. One has a
row for each blob. The other has the content, cut into chunks of 1 MiB, so
that a read loads only the chunks it covers.

**The two tables belong to the host.** A gadget's SQL fails when it reads,
changes or creates anything whose name starts with `torchsnap_blob`. This
includes its migrations, the SQL files that set up its own tables. The
gadget uses functions of the gadget API instead, and the host runs the SQL
behind them.

That SQL runs under the gadget's own restrictions (ADR 115), except that it
may use the blob tables. The restrictions stay on because the SQL can set
off code of the gadget: a row of the gadget can point at a blob with a
foreign key, and a delete of the blob then runs one of the gadget's
triggers. Such a trigger must not do more than the gadget itself may do.

One case gets past the host: a gadget can rename a table of its own to a free
name that starts with `torchsnap_blob`, as SQLite does not tell the host the
new name. Every later statement on that table then fails, so the gadget loses
only a table of its own.

**A gadget changes its blobs inside a transaction.** It stores a blob under
a free key, as a copy of another blob or piece by piece through a writer,
and deletes one by its key with `delete-blob`. One writer can be open at a
time, and the transaction can't commit before it is closed.

When a write fails, the host removes what was written, so the key is free
again. There may be no time left for that, as the host gives each call into
a gadget a time limit (ADR 111). The host then ends that call and rolls the
transaction back, which removes the blob too.

**A copy goes chunk by chunk.** Its source can be a blob of the same
database, and a single thread does all the work on that database. The
thread has to read a chunk before it can write it, so the copy must not
occupy it as a whole. The host hands it each chunk as a separate piece of
work. Between two chunks the copy can also stop when time runs out.

**A full database keeps room to delete.** SQLite can roll back the whole
transaction when it runs out of room. The host refuses a blob before that
happens: 1 % of the database's maximum size has to stay free, and at least
1 MiB. The transaction stays open, so the gadget can delete old blobs and
try again. For a copy, the host checks the whole size before the first
chunk.

**A slow read does not cost the gadget its database.** Torchsnap also reads
stored blobs itself, for example to show one as a picture (ADR 192). Such a
read may have to wait behind a long SQL statement of the gadget. When a
statement does not end in time, the host gives up on it and doesn't use
that database connection again (ADR 114). If this held for blob reads too, a
picture that only waits could cost the gadget its database.

So a blob read that runs out of time only reports that it was stopped, and
Torchsnap can try it again. If the gadget was reading, its call is out of
time and ends.

**A gadget can list its keys.** Without a list it could not find a blob
again whose key is in none of its rows. The function `blob-keys` returns one
page of keys in byte order, starting after a given key. So a gadget that
deletes blobs between two pages misses none. There is no way to list or
delete by prefix, as the list and `delete-blob` do both. The list has no
sizes either, as an opened blob tells its size.

## Consequences

- A blob stays until the gadget deletes it. A gadget that deletes a row has
  to delete the blob that the row names as well.
- A handle does not keep the content alive. Once the blob is deleted or the
  database is closed, a read answers that the content is gone.
- The free room is kept from blobs only. A gadget's own rows can still fill
  the database.
- A gadget's statement that waits behind a slow blob read can run out of
  time before it starts. The host then gives up on it like on any other.
- The host and the SDK's test fake, which stands in for the host in a
  gadget's tests, share the code for the blob tables in
  `gadgets/gadget-sql/src/blob.rs`.
