# 116. Hand large content to gadgets as blobs

Date: 2026-12-30

## Status

Accepted

Amends [26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages](0026-version-the-gadget-api-in-lockstep-declare-it-in-the-manifest-and-evolve-the-interfaces-additively-in-two-packages.md)

Amends [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

Amended by [133. Let every gadget read and transform pictures in the host](0133-let-every-gadget-read-and-transform-pictures-in-the-host.md): the interface `images` takes and gives blobs too.

## Context

Some content is too large to pass through a gadget. A gadget has 256 MiB of
memory and can hand the host 48 MiB in one call (ADR 45). A clipboard history
stores whatever the user copies, and one copy may hold 512 MiB. A gadget
can't do that work as long as the content has to go through its memory.

## Decision

**A type for large content.** The interface `blobs` of `torchsnap:host` has
one resource, `blob`: a handle to bytes the host keeps. A gadget reads its
length with `size-bytes` and its content with `read-at`, at most 16 MiB per
call. A constructor makes a blob from bytes the gadget has, for small
content. Another interface that moves large content takes and gives blobs,
and the bytes stay in the host.

**Open to every gadget.** `blobs` needs no permission. It reads only what
the gadget made or what another interface handed to it.

**One type in the host.** Behind every handle stands the trait `Blob` of
`torchsnap-base`, wherever the bytes are. Handles of several gadgets can
share one blob, so the host doesn't copy the content for each. A read stops
when the call's time is up or the user turns the gadget off, and that ends
the call.

**Two bounds.**

- A blob made with the constructor counts against the memory budget of the
  instance, the 256 MiB of its linear memories and tables, until the gadget
  drops it.
- The blobs that host services hand to one instance may keep at most 1 GiB of
  host memory. That is room for two clipboard copies of 512 MiB, one that a
  task still stores and one that was just taken. Content shared between
  gadgets counts in full for each.

A gadget past either bound is stopped, as with any other bound of ADR 45.

The SDK wraps the resource in `blobs::Blob`, with `Read` and `Seek` through
`Blob::reader`, and its test fake answers reads as the host does.

## Consequences

- The gadget API is 0.19. A gadget built for 0.18 no longer loads.
- A gadget can hold content far larger than its memory and read any part of
  it.
- A blob over 48 MiB cannot come from the constructor, so large content
  reaches a gadget only from a host service.
- An empty blob costs host memory that neither bound counts. The 1,000,000
  entries of the resource table bound the number of handles, as for SQL
  handles.
- The test fake counts no host memory and takes bytes of any length, so a
  gadget's tests show neither bound nor the 48 MiB of one call.
