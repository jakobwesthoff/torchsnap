# 197. Run every gadget as a WASM component and ship no native one

Date: 2026-12-31

## Status

Accepted

## Context

A gadget adds a search or a tool of its own to Torchsnap, such as the
calculator or the clipboard history. There are two ways to build one:

- As a WebAssembly component, WASM for short. Torchsnap loads it from a file
  and runs it in a sandbox. It reaches the system only through the gadget
  API, the set of functions that Torchsnap offers to gadgets (ADR 39).
- As a native gadget. Its code is then compiled into the app and can do all
  that the app can do.

A native gadget is tempting when a gadget needs something that the gadget
API does not offer yet. But then Torchsnap has to support both kinds. Views,
background tasks and settings pages each need a second way through the code,
with tests of its own.

## Decision

**Every gadget that we release is a WASM component.** This also holds for
the gadgets that ship with Torchsnap.

**What a gadget needs and the gadget API can't do yet is built into the
API.** The gadget then uses the new interface like any other gadget.

**The code has no second way for native gadgets.** Code that would serve
only them is removed, and none is kept so that they could come back.

A prototype that only tries out an idea may still be native, although that
rarely makes sense.

The host, the part of Torchsnap that runs the gadgets, still talks to each
of them through a Rust trait named `Gadget`. In the app, only one type
implements it, the bridge that passes the calls on to a WASM component. The
trait stays because the host's tests put simple stand-ins for a gadget
behind it.

## Consequences

- Every gadget runs in the sandbox, and its permissions bound what it can
  do. That includes our own.
- An interface that one of our gadgets needs is there for every author of a
  gadget.
- A gadget that needs a new interface takes longer, as the interface has to
  be designed and built first.
