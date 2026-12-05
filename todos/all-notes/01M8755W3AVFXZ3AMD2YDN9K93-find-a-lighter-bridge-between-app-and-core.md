---
title: "Find a lighter bridge between app and core"
kind: investigation
component: backend
origin: discussion
tags: [gpui-rewrite, concurrency, api-design]
---
# Find a lighter bridge between app and core

Between torchsnap-app and torchsnap-core sit adapters, models, bridge and
ports, about 5 600 production lines (2026-11-24). We own both sides and
are not bound to a threading or async model. Jakob asks for a design that
needs far less glue, for example a core whose API runs on GPUI's executor.

Constraint (Jakob): staying on GPUI is the intent, but the core must not
be coupled so tightly that leaving GPUI becomes impossible; a firmer wiring
is fine if the hurdle to swap the UI stays low. Today the core is usable
without the UI library, which is worth keeping in spirit.

Work out the current layers and threads, one or two alternative designs
with what they remove and what they cost, and the lead's recommendation.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
