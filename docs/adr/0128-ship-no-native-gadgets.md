# 128. Ship no native gadgets

Date: 2026-12-31

## Status

Accepted

Amends [123. Run every gadget as a WASM component](0123-run-every-gadget-as-a-wasm-component.md)

## Context

A gadget adds a search or a tool of its own to Torchsnap, such as the
calculator or the clipboard history. Some gadgets used to be native: their
code was compiled into the app instead of running as a WASM component. That
was a stopgap for gadgets that needed something the gadget API did not offer
yet. Today every gadget is a WASM component (ADR 123).

## Decision

**We release no native gadgets any more.** Every gadget that ships with
Torchsnap is a WASM component. A prototype that only tries out an idea may
still be native, although that rarely makes sense.

**What a gadget needs and the gadget API cannot do yet is built into the
gadget API.** The gadget then uses the new interface like any other gadget.

**Code that serves only native gadgets is removed**, and none is kept so that
they could come back.

## Consequences

- Every gadget we release runs in the sandbox and reaches the system only through
  the gadget API and its permissions.
- An interface that one of our gadgets needs is there for every gadget author.
- A gadget that needs a new interface takes longer, as the interface is
  designed and built first.
