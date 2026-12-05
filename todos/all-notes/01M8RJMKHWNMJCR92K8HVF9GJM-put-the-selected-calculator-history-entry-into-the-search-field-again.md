---
title: "Put the selected calculator history entry into the search field again, as the Tauri version did"
kind: feature
component: gadgets
horizon: next
origin: discussion
tags: [ux, gpui-rewrite]
---
# Put the selected calculator history entry into the search field again, as the Tauri version did

Jakob, 2026-12-01: in the Tauri version, moving the selection onto an entry of the calculator's history (the view behind `=`) put that entry's expression into the search field, so it could be edited or reused; the rewrite does not. Bring it back, after a discussion of whether and how that is cleanly possible.

## How the Tauri version did it

`gadgets/calculator/frontend/src/views/CalculatorView.tsx` on `main` (read 2026-12-01): a React effect on the selected index called the launcher's `setDisplayQuery(matchedPrefix + entry.title)` for a history row and put the user's own query back (`originalQuery`) when the selection returned to row 0, the live result. The view kept filtering its history by `originalQuery`, not by what the field showed: `setDisplayQuery` changed only what the field displayed.

## What the rewrite has

- The calculator view (`gadgets/calculator/src/lib.rs`, `CalcView`) filters its history by the query (`ui::filter_list(&self.history, &self.query)`); Enter and Cmd+C copy a row, Cmd+Enter opens the entry view.
- The WIT has a `set-query(string)` effect (`Cmd::set_query`, `gadgets/gadget-ui/src/cmd.rs`), which replaces the query itself. Used on selection it would re-filter the history by the selected entry and the list would collapse to that entry; there is no "show this in the field without searching for it".

## What to build

- `query_preview: Option<Line>` (or the kit's text type for one line) on `ActionableProps` in `gadgets/ui-kit/src/primitives.rs`, snake_case in the JSON, absent when unset; the builders in `gadgets/gadget-ui` get a `.query_preview(...)`.
- The host's launcher field: while the selected entry has a `query_preview`, the field shows it in place of the user's query without a `query-changed`; the cursor stands at its end. The first edit makes the shown text the query (one `query-changed` with the edited text). Selecting an entry without a preview, going back to the first row, or Escape brings the user's own query back (Escape then keeps its usual steps). Match highlights follow the user's query, not the preview.
- The calculator's history rows carry their expression; the emoji picker's cells carry their shortcode.
- Tests for each rule above (host side), the kit's JSON round trip, the two gadgets; the gadget API docs (torchsnap-docs, the `actionable` page) and the ADR that describes the launcher field if one does.

## Decisions

- Jakob, 2026-12-01 (chat): we should do that again; file a todo to discuss how and whether it is cleanly possible, and queue it.
- Jakob, 2026-12-01 (asqr round 110): the host shows a preview in the field, declared per selectable entry; typing continues at the end of the shown text (cursor at the end), and the text becomes the real query; back on the first row or Escape restores the user's own query.
- Jakob, 2026-12-01 (asqr round 111): a new optional field on the kit's `actionable` primitive (`ActionableProps` in `gadgets/ui-kit/src/primitives.rs`), so it works in every view (lists, grids, search result rows); an effect driven by `selection-changed` only later, if a gadget needs a computed text. First users: the calculator's history and the emoji picker (the shortcode). Name: `query_preview` (Jakob, asqr round 112, from ten proposals).
