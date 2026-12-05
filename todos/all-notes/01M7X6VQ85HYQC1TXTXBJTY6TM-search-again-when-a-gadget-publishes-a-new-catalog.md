---
title: "Search again when a gadget publishes a new catalog"
kind: improvement
component: gadget-host
horizon: next
origin: review
tags: [gpui-rewrite, ux]
---
# Search again when a gadget publishes a new catalog

Raised in the plan review of step R4 on 2026-11-20 (plan `rw-r4catalog-plan.md` in the GPUI rewrite logbook, D7 and finding O9); re-read against the code on 2026-11-29. A gadget publishes its catalog entries and the host matches them against each query without calling the gadget. When a gadget publishes a new list while the launcher shows results, the change appears only at the next keystroke. The behaviour is still missing.

## Goal

A published catalog that changes the result list of the open query shows without another keystroke.

## Today

- `catalog.publish` (`crates/torchsnap-gadget-runtime/src/runtime/host/catalog.rs`) calls `PublishedCatalog::replace` (`crates/torchsnap-gadget-runtime/src/published_catalog.rs`) inside the guest call. `replace` bumps a generation per accepted list and tells nobody.
- The host matches the catalogs only in the first phase of a search, `GadgetHost::search_catalogs_static` (`crates/torchsnap-gadget-host/src/lib.rs`), which sends the `ResultSource::Catalog` batch.
- The refresh path that exists, the `rerun-query` effect through `RefreshGate` (`search_refresh.rs`) and `refresh_run`, runs one gadget's own `search` again and sends `Refreshed`. It never matches a catalog, so it does not cover this case. The old name `refresh_search` is gone.

## Proposal

When a catalog publish lands and a search is active, re-match the open query against the new catalog and send the changed rows as a `Refreshed` message for the catalog source, under the same rate limit (the 250 ms window of `RefreshGate`) and the same generation check (`entry_store.is_current`). The publish needs a way to tell the host which instance changed and its generation; today it has none.

## Decisions

- 2026-11-20, Jakob: file it and implement it in the running GPUI rewrite round.
