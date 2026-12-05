---
title: "Configure a priority order for gadgets that claim inline UI"
kind: feature
component: gadget-host
status: needs-discussion
origin: discussion
---
# Configure a priority order for gadgets that claim inline UI

Several query gadgets can claim the single inline slot, and the host resolved a conflict by first-registered-wins, an arbitrary rule outside the user's control. This todo asked for a configurable priority order, shared with the prefix conflict resolution, which needs the same kind of gadget priority. Both conflicts now get fixed rules from the GPUI rewrite's gadget rebuild, so what is left is whether a user-configured order is still wanted on top of them.

## What the rebuild decides

- **Inline conflicts (step U3, "Show a gadget-drawn inline view above the results and give the calculator its answer back").** At most one inline per result list; the inline with the highest score wins (0 to 1 000), ties go to gadgets listed in `gadgets/bundled.toml` first, then by gadget id; a gadget without the `inline-view` permission is dropped. The "first gadget to finish" rule in `gadget_host.rs` goes away with U3. Decided by the lead on 2026-11-20 (architecture L2, review change F13). On the base and on R3's branch `rw-r3async`, no WASM gadget can send an inline at all (the `InlineUI` variant stays in core, `crates/torchsnap-core/src/commands/types.rs`, but nothing produces it since `bf37f157`).
- **Prefix conflicts (step R3, branch `rw-r3async`, 2026-11-20).** `prefix_owners` in `crates/torchsnap-core/src/gadget_host.rs` gives a prefix that two gadgets claim to the bundled gadget, else to the one that started first, else by slot order.

## Direction (Jakob, 2026-11-21)

Keep this todo. Users should be able to settle overlaps between gadgets themselves, for prefixes and other gadget-specific triggers several gadgets can claim. Jakob's idea, possibly the real solution: a gadget's prefix is only a default, and the user can override it in Settings with another prefix, with a collision check when they set it. Whether that replaces an ordering, and how much it costs, is open; work it out as a proposal and discuss it with Jakob before implementing.

## Context

Decided during calculator gadget planning: only the calculator used `InlineUI`, so first-wins was enough until a second inline-capable gadget exists.
