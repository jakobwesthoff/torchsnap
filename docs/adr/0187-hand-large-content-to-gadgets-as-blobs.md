# 187. Hand large content to gadgets as blobs

Date: 2026-12-30

## Status

Accepted

## Context

The code of a gadget has a memory of its own, apart from the rest of
Torchsnap, and it is limited to 256 MiB. What the gadget hands to the host,
the part of Torchsnap that runs the gadgets, may take 48 MiB in one call
(ADR 112).

Some content is larger than that. A clipboard history stores whatever the
user copies, and one copy may hold 512 MiB (ADR 191). A gadget can't do this
work as long as the content has to go through its memory.

## Decision

Large content stays in the host, and the gadget gets a handle to it, a blob.
Through the handle, the gadget can ask for the length of the content and
read any part of it, up to 16 MiB at a time. It can also hand the blob on to
another function of the host, for example to store it (ADR 190). Then the
content never enters the gadget's memory.

Each interface of the host that moves large content takes blobs and gives
blobs. A gadget can also make a blob from bytes that it has, for small
content that it wants to pass to such an interface.

**No permission.** Every gadget may use blobs. A blob gives access only to
what the gadget made itself or what another interface handed to it.

**One type in the host.** The content of a blob can lie in memory or in a
database. In the host, both are the same trait, `Blob` in `torchsnap-base`.
Several gadgets can share one blob, so the host does not copy a clipboard
entry for each gadget that gets it.

**Two limits.** Blobs take memory of the host, so each gadget may keep only
so much alive:

- A blob that the gadget made counts as the gadget's own memory, against the
  256 MiB.
- The blobs that it got from the host may keep at most 1 GiB of the host's
  memory. That is room for two copies of 512 MiB: one that the gadget still
  stores, and one that it has just taken. Content that several gadgets share
  counts in full for each.

The host stops a gadget that goes past one of them, as with the other limits
on memory (ADR 112).

## Consequences

- A gadget can't make a blob of more than 48 MiB, as its bytes have to go to
  the host in one call. Larger content comes only from the host.
- A read can take a while when the content lies in a database. When the
  gadget's call runs out of time meanwhile, or the user turns the gadget
  off, the call ends.
- The gadget SDK has a fake of the host for a gadget's own tests. It checks
  none of these limits except the one for a single read, so a test doesn't
  show when a gadget goes past them.
