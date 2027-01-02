---
title: "Draw the search results with the list a view uses instead of a second list in the launcher"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, ux]
---
# Draw the search results with the list a view uses instead of a second list in the launcher

The launcher holds two implementations of "a list of entries the user selects, scrolls and runs": one for the search results, ported from the React launcher, and one for a gadget's view, built on the primitive renderer. Each has its own selection state, wheel handling, scrollbar source, pointer rule, paging, dwell and confirmation target, and nearly every handler of the launcher starts with `if self.view.is_some()`. The two already behave differently under the pointer. Drawing the results as a host tree with a `virtual_list` would leave one implementation.

## Changes a decision

Only the whole proposal does. The smaller step (one tree per page) changes none.

- ADR 35 (Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results) puts the inline view "in its own frame above the result list and not part of it", and lets the page's rows give room to the frame's measured height. That kept a gadget's frame apart from the rows. It costs the measuring, a page size that changes with it and a selection that walks over two things.
- ADR 49 (Let the layout engine size everything drawn inside the window) names the result list's page size as one of the numbers that stay computed in code, and `page_rows` is on the allowlist of `crates/torchsnap-architecture/tests/architecture/geometry.rs` for it.
- An amending ADR would say that the results take the room the inline view leaves, as a view's list does, and whether the inline view is a header of the list or a stop before it. Lost would be a page of rows known before layout, so the first frame needs a check for flicker. The rules on score, permission, serial and the 400 ms stay.

I would change these decisions only for the whole. The smaller step brings part of the gain without them.

## Finding

The result list's own machinery, in `crates/torchsnap-app/src/windows/launcher/` unless noted:

- `results.rs` (339 lines): `ListState` with the 8-row window (`visible`, `move_by`, `wheel`, `scroll`, `follow`, `set_page_size`, lines 91 to 235), `HoverGate` (241 to 276), `rows_in` and `page_target` (283 to 323).
- `results_panel.rs` (377 lines): `ResultsPanel`, the `ResultRows` scroll source that turns scrollbar offsets back into rows (44 to 69), one `ResultRow` built per visible row with its own pointer and click listeners (121 to 156).
- `windows/launcher/parts/result_row.rs` (223 lines): each row is its own `TreeElement` over a one-entry tree with its own `RowOwner`, so a page of results is eight trees and eight owners.
- `mod.rs`: `list`, `row_steps`, `hover`, `stop: Stop`, `user_moved`, `rows_changed_at`, `inline_changed_at`, `remembered_row` (lines 339 to 388); `on_scroll` and `scroll_rows` (1242 to 1260); `page_rows`, `apply_card_height`, `inline_height`, `measured_inline` (1414 to 1504); `same_row`, `Runnable`, `Address` (158 to 270).
- `actions.rs`: `move_selection` and `page_selection` (287 to 344) beside `move_view_selection`.
- `confirm.rs`: `ConfirmTarget::Row` beside `ConfirmTarget::ViewActionable`.

The view's machinery for the same jobs: `torchsnap_ui::primitive::keyboard::Keyboard` (selection by key, reveal generations), `primitive/collection.rs` and `primitive/lines.rs` (rows, wheel steps, scrollbar, rest), `views/keyboard.rs`, `view.rs` (`in_dwell`, `point_view`, `run_view_slot`).

Branches on which of the two shows: `actions.rs` 275, 366; `mod.rs` 1545, 1606, 1620, 1635; `view_panel.rs`/`results_panel.rs` footers; `request_visible_icons` (1747 to 1773) gathers icons three ways.

The pointer rule is the same in both since 2026-11-29: the result list selects under the pointer only when the pointer arrives on a row by a real move (`HoverGate::follows`, `results.rs`), so a key press is not undone by a tiny move inside the row, and `Launcher::point_view` (`view.rs:970`) now asks a `HoverGate<String>` the same way. Before that fix a view selected on every mouse move over an actionable.

## Why it is worth less than it costs

Two list implementations exist because the result list was ported first, from React, and the views came later with the primitives. Nothing about a result row needs its own list: it is drawn with the kit's `list_entry` already, 56 points high, selected by key. The cost is about 900 lines of product code for the result side, its tests (`results_tests.rs`, `row_confirm_tests.rs` 512 lines, large parts of `tests.rs` and `inline_tests.rs`), and the rule that every launcher feature is built and tested twice: the dwell, the confirmation, the footer, the active option for assistive technology, the icons.

## Proposal

Build the results as one host tree per search state and draw it through the renderer with the launcher as its owner:

- a `virtual_list` of `list_entry` rows keyed by `source/id`, all rows sent (no excerpt is needed in the host), with the launcher's own action type as `A`;
- the selection, paging, wheel and scrollbar come from `Keyboard`, `collection.rs` and `lines.rs`; `ListState`, `ResultRows`, `ResultRow`, `RowOwner`, `row_steps` and `page_target` go;
- one pointer rule for both: both already use `HoverGate` (a view since 2026-11-29); with one list the gate lives in one place;
- one dwell and one confirmation target, as a result row is then an actionable of a tree.

What does not fit yet, and must be designed first:

- The inline view sits above the rows and is one step of the same Up and Down walk. `Keyboard` moves inside one stop only, so "Up from row 0 reaches the inline view" needs either the inline as a header item of the list (a `virtual_list` row of another height, which the fixed row height forbids today) or a rule that two stops can be one arrow walk.
- The card is as high as its rows up to a page, and the page shrinks by the inline view's measured height (`page_rows`). A list sized by its content with a maximum height has to give the same card.
- "The selection follows the best answer until the user moved" (`user_moved`, `keep_entry_after_merge`) is a result rule that `Keyboard::settle` does not have; it has `reset` and the selected key.

A smaller step if the whole is too much: keep `ListState` but draw the page as one tree (one `TreeElement`, one owner) instead of eight, and share `HoverGate` with the view.

What it loses: the result list is today plain data and arithmetic with no dependence on the last frame's layout; a list on the renderer reads its viewport from the frame before. The first frame of a result list must not flicker for that.

## Effort and risk

Large. It touches the launcher's core path and most of its tests. Pixels of the result list must stay (the visual references of the launcher). Do it only together with a decision on the inline view's place in the walk.

## To assess

- Is one list worth a redesign of the inline view's place, or is the smaller step (one tree per page, shared pointer rule) the right size?
- Does anything in the result list depend on being independent of layout (the control channel's snapshot, the tests' speed)?

Found by Fable in the review of 2026-11-29 (rendering).

## Also found by Opus

I reached the inline view's measuring after this todo landed. It adds a
cost the todo does not list, which the one-list design would remove as
well:

- The inline frame's height is read back from the layout
  (`results_panel.rs` line 228, `InlineFrame::on_measure`, calls
  `Launcher::measured_inline`), kept as `InlineMeasure { owner, key, height }`
  (`windows/launcher/mod.rs` lines 209 to 215), and turned into a page
  size: `inline_height` falls back to `MAX_CARD_HEIGHT` until the view is
  measured (lines 1417 to 1428), `page_rows` subtracts it from the card
  (1461 to 1478), `apply_card_height` sets the page (1501 to 1506), and a
  changed height redraws once more (1432 to 1449). `show_inline` drops a
  measure that belongs to another view (974 to 980).
- All of that exists because the result list is a page of whole rows
  sized by arithmetic: the launcher must know how many rows fit beside
  the inline frame before it draws them. A list that takes the room left
  in the card's column (flex grow, minimum height 0, as a view's
  `virtual_list` does) needs no measurement: the inline frame takes its
  height and the list shows what fits under it, in the same frame. That
  is the direction ADR 49 (let the layout engine size
  everything drawn inside the window) already took for views.
- So the inline view's place in the walk, which the todo names as the
  open design question, has a second reason to be settled: it decides
  whether the measuring goes too. If the inline view becomes a header
  item of the list, the list can no longer use one fixed row height,
  which the collection's arithmetic relies on; if it stays above the
  list as its own stop, the measuring still goes.

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Holds (line numbers drifted).
- Do now: the smaller step (draw a page as one tree with one owner instead of eight) and the pointer rule. The view ignores the pointer position (`Launcher::point_view` takes `_position`), so a key press in a view is undone by a tiny mouse move; file that as a bug of its own and fix it with the shared `HoverGate`.
- Later, as a design question: whether the inline view becomes a list header or stays its own stop. Opus's addendum shows that a list sized by the layout (not by row arithmetic) would also remove the inline view's measuring. Collections with a selection keep scrolling by whole rows (Jakob, asqr round 95, 2026-11-30; only `reading` lists scroll by pixels).
- The missing pointer gate of a view was fixed in the commit that adds this line (2026-11-29); the refactor stays open.

## If the whole is rejected (2026-12-26)

Then give the results a type of their own beside `OpenedView`. These fields of `Launcher` mean something only while no view shows: `results`, `list`, `row_steps`, `inline`, `stop`, `user_moved`, `hover`, `search`, `searching`, `rows_changed_at`, `inline_changed_at`, `remembered_row`, `search_activation`, `inline_measure`, `inline_report` and `inline_drawn_images`. `open_view_with` resets only `search`, `searching`, `results` and `inline` of them. A `SearchResults` struct makes it plain what belongs together. Do not do it before this todo is decided, since the whole proposal removes about half of these fields. A move of `page_rows` out of `mod.rs` also needs its entry in the allowlist changed.
