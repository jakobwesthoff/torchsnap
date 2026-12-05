---
title: "Let a virtual list rest on a row top only instead of remembering which way it was scrolled"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, ux]
---
# Let a virtual list rest on a row top only instead of remembering which way it was scrolled

A virtual list or grid scrolls by whole rows, and where it comes to rest depends on the way it moved: after a move down the bottom row is whole and flush with the bottom edge, after a move up the top row is whole and flush with the top edge. To keep a bottom-flush offset, which lies between two row tops, the renderer remembers the last rest per collection and re-derives in every frame whether the current offset is still that rest. One rule, "the list rests with a row top at the top edge, or at its end", needs no memory and no direction.

## Finding

`crates/torchsnap-ui/src/primitive/collection.rs`:

- `Rest { offset, viewport }` (lines 50 to 58) and its keyed state per collection (`context.state("rest")`, line 581), `remember_rest` (811 to 816), called from the draw (596, 607), the wheel (737) and `RowScroll::half_page` (804).
- `Lines::rest_at` (418 to 428): keeps the offset when it equals the remembered rest in a viewport of the same height and `is_rest` still holds, else snaps to `nearest_stop`.
- `Lines::is_rest` (433 to 446): start, end, a row top at the top, or a row bottom at the bottom.
- `Lines::step` with `step_down` and `step_up` (365 to 410): a step down completes the row the bottom edge cuts and rests bottom-flush; a step up completes the row the top edge cuts; a row taller than the viewport gets two rests; the doc comment needs 20 lines to say it.
- `scroll_to_show` (320 to 332) brings a row from below in bottom-flush and one from above top-flush with its section header.
- `RowScroll` (783 to 807) carries the `Lines`, the handle and the rest entity to the frame report so Ctrl+D and Ctrl+U can step "through the steps the wheel takes".
- `SAME_PLACE` comparisons at 14 sites, because rests are compared as `f32` offsets.
- The spec's bullet on it (`docs/spec/gadget-ui.md`, "Virtual collections", "Both scroll by whole rows ...") is 16 lines. `collection_tests.rs` mentions the rest 35 times.

## Why it is worth less than it costs

What the two-sided rest buys: in a viewport that is not a whole number of rows high, the row at the edge the user scrolls towards is whole. With top-only rests the cut row is always the bottom one, also after scrolling down. In the launcher the view area's height is fixed by the card, and the kit's entry heights (56, 44) and the page of 8 rows are chosen so that a list fills it with whole rows; then both kinds of rest are the same offsets (the doc of `step` says so: "In a viewport a whole number of lines high, both kinds of rest are the same"). The difference shows only with a section header in view (20-odd points), a footer of another height, or a grid whose row height follows its width.

For that, the list keeps state that every other part must respect: a new tree, a resized viewport and a dragged scrollbar "let the list go to the nearest row top" precisely because the remembered rest no longer applies, and each of those is a branch with a test.

## Proposal

The list rests where a row top or a header top is at the top edge, or at its end (last row flush with the bottom).

- A wheel step moves the top row by one line in either direction; `step` becomes `line_top(line_at(from) ± n)` clamped to the end.
- `scroll_to_show` for a row below: the first row top at which the selected row is whole in view (`line_top` of the first line whose top is at or past `row_bottom - height`), clamped to the end. The selected row is then whole, and the top row too.
- The draw snaps any offset to `nearest_stop`. `Rest`, `remember_rest`, `rest_at`, `is_rest`, the rest entity and its place in `RowScroll` go; `half_page` is a plain step.

What it loses: after arrowing or wheeling down in a viewport that is not a whole number of rows high, the bottom row is cut instead of the top one, except at the very end of the list. The selected row is still always whole.

## Effort and risk

Small to medium. The rest tests shrink to snap tests. Visual references of lists scrolled down change where the viewport is not a whole number of rows. Rewrite the spec bullet.

## To assess

- Did Jakob ask for the bottom-flush rest by name (it reads like a wish from using the clipboard list), or did it come out of making the last row end flush? The second is kept by "or at its end".
- Which views have a list viewport that is not a whole number of rows today? If none of the bundled ones, the rule serves third-party layouts only.

Found by Fable in the review of 2026-11-29 (rendering).

## Also found by Opus

I read `collection.rs` independently and agree with the cost list. My
view goes one step further: question the whole-row scrolling itself,
not only the direction memory.

- Whole-row scrolling needs more than `Rest`: `scroll/row_steps.rs`
  (`RowSteps`, 61 lines, its own tests) gathers trackpad pixels into
  whole rows with a `NEARLY_WHOLE` epsilon and a reset on a new gesture
  and on turning back; `rows_delta` (`collection.rs` lines 840 to 862)
  decides which axis feeds the rows; the wheel listener stops the event
  so the `ScrollView` around it does not also move by its pixels
  (lines 716 to 741); a dragged scrollbar is snapped back to a row top
  in the next frame (`nearest_stop`). The launcher's result list does
  the same with its own `row_steps` field (`windows/launcher/mod.rs`,
  `Launcher::row_steps`) and rounds the scrollbar's offset to a row
  (`results_panel.rs`, `ResultRows::set_offset`).
- Every other list of the app scrolls by pixels: the console's
  `scroll::VirtualList` over GPUI's `list`, the settings pages and their
  sidebar through `ScrollView`, the select menus. GPUI's own `list` and
  `uniform_list` scroll by pixels and offer `scroll_to_item` with a
  strategy. So a gadget's list is the one list in the app that moves in
  jumps under a trackpad.
- Alternative to Fable's proposal: pixel scrolling for lists and grids,
  as GPUI gives it, plus `scroll_to_show` for a selection that moves by
  key (bring the row whole into view by the least distance, header
  included). That drops `Rest`, `step`/`step_down`/`step_up`,
  `rest_at`, `is_rest`, `nearest_stop`'s snapping, `RowSteps` and
  `rows_delta`, and `RowScroll::half_page` becomes "scroll by half the
  viewport" as a scrolling `div` already does
  (`FrameReport::scroll_half_page`). `Lines` stays for placing rows and
  section headers without measuring, which is its real job.
- What that loses beyond Fable's list: a row cut at the top edge after
  a slow swipe, and the "slow trackpad still moves a row" guarantee,
  which pixel scrolling gives anyway. Wheel lines still move by GPUI's
  line height, not a row.
- To assess on top of Fable's questions: whether whole-row motion was a
  product wish or came along from the result list of the Tauri
  launcher. No ADR decides it: `rg -i 'whole rows|by rows|row top'
  docs/adr` finds only ADR 101 (run launcher views as gadget sessions: "The result list pages by rows", about
  PageDown) and ADR 105 (let the layout engine size everything: the page size in whole rows), neither about how
  the wheel moves a list.

## Lead's pre-assessment (2026-11-30)

- Verdict: decide. Holds (counts loose).
- The views: Fable keeps whole-row scrolling and drops only the direction memory (rest on a row top); Opus drops whole-row scrolling for pixel scrolling with `scroll_to_show`, as every other list of the app does. Opus's is the larger simplification (also `RowSteps`, `rows_delta`, the snap) and matches GPUI's lists; Fable's keeps the launcher-like feel.
- Question for Jakob: should a gadget's list scroll by whole rows (keep Fable's top-only rest) or by pixels like the console and settings (Opus)? No ADR decides it. I lean to pixels, since the result list question in 01M8MJRXH6 is open too and one rule for both would follow.
