# 133. Let every gadget read and transform pictures in the host

Date: 2026-12-31

## Status

Accepted

Amends [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

Amends [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

Amends [116. Hand large content to gadgets as blobs](0116-hand-large-content-to-gadgets-as-blobs.md)

## Context

A gadget gets a copied picture as a blob, which may be larger than the
gadget's memory (ADR 116). To show what the picture is, or a small preview of
it, the gadget would need the picture's bytes and a decoder of its own for
each format.

## Decision

**An interface for pictures.** The interface `images` of `torchsnap:host`
takes a picture as a blob. `info` tells what the picture's file says, such as
its size, without decoding it. `start-transform` writes the picture as a new
file, as PNG, TIFF, WebP or JPEG, within a size if the gadget names one.
`take-transform` hands the result over as a blob.

**Open to every gadget.** `images` needs no permission, as it works only on
content the gadget already holds.

**`info` answers in the call, a transformation is a request.** `info` reads a
header only. A transformation decodes and encodes, so it runs like other
requests, on the pool that decodes the pictures of views, in the gadget's
share of it.

**Bounds.** A source may have at most 16384 pixels a side, 64 megapixels and
256 MiB of decoded pixels, and a JPEG file at most 128 MiB. A gadget has at
most 8 transformations, running and not yet taken. Their untaken results may
hold 512 MiB, apart from the bytes of other outcomes. A transformation ends
after 60 seconds, the wait for a thread included.

**No colour profile.** A new file holds the pixels at 8 bits a channel and
neither the camera's data nor a colour profile.

## Consequences

A gadget can handle a picture of any size the limits allow without holding its
bytes.

A transformation keeps its source until it ends, also when the gadget has
dropped its handle. Those bytes then count against no bound of the gadget.

A format the host cannot read, such as HEIC, gets no size and no preview.

A picture in a wide colour space loses its profile in the new file, so its
colours can look different.

A turn-off ends the wait for a transformation at once. A decode or an encode
that has begun runs to its end on the pool.

On a slow computer a large picture can decode for more than 15 seconds. The
pool then counts it as hanging, and the gadget's other pictures decode one at a
time until it ends.
