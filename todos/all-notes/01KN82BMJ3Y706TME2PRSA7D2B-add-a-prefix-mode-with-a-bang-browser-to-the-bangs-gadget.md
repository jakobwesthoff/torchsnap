---
title: "Add a `!` prefix mode with a bang browser to the bangs gadget"
kind: feature
component: gadgets
tags: [ux]
---

# Add a `!` prefix mode with a bang browser to the bangs gadget

Typing `!` alone, or `!` with part of a trigger or service name, should open a bang browser in the bangs gadget: a launcher view that lists and searches the bangs, the way `:` opens the emoji picker. The browser is a launcher view (ADR 0005), like the calculator's view behind `=`.

## Behaviour

- `!` alone opens the bang browser:
  - recently and frequently used bangs (frecency-ranked) at the top,
  - a searchable list of all bangs,
  - grouping or filtering by category (the `category` column of the `bangs` table, `gadgets/app-torchsnap-bangs/migrations/001_init.sql`),
  - service name, trigger and domain per row, with the site's favicon.
- `!` followed by text narrows the list by trigger and service name (`!goo` shows Google, Google Maps and so on).
- Choosing a bang inserts it into the query or asks for the search terms.
- A complete `!g foo bar` still resolves to the single result row the gadget's `query` answers today.

## How it fits the new gadget API

- The browser is a `View` with `const PREFIX: Option<&str> = Some("!")` (sections 3.1 and 11.4 of the gadget UI architecture document attached to the todo "Finish the declarative gadget API and gadget UI rebuild"). The host routes a view prefix without calling `query`, so the resolution of a complete `!g foo bar` has to come from the view (a row for the resolved URL) or from a rule that hands a query with a known trigger and search terms back to `query`; decide this while building it.
- `ui::Matcher` (`gadgets/gadget-ui/src/matcher.rs`) gives the nucleo matching on trigger and service name. The gadget scores and filters its entries with it itself, as the emoji picker does (`gadgets/app-torchsnap-emoji-picker/src/lib.rs`).
- Frecency is in place: the result row is built by `url_row` in `gadgets/app-torchsnap-bangs/src/lib.rs`, called from `query`.
- Favicons: `website_metadata::favicon_or` answers from the host's cache, as the result row does.
- The demo prefix of hello-world also claims `!`; see `01KWH1GBEW1FXHC5PA8V3SDA6C-stop-the-hello-world-prefix-from-shadowing-bang-queries.md`.
