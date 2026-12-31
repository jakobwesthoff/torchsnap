# 116. Hand large content to gadgets as blobs

Date: 2026-12-30

## Status

Accepted

Amends [26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages](0026-version-the-gadget-api-in-lockstep-declare-it-in-the-manifest-and-evolve-the-interfaces-additively-in-two-packages.md)

Amends [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

## Context

The clipboard history is to become a WASM gadget. It stores whatever the
user copies, and one copy may hold 512 MiB. A gadget guest has 256 MiB of
memory, and one call may lift 48 MiB out of it (ADR 45). Content of that
size cannot pass through a gadget.

## Decision

**A type for large content.** The interface `blobs` of `torchsnap:host` has
one resource, `blob`: a handle to bytes the host keeps. A gadget reads its
length with `size-bytes` and its content with `read-at`, at most 16 MiB per
call. A constructor makes a blob from bytes the gadget has, for small
content. Another interface that moves large content takes and gives blobs,
and the bytes stay in the host.

**Open to every gadget.** `blobs` needs no permission. It reads only what
the gadget made or what another interface handed to it.

**One type in the host.** The trait `Blob` of `torchsnap-base` is what
stands behind a handle, wherever the bytes are. Handles of several gadgets
can share one, so content is not copied for each. A read is bounded by the
deadline of the call and by a turn-off, and a read that they stop ends the
call like any other past its limit.

**Two bounds.**

- A blob made with the constructor counts against the memory budget of the
  instance, the 256 MiB of its linear memories and tables, until the gadget
  drops it.
- The blobs that host services hand to one instance keep at most 1 GiB of
  host memory alive: one full copy that a task still stores and one more
  just taken. Content shared between gadgets counts in full for each.

A gadget past either bound is stopped, as with any other bound of ADR 45.

The SDK wraps the resource in `blobs::Blob`, with `Read` and `Seek` through
`Blob::reader`, and its test fake answers reads as the host does.

## Consequences

- A gadget can hold content far larger than its memory and read any part of
  it.
- A blob over 48 MiB cannot come from the constructor, so large content
  reaches a gadget only from a host service.
- An empty blob costs host memory that neither bound counts. The 1,000,000
  entries of the resource table bound the number of handles, as for SQL
  handles.
- The test fake counts no host memory and takes bytes of any length, so a
  gadget's tests show neither bound nor the 48 MiB of one call.
