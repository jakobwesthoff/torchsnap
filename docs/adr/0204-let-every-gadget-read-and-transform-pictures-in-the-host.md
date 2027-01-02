# 204. Let every gadget read and transform pictures in the host

Date: 2026-12-31

## Status

Accepted

## Context

A gadget may have to handle a picture, such as one the user copied. The
clipboard history, for example, names the size of a copied picture and shows
a small preview of it.

The picture can be larger than the memory a gadget has. So the gadget gets
it as a blob, which means that the bytes stay in the host, the part of
Torchsnap that runs the gadgets, and the gadget holds a handle to them
(ADR 187). To learn the size or to make a preview, the gadget would have to
load the bytes after all, and it would need a decoder of its own for each
format.

## Decision

The host does this work for the gadget, through the interface `images` of
the gadget API. The gadget passes a picture as a blob and can do two things
with it:

- `info` tells what the picture's file says about it, such as its size. It
  does not decode the picture, so the gadget gets the answer at once.
- `start-transform` writes the picture as a new file, in another format, in
  a smaller size or both. The gadget gets the result as a new blob.

**Every gadget may use it.** The interface needs no permission, as it works
only on content the gadget already holds.

**A transformation runs beside the gadget's calls.** It decodes and encodes
the picture, which can take long. So it is a request: the gadget starts it,
goes on with its work and takes the result when the host reports that it is
done (ADR 108). It runs on the image pool, the threads that decode the
pictures of gadgets, and uses the gadget's share of them (ADR 95).

**The work has limits.** The host limits how large a source may be and how
many results a gadget may leave untaken. A transformation ends after 60
seconds, including the wait for a thread. The comments on `start-transform`
in `host.wit` list all limits.

**The new file holds nothing but the pixels**, at 8 bits a channel. It has
neither the data that a camera wrote into the file nor a colour profile.

## Consequences

- A picture in a wide colour space loses its profile in the new file, so its
  colours can look different.
- A format the host can't read, such as HEIC, gets no size and no preview.
- A running transformation keeps its source, even when the gadget has
  dropped its handle. Those bytes then count against none of the gadget's
  limits.
- When a gadget is turned off, its wait for a transformation ends at once. A
  decoding or encoding that has begun still runs to its end on the pool.
- On a slow computer a large picture can take more than 15 seconds to
  decode. The pool then takes it for one that hangs, and the gadget's other
  pictures are decoded one at a time until it ends.
