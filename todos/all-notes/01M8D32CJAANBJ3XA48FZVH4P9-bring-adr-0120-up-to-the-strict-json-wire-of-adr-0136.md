---
title: "Bring ADR 0120 up to the strict JSON wire of ADR 0136"
kind: docs
component: gadget-host
origin: discussion
tags: [gpui-rewrite]
---
# Bring ADR 0120 up to the strict JSON wire of ADR 0136

ADR 0120 still describes the tree limits of the wire table and the
version-skew layer that ADR 0136 removed, and its status lists no
amendment by 0136. Found on 2026-11-27 while Jakob and the lead discussed
the gadget UI primitives.

## Scope

Read on 2026-11-27 in
`docs/adr/0120-show-one-gadget-drawn-inline-view-above-the-results.md`
against `Caps::HOST` in `gadgets/gadget-ui-host/src/report.rs`:

- "The host validates every tree on the wire table": the table is gone
  (ADR 0136, strict serde types).
- The limits table: "Depth (a fallback counts as a level)" names the
  fallback that ADR 0136 removed. "Kind name 64 bytes" and "Properties of
  a node 64" have no counterpart in `Caps::HOST`. The 16 MiB JSON cap of
  `Caps::HOST` is missing.
- The status has no "Amended by 136" line, although 0136 changes how a
  tree is read.

Sweep the other gadget UI ADRs (0114, 0115, 0125, 0126) for sentences of
the same kind while at it.

The rule to write against, from Jakob on 2026-11-27: an older host never
has to read a newer gadget's tree. A gadget built for a newer API is
refused at load (ADR 0093, ADR 0136). What ADR 0136 still keeps is the
other direction: within a major, an older gadget runs on a later host, so
a field the host dropped stays accepted and ignored.

## Done when

- ADR 0120 describes the limits `Caps::HOST` enforces, without the wire
  table or a fallback, and lists "Amended by 136".
- The sweep found no other sentence that assumes an older host reads a
  newer tree, or each one found is rewritten.

## Relations

- Relates to: [Design the gadget UI as layout primitives in the host and components in the SDK](01M87RATD0ANT8TEDEW68ZENC4-design-the-gadget-ui-as-layout-primitives-in-the-host-and-components-in.md), whose design replaces the node kinds these ADRs describe
