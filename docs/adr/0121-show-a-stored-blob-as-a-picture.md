# 121. Show a stored blob as a picture

Date: 2026-12-30

## Status

Accepted

Amends [48. Draw large collections, grids, details and images in launcher views](0048-draw-large-collections-grids-details-and-images-in-launcher-views.md)

## Context

A gadget can keep large content in its database as a blob, a handle to
bytes the host keeps (ADR 116, ADR 119). Such content is often a picture,
like a screenshot the gadget collected. A view shows pictures from two
places (ADR 48): bytes the view sends with its tree, and files of the
gadget's package. To show a stored picture, a gadget would have to read
the whole blob into its own memory and send the bytes again.

## Decision

**A tree names a stored blob by its key.** The image source `blob` carries
the key, 1 to 128 bytes, in a view and in an inline view. The picture's
bytes do not pass through the gadget.

**The host opens, the app reads.** After the call that sent the tree, the
host opens the blob, which costs one small query, and hands a handle to the
app. The app reads and decodes the content on the pool that decodes
pictures, so the interface does not wait for it. It reads in pieces of
1 MiB, and the gadget's own statements get their turn between two pieces.

**A key keeps its handle while something uses it.** The host opens a key
once and hands out the same handle over calls, sessions and inline views.
The app remembers a decoded picture by its handle and its size on screen.
So it hashes nothing, and it reads a picture again only for another size or
after its cache dropped the picture. When no view and no inline view holds
the key any more, the app drops the picture and its handle.

**Opening waits at most 1 second.** An answer of a search can arrive while
another call of the gadget holds the database. After that second the
picture shows its placeholder, and the next tree tries again. A read by
the app has 5 seconds, and a read that does not end in time is asked again.

**A stored picture counts nothing against a session's image bytes.** The
session holds a handle and no bytes. One picture may be up to 64 MiB.

## Consequences

- A gadget shows a stored picture without holding it in memory, and the
  32 MiB a session may hold do not limit stored pictures.
- A key that names no blob and a blob over 64 MiB show the placeholder, and
  the gadget's console names the key.
- While a view or an inline view holds a key, new content under it does not
  appear. A gadget that changes a picture stores it under a new key.
- A picture whose blob is deleted still shows at the size the app has in its
  cache. At any other size it shows the placeholder.
- A picture that a tree no longer names stays in the app's memory until the
  session's next update, or until the view closes.
- A read that waits behind a busy database can run past the deadline of the
  decode pool. The picture then shows the placeholder while its view holds
  it.
