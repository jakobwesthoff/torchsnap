---
title: "Let gadgets publish their catalog entries instead of the host asking per keystroke"
kind: refactor
component: gadget-host
status: blocked
origin: discussion
tags: [gpui-rewrite, api-design, performance, migration]
---
# Let gadgets publish their catalog entries instead of the host asking per keystroke

Step R4 of the gadget UI and API plan. A gadget's always-on entries (its catalog) are fetched today by calling the guest's `search.entries` for every keystroke: `GadgetHost::search_catalogs_static` in `crates/torchsnap-core/src/gadget_host.rs` calls each gadget's `entries()` in turn, and `WasmGadgetBridge::entries` in `crates/torchsnap-core/src/wasm/bridge.rs` runs the guest call. Since step R3 (branch `rw-r3async`) the bridge keeps the last good list (`last_entries`) and answers it without a guest call while a lane call has run longer than `busy_times.entries` (250 ms), so a stuck lane no longer stalls the catalog; every other keystroke still calls the guest. This step turns the catalog into published data: the gadget calls the imported `catalog.publish(entries)` when its catalog changes, the host keeps the list and matches it against every query itself, and `search.entries` leaves the WIT. A slow or hostile `entries()` can then no longer stall the catalog of every gadget on every keystroke. Architecture: `plans/gadget-ui2/architecture.md in the GPUI rewrite logbook`, sections 10.3, 13, 14.2 (R4), 14.3 item 4 and 15.

## Scope

- WIT (`torchsnap:gadget` next minor, lockstep), from architecture 13:

  ```wit
  /// Imported. Ungated. The gadget's always-on entries (R4).
  interface catalog {
    use tree.{tree};
    /// Replaces the published entries: a `ts.results` tree of `ts.item` nodes.
    /// The host matches them against every query itself.
    publish: func(entries: tree);
  }
  ```

  `search.entries` is removed. The `tree` interface and the `ts.results` and `ts.item` kinds come from U3 and R5. `catalog` joins the ungated names of the interface gate (`crates/torchsnap-core/src/wasm/interface_gate.rs`).
- Host: keep each gadget's published entries (replaced as a whole on each `publish`, dropped when the gadget is disabled or removed), validate the tree with `Caps::HOST`, and match it against each query in the place `search_catalogs_static` does today, with the same scoring and frecency handling. The published list is matched on the host, never by a guest call per keystroke.
- SDK (`gadgets/gadget-sdk/src/`): a way to publish the entries from gadget code, encoding `ui::item` values into the tree. The architecture names `catalog.publish(entries)` and says a gadget publishes when its catalog changes (14.3); it does not specify the SDK function, when it is first called, or whether `Gadget::start` or `update` returns it. The implementer settles that in the SDK design and records it in the ADR.
- Gadgets: hello-world (`gadgets/hello-world/src/lib.rs`, `entries()` with its one "Say Hello" entry) and template (`gadgets/template/src/lib.rs`, `entries()`) are the two that have `entries` and migrate.
- R1 adds a hidden interim hook `catalog` on the SDK's `Gadget` trait (with `testing::catalog::<G>()`) so hello-world and template keep their entries (R1 plan G2, `plans/rw-r1state-plan.md` in the GPUI rewrite logbook). This step removes it in favour of publishing.
- Native gadgets keep their own `Gadget::entries` (core's trait, architecture 11.8, 15): system commands, system preferences and the clipboard in `crates/torchsnap-core/src/gadgets/`.

## Breaks

`torchsnap:gadget`'s next minor, lockstep; a gadget built against the previous minor stops loading. "Breaks" here means builds from outside the repository stop loading; none exist before U7 (Q31). The bundled gadgets, the workspace's other gadgets and the fixtures under `crates/torchsnap-core/tests/fixtures/` are rebuilt in lockstep in this step, which Q31 accepted for every 0.x minor.

## Decisions

- 2026-11-20, lead: the catalog is published data, not asked for per keystroke (14.3 item 4, L3 for the minor).
- 2026-11-20, lead: both packages stay at 0.x until U7, so removing `search.entries` is a minor (L3).

## Open questions

- A catalog that depends on the query: none is known (architecture 14.2, R4 "Leaves open"). Revisit if a gadget needs one.
- The SDK surface for publishing and when it is called (see Scope): not specified by the architecture.

The step's plan, `plans/rw-r4catalog-plan.md` in the GPUI rewrite logbook (reviewed 2026-11-20, ledger `plans/rw-r4catalog-ledger.md`), answers both for the implementation (D1: the SDK publishes after every export call that can change state, only when the encoded tree differs) and starts coding only after R3 and U3 with R5 have merged.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
- Depends on: [Show a gadget-drawn inline view above the results and give the calculator its answer back](01M7V7W0VK9W001NX91FQWVQM6-show-a-gadget-drawn-inline-view-above-the-results-and-give-the.md), the `tree` records, the model crate's validator and the `ts.item` encoding
- Depends on: [Carry search result rows as nodes of the open tree](01M7V7WTDKKR2X0YS0087QTB0Y-carry-search-result-rows-as-nodes-of-the-open-tree.md), the `ts.results` and `ts.item` kinds a catalog is published in
- Relates to: [Make catalog entries() calls concurrent or isolated](01KRXS5QBZPR4VFQ2DFYWQC56R-make-catalog-entries-calls-concurrent-or-isolated.md), this step removes its problem for WASM gadgets
