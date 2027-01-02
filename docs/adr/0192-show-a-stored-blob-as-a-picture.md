# 192. Show a stored blob as a picture

Date: 2026-12-30

## Status

Accepted

## Context

A gadget can store large content in its database as a blob (ADR 190). It
then holds only a handle to the bytes, and the bytes stay with the host, the
part of Torchsnap that runs the gadgets (ADR 187). Such content is often a
picture, like a screenshot that the gadget has collected.

A view of a gadget shows pictures that the gadget sends, or that are files
of its package (ADR 123). With these two ways alone, a gadget would have to
read a stored picture into its own memory and send the same bytes back to
the host.

## Decision

**A view can name a stored blob as the source of a picture.** The tree that
describes the view has the key under which the gadget stored the blob. The
bytes never go through the gadget. This works in an inline view too, which
is shown above the search results (ADR 84).

**The host opens the blob, and the app reads it later.** When a tree
arrives, the host only looks the blob up and gives the app a handle to it.
The app reads the content when it draws the picture, on the pool that
decodes the pictures of gadgets (ADR 95). So the user interface doesn't
wait for the database. The app reads in pieces of 1 MiB, and between two
pieces the gadget's own statements get their turn.

**The app knows a stored picture by its handle, not by its content.** To
compare the content, the app would have to read all of it, which costs as
much as drawing the picture. So the host gives out the same handle for a key
as long as something on screen uses it. The app reads the picture again only
when it needs it in another size or no longer has it in its cache.

**A busy database holds up only the picture, not the view.** The database
can be in use by another call of the gadget. The host therefore waits at
most one second to open the blobs of a tree. After that their pictures show
a placeholder, and the next tree tries again. To read a whole picture, the
app has five seconds, and it asks again when that was not enough.

**A stored picture doesn't count against the 32 MiB of a view.** That limit
is for picture bytes the host holds in memory for a view (ADR 123), and here
it holds only a handle. One stored picture can have up to 64 MiB.

## Consequences

- New content under the same key does not appear while the picture is on
  screen. A gadget that changes a picture has to store it under a new key.
- When the gadget deletes a blob that is on screen, its picture stays
  visible in the size the app has in its cache. In any other size it becomes
  a placeholder.
- A key without a blob, or a blob over 64 MiB, shows a placeholder. The
  gadget's console names the key.
