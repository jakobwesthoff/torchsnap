---
title: "Use the kit's Slot and Icon in the host without twins and without wildcard arms for a later model crate"
kind: refactor
component: gadget-host
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, api-design]
---
# Use the kit's Slot and Icon in the host without twins and without wildcard arms for a later model crate

The kit marks its wire enums `#[non_exhaustive]` (`Icon`, `Slot`, the
structs `Action` and `Actions`, and in `gadget-ui` `Effect`, `Event` and
others). The host is built in the same workspace from the same commit,
and a gadget for a newer API is refused at load, so "a variant a later
model crate adds" cannot reach the host. Yet the host matches on these
enums with wildcard arms for exactly that case, and keeps its own twins
of `Slot` and `Icon` with fallible conversions. The wildcard arms also
cost the one protection that matters: when the kit gains a slot or an
icon kind, the host compiles and silently drops it instead of failing
to build where it must be handled.

## Finding

- `#[non_exhaustive]`: `gadgets/ui-kit/src/icon.rs` line 10 (`Icon`),
  `gadgets/ui-kit/src/actions.rs` lines 31, 94, 130 (`Action`, `Slot`,
  `Actions`); in `gadgets/gadget-ui/src/` also `Effect`, `Event`,
  `SubEntry`, `TaskKind`, `TaskWork` and several structs (`cmd.rs`,
  `view.rs`, `item.rs`, `sub.rs`).
- Wildcard arms with the "later model crate" reason (`rg -i 'later
  model crate|newer than the host'`):
  `crates/torchsnap-gadget-runtime/src/ui_tree.rs` lines 85 to 97
  (`entry_icon`, `_ => return None`),
  `crates/torchsnap-app/src/windows/launcher/view_owner.rs` line 237,
  `crates/torchsnap-host-api/src/views/native.rs` lines 229 and 642,
  `crates/torchsnap-host-api/src/commands/types.rs` line 139,
  `gadgets/gadget-sdk/src/effects.rs` lines 61 and 83,
  `gadgets/gadget-sdk/src/executor.rs` line 180.
- Twins: `torchsnap_host_api::commands::types::Slot` (`types.rs` lines
  110 to 122, the same six variants, serde `camelCase`) with `From` into
  the kit's and `TryFrom` back whose error is "a slot a later model crate
  adds" (lines 124 to 155); re-exported as `ActionSlot` in the app
  (`crates/torchsnap-app/src/ports/launcher.rs` line 24), converted with
  `try_from(slot).ok()?` in `windows/launcher/view.rs` line 458 and
  `view_owner.rs` line 238. `EntryIcon` (`types.rs` lines 346 to 363)
  has the kit `Icon`'s five variants; its `AssetIcon` holds a resolved
  absolute path after the gate (`ui_tree.rs` `gate_icon`), a real
  difference in meaning.
- The naming survey (`design/naming-survey/findings.md`, finding 3)
  lists host twins of the UI controls' enums (`TextStep`, `TimeStyle`,
  `ButtonVariant`, `ControlSize`; all but `ButtonVariant` became the kit's
  types on 2026-11-30), not these.

## Why it is worth less than it costs

`#[non_exhaustive]` serves semver for a crate whose users build against
released minors. Before 1.0 a new minor of the gadget API is a hard cut
(the ADR on hard cuts before 1.0; ADR 96 after the renumbering, "evolve
the gadget interfaces"), so a gadget author recompiles anyway, and
inside the workspace it serves nothing. It costs the wildcard arms, a
twin enum with two conversions, an `ActionSlot` alias and the
`try_from(..).ok()?` at each use, and it turns "new variant not handled"
from a build error into a silent drop.

## Proposal

- Drop `#[non_exhaustive]` from the kit's and `gadget-ui`'s wire types
  until 1.0, and the wildcard arms with it; the compiler then lists every
  site a new variant must reach.
- The host uses `torchsnap_ui_kit::Slot` directly: drop host-api's `Slot`,
  its conversions and the `ActionSlot` alias (its serde `camelCase` names
  go with the Tauri-IPC serialization, see the todo
  `01M8MJNZD74PVHM161DHRJ0SH1-remove-the-json-serialization-the-host-types-kept-from-the-tauri-ipc.md`).
- `EntryIcon`: keep the meaning "an icon that passed the gate" as a
  newtype around the kit's `Icon` (`GatedIcon(Icon)`, constructed only
  by the gate) instead of a second enum, or keep the enum and drop only
  its wildcard conversion.

What is lost: after 1.0 the attribute comes back for the gadget-facing
types, as semver then needs it; that is a decision for the 1.0 release.

## Effort and risk

Small to medium. Mechanical; the compiler finds every site. Check the
released-API check (`gadgets/released-api/`), which may record the
attribute, and the SDK docs that tell authors to write a wildcard arm.

## To assess

- Is dropping the attribute before 1.0 compatible with how the
  released-API check compares the SDK's public types?
- `EntryIcon` as a newtype or as it is?

Found by Opus in the review of 2026-11-29 (rendering).

## Decision

Jakob, 2026-11-29 night: done with step N1d of the naming plan
(logbook `design/naming-refactor/plan.md`), as an obvious case of the
renaming and doubled names that plan handles.

## Lead's pre-assessment (2026-11-30)

- Verdict: planned. Folded into naming plan step N1d. Not counted again here.
