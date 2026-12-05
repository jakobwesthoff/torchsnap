---
title: "Put the selected calculator history entry into the search field again, as the Tauri version did"
kind: feature
component: gadgets
status: needs-discussion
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

## To discuss

- Whether the field may show a text other than the query the view filters by (a display-only text from the gadget, cleared when the user types), what that means for the cursor, Escape and the match highlights, and whether the host or the gadget owns it.
- Whether the gadget hears selection changes, or the host fills the field from the selected row on its own (an entry flag such as "fill the query when selected").
- Alternatives: a key (for example Tab or → on a history row) that puts the entry into the field on purpose, which needs no display-only text.
- How it fits other views that might want the same (clipboard history, bangs).

## Decisions

- Jakob, 2026-12-01 (chat): we should do that again; file a todo to discuss how and whether it is cleanly possible, and queue it.
