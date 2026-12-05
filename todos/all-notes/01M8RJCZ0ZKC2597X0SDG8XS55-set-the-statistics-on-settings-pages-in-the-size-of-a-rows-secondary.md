---
title: "Set the statistics on settings pages in the size of a row's secondary line"
kind: improvement
component: ui
horizon: next
origin: discussion
tags: [ux, rendering, gpui-rewrite]
---
# Set the statistics on settings pages in the size of a row's secondary line

Jakob, 2026-12-01, using the rewrite on the Mac: the statistics on settings pages (Website Metadata, the bangs gadget's database, Calculator, Clipboard) sat without padding and in the wrong fonts. The padding is fixed: a `Section` owns the content inset of its children (ADR 0113, branch `section-inset`), so the statistics stand in the same 16/10 frame as the rows. What remains is the size of the text.

## Screenshots that started it

- [Website Metadata](_assets/01M8RJCZ0ZKC2597X0SDG8XS55-set-the-statistics-on-settings-pages-in-the-size-of-a-rows-secondary/stats-1.png) and [Bangs](_assets/01M8RJCZ0ZKC2597X0SDG8XS55-set-the-statistics-on-settings-pages-in-the-size-of-a-rows-secondary/stats-2.png), Mac, dark.

## Decided (asqr rounds 103 and 118)

- The kit's `facts` (`gadgets/ui-kit/src/components/facts.rs`) sets label and value in `TextSize::Base` today, the label in the secondary colour; next to the rows it reads as a second set of titles. A settings row's secondary line is `Sm` (`crates/torchsnap-ui/src/layout/row.rs`); measured on a picture, a row description and a fact label in `Sm` are both 18 px high, in `Base` 21 px.
- `facts` takes its base size as a **third parameter**, `facts(facts, layout, size)` (option B of round 118; no second function, no props struct). Inner sizes derive from it: in rows, label and value take `size`; in cells, the label is one caption step smaller (`Base` gives `Sm` as today, `Sm` gives `Xs`). Colours stay.
- The statistics of settings pages use `Sm`, through one kit constant (for example `STATS_TEXT_SIZE`), used by the host's `stats_tree` (`crates/torchsnap-app/src/windows/settings/pages/host_pages.rs`), the SDK's stats reply (`StatsReply::into_tree`) and the clipboard's stats; the launcher's views pass `Base` and look unchanged.
- A prototype of this existed (logbook `design/round-103/pictures-stats/`, `facts_sized` variant) and showed the launcher pictures unchanged.

## What to build

The parameter and the constant as above, the 11 call sites, tests for the derived sizes, the Linux references of the stats scene (`settings-stats-*`) and of the stats pages, docs for `facts` (`docs/api/gadget-development.md`, the docs site), a CHANGELOG entry.
