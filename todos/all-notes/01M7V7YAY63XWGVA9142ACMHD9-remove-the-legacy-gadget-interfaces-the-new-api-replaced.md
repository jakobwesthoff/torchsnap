---
title: "Remove the legacy gadget interfaces the new API replaced"
kind: refactor
component: gadget-sdk
status: blocked
origin: discussion
tags: [gpui-rewrite, api-design, migration]
---
# Remove the legacy gadget interfaces the new API replaced

Step R6 of the gadget UI and API plan. R1 to R5 give every gadget the `Gadget` trait, the `gadget-events` export, the open tree for results and the published catalog. The 0.3 interfaces they replaced are still in the WIT then: `types`, `setting-events`, `shortcuts`, `messaging`, `tasks` and `search.execute`, plus the deprecated SDK traits. This step deletes them, so the views of U4 land in the target world of architecture section 13 and the 1.0 promise of U7 carries no legacy interface. Architecture: `plans/gadget-ui2/architecture.md in the GPUI rewrite logbook`, sections 10.3, 13 and 14.2 (R6).

## Scope

- WIT (`torchsnap:gadget`, `gadgets/gadget-sdk/wit/torchsnap-gadget.wit`): drop `types` (icons and action slots are tree properties by then), `setting-events`, `shortcuts`, `messaging`, `tasks` and `search.execute` (actions arrive through `gadget-events.action`, `settings-action`, `setting-changed`, `shortcut` and `scheduled`). The world is section 13's without `ui` and `ui-host`.
- Host (`crates/torchsnap-core/src/`): remove the calls and conversions for the removed exports (`handle_message`, `execute`, `run_task`, `on-setting-changed`, `shortcut-pressed` in `wasm/bridge.rs`, `wasm/runtime/instance.rs`, `gadget_host.rs`), the 0.3 `scored-entry` conversion R5 kept (`wasm/bindings.rs`), and the interface gate entries for the removed names.
- SDK (`gadgets/gadget-sdk/src/`): remove the deprecated `Lifecycle`, `Search`, `Messaging` and `TasksGuest` traits and their forwarding, `ScoredEntry`, `PostAction`, `impl_noop_messaging!` and `impl_noop_tasks!` (`lib.rs`, `lifecycle.rs`, `search.rs`, `messaging.rs`).
- SDK, R1's interim pieces: `define_legacy_gadget!` (the old `define_gadget!` form), the `handle_message` hook and `testing::message` if R2 left them for zerotier, and the mapping of a `Cmd::show_message` from an action's `update` to the `Err` of `execute` (R1 plan G9; from here the message travels as an effect).
- Gadgets: zerotier's `Messaging` impl (`gadgets/zerotier/src/lib.rs`, the handlers for its former views, `forget` and the like) goes, or moves into a view once views exist. The other gadgets already use only the new traits.
- Manifest: `[gadget] prefixes` is removed (`crates/torchsnap-core/src/wasm/manifest/mod.rs`, the manifest parser and its tests, the gadget manifests under `gadgets/*/manifest.toml`, the template's comments); the host reads prefixes only from `describe` (R3). The list of bundled prefixes that U1's prefix rules check against (`gadget_loader.rs`, `prefix_context_for` and the bundled-prefix list) is filled from the bundled gadgets' manifests today; once manifests carry no prefixes, it needs a source that does not depend on manifests or on which gadgets run (for example the prefixes the bundled gadgets reported by `describe`, kept with the bundle, or a list generated at build time).
- Core's `GadgetResponse` variants `CustomUI` and `InlineUI` and the types `GadgetViewRef` and `ViewKind` (`crates/torchsnap-core/src/commands/types.rs`, their users in `gadget_host.rs` and the app's `SearchMessage` fields). From U1's 0.4 WIT on no WASM gadget can produce them; check first whether a native gadget still does. If U3 already replaced the `InlineUI` path, only the rest remains here.
- Fixtures under `crates/torchsnap-core/tests/fixtures/` are rebuilt (`just build-test-fixtures`), except `old-api-gadget`, which stays at 0.3 on purpose as the refusal test (architecture 14.2, U1).

## Breaks

`torchsnap:gadget`'s next minor, lockstep; a gadget built against the previous minor stops loading. "Breaks" here means builds from outside the repository stop loading; none exist before U7 (Q31). The bundled gadgets, the workspace's other gadgets and the fixtures under `crates/torchsnap-core/tests/fixtures/` are rebuilt in lockstep in this step, which Q31 accepted for every 0.x minor.

## Decisions

- 2026-11-20, Jakob: `[gadget] prefixes` is removed from the manifest; search prefixes come from code (`Gadget::PREFIXES`, reported by R3's `describe`).
- 2026-11-20, lead: remove the replaced interfaces before views are built and before the 1.0 promise; under the "UI first" order this step would fall after U7 and become a 2.0 (14.1, open point O3).
- 2026-11-20, lead: both packages stay at 0.x until U7, so this removal is a minor (L3).
- 2026-11-20, lead: the removal of core's `GadgetResponse` UI variants (U1 plan item D12c) moved from U1 to this step, because the app's `SearchMessage` fields still read them.

## Open questions

None in the architecture for R6. The order of the steps (O3) is the plan's open point and decides whether this step comes before U4 or after U7.

## Done when

- None of the six interfaces appears in the WIT, the host, the SDK or any gadget or fixture; the gate refuses a component that still imports or exports one with the ADR 0093 wording; `old-api-gadget` is still refused.
- Every bundled gadget loads, searches, runs its actions, settings actions and shortcuts and scheduled tasks through `gadget-events`; the existing host tests for those paths pass against the new calls.
- Zerotier loses nothing a user can see today.
- `just fullcycle` is green. No user-visible change, so no CHANGELOG entry.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
- Depends on: [Run settings actions and stats through the Gadget trait instead of messaging](01M7V7RFVWABPB82E159YNX5WN-run-settings-actions-and-stats-through-the-gadget-trait-instead-of.md)
- Depends on: [Add async work and subscriptions at gadget scope and remove the blocking imports](01M7V7SY82HR2026EYVXNQ19X6-add-async-work-and-subscriptions-at-gadget-scope-and-remove-the.md)
- Depends on: [Let gadgets publish their catalog entries instead of the host asking per keystroke](01M7V7XKJW422MMF75WCVQEPK5-let-gadgets-publish-their-catalog-entries-instead-of-the-host-asking.md)
- Depends on: [Show a gadget-drawn inline view above the results and give the calculator its answer back](01M7V7W0VK9W001NX91FQWVQM6-show-a-gadget-drawn-inline-view-above-the-results-and-give-the.md)
