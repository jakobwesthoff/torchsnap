---
title: "Rename the WIT `search` function to `query`"
kind: improvement
component: gadget-sdk
status: needs-discussion
tags: [api-design]
---
# Rename the WIT `search` function to `query`

The WIT `search` interface of `torchsnap:gadget` holds the function `search`, so the function name repeats the interface name (`search::search`). When this todo was filed the interface also held the catalog's `entries` and `execute`, and the name blurred the catalog and query modes. The gadget API rebuild is removing those two, which leaves only the name collision. Whether a rename is still worth a breaking change before the 1.0 promise is for Jakob to decide.

## Today (checked 2026-11-20 on R3's branch `rw-r3async`, `torchsnap:gadget@0.5.0`)

- `interface search` in `gadgets/gadget-sdk/wit/torchsnap-gadget.wit` holds `entries`, `search` and `execute`, and the records `catalog-entry`, `scored-entry` and the variant `search-response`.
- The rebuild removed `entries` in step R4 (the published catalog) and `execute` in step R6; R5 with U3 makes `search-response` a record of a results tree and an inline tree. The target world of the architecture (logbook `plans/gadget-ui2/architecture.md`, section 13) keeps `interface search { search: func(query, matched-prefix) -> search-response }` for 1.0.
- Gadget authors do not see the name: they implement `Gadget::search` and `define_gadget!` wires the export (`gadgets/gadget-sdk/src/adapter.rs`). The generated `SearchGuest` and the host's bindings in `crates/torchsnap-core/src/wasm/` are what a rename touches.

## Question for Jakob

Rename the function (`search::query`) or the interface (`query`) in one of the 0.x minors the rebuild already breaks, so it lands before step U7 makes both packages 1.0.0 and additive only? Or drop the rename, since after R4 and R6 the interface holds the one function and authors never see the WIT name? After U7 a rename is a breaking change and waits for a 2.0.

## Affected code if it goes ahead

The WIT definition, the SDK's generated bindings and `adapter.rs`, the host's bindings and calls in `crates/torchsnap-core/src/wasm/` (`bindings.rs`, `bridge.rs`, `runtime/instance.rs`), every fixture, and the docs that name the export. Done in the same lockstep minor as another WIT change, it costs no extra rebuild.
