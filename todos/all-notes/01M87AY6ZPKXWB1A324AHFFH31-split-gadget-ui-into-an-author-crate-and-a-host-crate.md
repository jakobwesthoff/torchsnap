---
title: "Split gadget-ui into an author crate and a host crate"
kind: refactor
component: gadget-sdk
origin: review
tags: [gpui-rewrite]
---
# Split gadget-ui into an author crate and a host crate

`gadgets/gadget-ui` (8 743 production lines, 2026-11-24) serves both
sides: the author side (node types and builders a gadget uses to build
its tree) and the host side (validator, the checked tree `valid`,
vocabulary use and geometry, about 5 400 lines or 62 %), which checks the
tree of an untrusted gadget. Every gadget depends on it through the SDK
and compiles the host side too; whether that code reaches a gadget's
`.wasm` was not measured. Jakob decided on 2026-11-24 to split it as a
small step of its own.

## Goal

1. Measure first: the `.wasm` size of one or two bundled gadgets
   before the split (and which gadget-ui symbols they contain, for
   example with `twiggy`), so the effect is known.
2. Split into `gadget-ui` (the shared model: node types, builders,
   vocabulary) and `gadget-ui-host` (validator, checked tree,
   geometry). Core and app depend on the host crate; gadgets only on the
   model. The SDK's `testing` feature validates trees like the host and
   depends on the host crate.
3. Measure again and record both numbers here or in the ADR the split
   needs.

The boundary between what an author sees and what only the host does is
the point; build speed and size are results. Licence headers and the
architecture test's crate rules (`crates/torchsnap-app/tests/architecture.rs`)
change with the new crate.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
