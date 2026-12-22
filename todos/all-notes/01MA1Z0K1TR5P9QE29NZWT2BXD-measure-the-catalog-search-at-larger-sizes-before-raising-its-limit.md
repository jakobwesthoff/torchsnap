---
title: "Measure the catalog search at larger sizes before raising its limit"
kind: investigation
component: gadget-host
status: blocked
origin: discussion
tags: [performance, api-design]
---
# Measure the catalog search at larger sizes before raising its limit

Raised on 2026-12-17: is a catalog limit of 2 000 too small, is there a
reason for it, and would a catalog-only limit make things much more
complex? The limit a catalog hits is 512 entries, not 2 000, no reason for
either number is recorded, and nothing has been measured. Decided on
2026-12-17: measure first, and if the limit goes up, the catalog gets caps
of its own.

## Today

- `MAX_TREE_NODES = 2_000` (`gadgets/gadget-ui/src/limits.rs`) caps the
  nodes of every tree. A catalog entry counts as one node, plus one for the
  root.
- The binding cap is `Caps::HOST.items` = `MAX_LIST_ITEMS` =
  `MAX_LIST_ROWS` = 512 (`gadgets/gadget-ui-host/src/report.rs`,
  `gadgets/ui-kit/src/check.rs`). The host refuses more
  (`gadgets/gadget-ui-host/src/rows.rs`); the SDK cuts the list to 512
  before sending (`gadgets/gadget-ui/src/encode.rs`) and warns
  (`gadgets/gadget-sdk/src/catalog.rs`).
- The same `Caps::HOST` also caps the whole tree at 512 KiB of text and
  16 384 list elements. It checks search answers, catalogs and views
  alike; 512 is also the row cap of a search answer and the excerpt size
  of virtual lists. ADR 46 says a catalog is checked like the rows of a
  search answer (it still says 2 MiB of text; the code has 512 KiB).
- No commit or ADR (35, 46) gives a reason for 2 000 or 512. Only the text
  cap is justified, by a frame-layout measurement for views
  (`report.rs`).
- No benchmark of the catalog path exists on main. One measurement over
  240 apps: 64 µs for "Safari", 198 µs for "set", 418 µs for "s".

## What grows with the catalog

- Every keystroke without a prefix scans every entry in
  `search_catalogs_static` (`crates/torchsnap-gadget-host/src/lib.rs`) and
  sends every hit to the launcher, uncapped.
- Every catalog change sends the whole list across WIT, without a diff,
  and the host validates it inside the guest call.
- At 10 000 entries, 512 KiB of text leaves about 52 bytes per entry, so
  raising the entry cap alone changes little.

## Plan

1. A benchmark of `search_catalogs_static` with synthetic catalogs of
   512, 5 000 and 20 000 entries, for one-letter and longer queries, on
   the code with `ui::Matcher`.
2. Decide a new limit from the numbers, or keep 512.
3. If it goes up: a catalog `Caps` value with its own entries, nodes,
   text and list elements; a separate cut in `encode_catalog`;
   `validate_catalog` and the SDK's test fakes on the new caps; the WIT
   doc comment that names 512; docs in this repository and in
   torchsnap-docs; a new ADR that amends ADR 46.

## Relations

- Depends on: [Match catalog entries with ui::Matcher instead of the host's own nucleo code](01M9X8SWCBDF128Q3MZEQRFBSH-match-catalog-entries-with-ui-matcher-instead-of-the-hosts-own-nucleo.md)
