---
title: "Scroll by whole rows only in collections with a selection and let reading lists scroll by pixels"
kind: improvement
component: ui
origin: review
tags: [gpui-rewrite, review-2026-11-29, rendering, ux]
---
# Scroll by whole rows only in collections with a selection and let reading lists scroll by pixels

A gadget's `virtual_list` or `virtual_grid` scrolls by whole rows, and so does the launcher's result list. Row snapping serves a list the user moves a selection through with the arrow keys (search results, clipboard entries): the selected row must always be whole, and the list must rest on rows. It serves nothing in a list the user only reads, such as a code block, and it costs the machinery described below. Jakob decided on 2026-11-30 that collections with a selection keep snapping to rows, as a usability matter, and that other scroll areas need not: the whole-row rule was scoped too wide.

## Where whole-row scrolling applies today

Read from the code on 2026-11-30:

- Every `virtual_list` and `virtual_grid` drawn by `crates/torchsnap-ui/src/primitive/collection.rs`, whatever it holds. It remembers the last rest (`Rest`, `remember_rest`, `Lines::rest_at`, `is_rest`, `step_down`, `step_up`), gathers trackpad pixels into rows (`scroll/row_steps.rs`, `RowSteps`, `rows_delta`), stops the wheel event so the surrounding `ScrollView` does not also move, and snaps a dragged scrollbar to a row top (`nearest_stop`). `RowScroll::half_page` steps Ctrl+D and Ctrl+U the same way. The spec bullet is in `docs/spec/gadget-ui.md`, "Virtual collections", "Both scroll by whole rows".
- The launcher's result list (`crates/torchsnap-app/src/windows/launcher/mod.rs`, `Launcher::row_steps`; `results_panel.rs`, `ResultRows::set_offset` rounds the scrollbar to a row). It has a selection and stays as it is.

Scroll areas that already scroll by pixels and stay: the console's `scroll::VirtualList` and the code list of `crates/torchsnap-ui/src/text/code_view.rs` (`code_list`, over GPUI's `list`), every `ScrollView` (the settings pages and their sidebar, the select menus, the update notes in `windows/update/body.rs`) and a scrolling `div`.

## Which collections have no selection

The ones with `reading: true` in `VirtualListProps` (`gadgets/ui-kit/src/primitives.rs`). The spec says their rows are "lines to read, such as code, not items to choose: the list is a stop of Tab but never the active stop". Their only users in the repository are `line_list` in `gadgets/ui-kit/src/components/long_text.rs`, behind the kit's `long_text` and the unwrapped `code`, which show the clipboard's text preview, code blocks and other long text. `crates/torchsnap-ui/src/primitive/stops.rs` already branches on the flag (`TabStop::Collection { reading }`).

Every other list and every grid has selectable rows or cells (an `active` list takes the search field's keys, and a list of actionables is a tab stop with a selection). A list that is not `reading` keeps snapping, even if its rows hold no actionable, since a gadget declares `reading` when its rows are not items to choose.

## Proposal

Whole-row scrolling applies to a collection that is not `reading`. A `reading` list scrolls by pixels like the console's list and a scrolling `div`: the wheel and the trackpad move it by their own deltas, a dragged scrollbar rests where it is dropped, Ctrl+D and Ctrl+U move half the viewport, and no rest is remembered. Its rows keep the fixed row height, so `Lines` still places them without measuring.

Not chosen, and dropped: remembering fewer rests by letting every list rest on a row top only. Collections with a selection keep the current two-sided rest, because the selected row's whole position matters there and Jakob asked for row snapping on them.

## Done when

- A `reading` list scrolls by pixels with the wheel, the trackpad, the scrollbar and Ctrl+D and Ctrl+U, in tests that fail without the change; a list without `reading` and a grid snap as today.
- The spec bullet says which collections scroll by whole rows and which by pixels, and `docs/api/gadget-development.md` says the same where it describes `reading`.
- Visual references of screens with a `reading` list scrolled are re-recorded on Linux.

## Decisions

- Jakob, asqr round 95, 2026-11-30: keep row snapping for the lists the user moves a selection through with the arrow keys (search results, clipboard entries), as a usability matter; other scroll areas such as code blocks or the settings sidebar need not snap. Limit whole-row scrolling to collections with a selection and let other scroll areas scroll by pixels.

Found by Fable and Opus in the review of 2026-11-29 (rendering).
