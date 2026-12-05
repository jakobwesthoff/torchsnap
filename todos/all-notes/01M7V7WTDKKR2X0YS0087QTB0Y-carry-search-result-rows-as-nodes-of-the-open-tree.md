---
title: "Carry search result rows as nodes of the open tree"
kind: refactor
component: gadget-host
status: blocked
origin: discussion
tags: [gpui-rewrite, api-design, migration]
---
# Carry search result rows as nodes of the open tree

Step R5 of the gadget UI and API plan. A search response's rows travel today as `list<scored-entry>` in the closed 0.3 `search` interface (`gadgets/gadget-sdk/wit/torchsnap-gadget.wit`, `scored-entry`, `entry-actions`, `search-response`). This step carries them in the same open tree as the inline view and later the views: the `results` field of the `search-response` record is a tree whose root is a `ts.results` node with one `ts.item` child per row, each with its `score`, and the host turns that tree into the launcher's rows. The inline and the rows then travel in one shape from the start and the closed `scored-entry` never grows. It lands together with U3 (the model crate, the `tree` interface and the validator are U3's), in the same lockstep minor, but is its own todo. Architecture: `plans/gadget-ui2/architecture.md in the GPUI rewrite logbook`, sections 3.2, 5.3, 9.2, 13 and 14.1 and 14.2 (R5).

## Scope

- Vocabulary (architecture 5.3, 5.4): the node kinds `ts.results` and `ts.item` and the item's properties (`title`, `subtitle`, `score`, highlights, keywords, icon, accessories, the six action slots as `action.<slot>.label` and `action.<slot>.command` properties), added to the vocabulary file and its conformance test from U3. Property names come from the vocabulary file; the architecture does not fix them.
- SDK: `ui::item(key, title)` and its modifiers encode into `ts.item` nodes and `Scored<M>` into the results tree root. The gadget-side source does not change here: every gadget's `search` already moved from `ScoredEntry` to `ui::item(..).scored(..)` with U1's builder (review change S2), so R5 brings no second source break. Only a rebuild.
- WIT: the `results` field of `search-response` (record, `torchsnap:gadget` next minor with U3) is `option<tree>`, where `none` means the gadget does not take part in this query and `some` replaces the rows it sent before for this query, an empty list removing them (architecture 11.3, 13).
- Core (`crates/torchsnap-core/src/`): the conversion of a validated result tree into the launcher's rows (`SourcedEntry`, `commands/types.rs`, and the entry store `entry_store.rs`); asset icon resolution for rows moves with it (`resolve_search_response_asset_icons` in `wasm/bindings.rs`); validation of the results tree with `Caps::HOST` (items per collection node 512, one-line text 256 graphemes, key 1 to 128 bytes, action payload 4 KiB; architecture 9.2). The 0.3 `scored-entry` conversion stays only until R6 removes `types`.
- Native gadgets keep core's `Gadget` trait and its row types (architecture 11.8); the conversion applies to WASM gadgets.

## Breaks

As part of U3's `torchsnap:gadget` minor, lockstep; no extra minor and no extra source change for gadgets. "Breaks" here means builds from outside the repository stop loading; none exist before U7 (Q31). The bundled gadgets, the workspace's other gadgets and the fixtures under `crates/torchsnap-core/tests/fixtures/` are rebuilt in lockstep in this step, which Q31 accepted for every 0.x minor.

## Decisions

- 2026-11-20, maintainer: a search result is always a row; a gadget may add one inline view beside its rows (3.2).
- 2026-11-20, lead: R5 lands with U3 so the inline and the rows travel in one shape from the start (14.1).
- 2026-11-20, lead: both packages stay at 0.x until U7, so this break is a minor (L3).

## Open questions

None for R5 in the architecture. One for the implementer to settle against the existing todo below: what `none` for `results` means for the launcher's eviction of the gadget's earlier rows. The architecture says `none` leaves the rows as they were and an empty list removes them; today `SearchResponse::Nothing` converts to an empty list in `wasm/bindings.rs`.

## Done when

- A WASM gadget's rows reach the launcher through a `ts.results` tree; the conversion yields the same rows (title, subtitle, icon, highlights, slots, score) as the 0.3 path did for the same gadget, shown by a test per bundled gadget that has results.
- Tests: `none` does not touch earlier rows, an empty list evicts them; malformed result trees (wrong root kind, a non-item child, missing title, too many items) are refused or repaired as the validator rules say, with a `gadget.ui` record; ties and merge by score are as today.
- The launcher looks and behaves as before for every bundled gadget. `just fullcycle` is green. No user-visible change, so no CHANGELOG entry.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
- Depends on: [Show a gadget-drawn inline view above the results and give the calculator its answer back](01M7V7W0VK9W001NX91FQWVQM6-show-a-gadget-drawn-inline-view-above-the-results-and-give-the.md)
- Relates to: [Report malformed gadget data and decide what a nothing answer means](01M7J5GGC8CC540VRZ64F9SYSM-report-malformed-gadget-data-and-decide-what-a-nothing-answer-means.md), the `none` versus empty list question and the conversion it touches
