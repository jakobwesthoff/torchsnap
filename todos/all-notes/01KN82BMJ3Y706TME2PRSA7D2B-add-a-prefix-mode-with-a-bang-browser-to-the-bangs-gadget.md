---
title: "Add a `!` prefix mode with a bang browser to the bangs gadget"
kind: feature
component: gadgets
status: blocked
tags: [ux]
---

# Add a `!` prefix mode with a bang browser to the bangs gadget

Typing `!` alone, or `!` with part of a trigger or service name, should open a bang browser in the bangs gadget: a launcher view that lists and searches the bangs, the way `:` opens the emoji picker. The browser is a launcher view, which step U4 of the gadget API plan brings, so this waits for it.

## Behaviour

- `!` alone opens the bang browser:
  - recently and frequently used bangs (frecency-ranked) at the top,
  - a searchable list of all bangs,
  - grouping or filtering by category (the `category` column of the `bangs` table, `gadgets/bangs/migrations/001_init.sql`),
  - service name, trigger and domain per row, with the site's favicon.
- `!` followed by text narrows the list by trigger and service name (`!goo` shows Google, Google Maps and so on).
- Choosing a bang inserts it into the query or asks for the search terms.
- A complete `!g foo bar` still resolves to the single result row the gadget's `search` answers today.

## How it fits the new gadget API

- The browser is a `View` with `const PREFIX: Option<&str> = Some("!")` (architecture section 3.1 and 11.4 in the logbook's `plans/gadget-ui2/architecture.md`). The host routes a view prefix without calling `search`, so the resolution of a complete `!g foo bar` has to come from the view (a row for the resolved URL) or from a rule that hands a query with a known trigger and search terms back to `search`; decide this while building it.
- `.filter_matcher()` on the list (4.3) gives the nucleo matching on trigger and service name that the emoji picker uses, without the gadget filtering itself.
- Frecency is in place: the result row's key is `!<trigger>` (`url_row` in `search`, `gadgets/bangs/src/lib.rs`).
- Favicons: `website_metadata::favicon_or` answers from the host's cache, as the result row does.
- The demo prefix of hello-world also claims `!`; see the related todo.

## Relations

- Depends on: [Add launcher views with lists driven by gadget sessions](01M7V7QKZ85R1RE17W56QA63AQ-add-launcher-views-with-lists-driven-by-gadget-sessions.md)
