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

## Findings (architecture review, 2026-11-24)

- The bridge is not heavy because of threading. `bridge/` is 577 lines, about 300 in `call.rs` and `pump.rs`. Most of the 5 600 lines is translation (about 1 400 estimated, mirror enums such as `Slot`, `Route`, `OpenRefused` in adapters/launcher.rs:155-686), view state, and test seams (ports, fakes, `BlockingPool` variants).

- Core on GPUI's executor (option b) saves little: core needs tokio for reqwest, `tokio::process`/`net` and wasmtime `async`, and gadget and image calls need their own pools because GPUI's background executor aborts on panic (ADR 0102). Effort L, low gain, and the trait would leak tokio I/O types.

- Recommendation: keep the architecture and trim it. (a) one shared pool-call helper for models (S to M), (c1) delete the mirror types (M), (c3) drop the four thin ports (S to M), (c2) settings writer token in core to shrink `models/settings.rs` (M). About 600 to 900 lines, an estimate, not measured. Leaving GPUI stays cheap: only `bridge/` and models touch `gpui::Task` for core calls.

- Open questions:
- May ports return core types where the shape matches? Recommend yes.
- May the thin ports (maintenance, welcome, shortcuts, settings) go, with an ADR 0090 amendment? Recommend yes for maintenance and welcome.
- May core change settings announcements to carry a writer token? Recommend yes.

Full report: [Bridge review 2026-11-24](_assets/01M8755W3AVFXZ3AMD2YDN9K93-find-a-lighter-bridge-between-app-and-core/bridge-review-2026-11-24.md)

## Decisions

- 2026-11-24, Jakob: the trim is a round of its own.
- 2026-11-24, lead (Jakob may veto): ports may return core types where the shape matches; the thin ports for maintenance and welcome go, with an amendment to ADR 0090; core settings announcements carry a writer token so the models' echo protocol can shrink.
- 2026-11-24, Jakob: if core lacks the information who wrote a setting, add it to core rather than keep the workaround code in the models.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
