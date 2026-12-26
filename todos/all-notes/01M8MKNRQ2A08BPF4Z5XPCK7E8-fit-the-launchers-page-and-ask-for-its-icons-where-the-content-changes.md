---
title: "Fit the launcher's page and ask for its icons where the content changes instead of in an observer of itself"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, performance]
---
# Fit the launcher's page and ask for its icons where the content changes instead of in an observer of itself

The launcher view observes itself: every `cx.notify()` it makes runs an observer that fits the result list's page size to the card and asks for the icons of the visible rows. The comment gives the aim, "this one subscription keeps both in step without a call at each mutation, and render only reads". In practice the observer runs for every notify whatever its cause, including the roughly 60 a second that GPUI makes for the launcher while anything in it animates, it cannot run for changes found during a draw, and `render` does not only read.

## Finding

`crates/torchsnap-app/src/windows/launcher/mod.rs`:

- Lines 514 to 522: `cx.observe_in(&cx.entity(), window, |this, _, window, cx| { this.apply_card_height(); this.request_visible_icons(window, cx); })`.
- `request_visible_icons` (from line 1759) builds, per call, a `Vec` of every icon of the visible rows, the inline view and the open view's tree with cloned `EntryIcon`s and owner strings, a `HashSet` of keys, and a `Vec` of the tasks that left the view.
- What notifies the launcher: 21 `cx.notify()` sites in `mod.rs` and 18 in `view.rs` (2026-12-05; the lead counted 21 and 17 on 2026-11-30), the pointer moving over a row, every search batch, every view message, and each animation frame (`Window::request_animation_frame` notifies the current view, `gpui/src/window.rs:2742`): a pulsing placeholder, the busy bar, a spinner.
- The gap the pattern leaves: a measurement that arrives while the frame is drawn "does not reach the content observer, so the page follows it here" (`measured_inline`, line 1445, calls `apply_card_height` by hand), and `fit_to_work_height` calls it by hand as well (line 1508).
- `render` mutates in spite of the comment: `self.paint_view(window, cx)` (line 1603 in `render`, reports the painted version to the host and may end a confirmation), `confirmation_drawn` and a focus move (around line 1610), `self.input.update(.. set_active_option ..)` (line 1658), and `view_panel` takes `&mut self`.

## Why it is worth less than it costs

The observer saves writing one call after the few mutations that can change the page or the visible icons: a new batch, a new inline view or its measured height, a selection or wheel move, a notice that comes or goes, a new tree. It pays for that by running after every other notify too, most of which change neither, and by needing hand-made exceptions where a notify during a draw is dropped. A reader has to know that GPUI delivers a notify to observers of the same entity to see why the page size is ever right.

## Proposal

- Make the page size a value derived when needed: `page_rows(notice, inline)` is already a pure function of the launcher's state; `ListState` can take the page as an argument of `visible`, `move_by` and `follow` instead of storing it, or the launcher calls `apply_card_height` from the four places that change its inputs (`merge_batch`, `show_inline`/`measured_inline`, `refresh_*` of the notices, `fit_to_work_height`).
- Call `request_visible_icons` from the places that change what is visible: after a batch, after a selection or wheel move, after a new inline view and after a new tree. A small `fn content_changed(&mut self, window, cx)` that does both and notifies gives the same single place without the self-observation.
- Move `paint_view` out of `render` into the handler of a view update (it needs no layout), and set the active option where the selection changes.

What it loses: the guarantee that no mutation can forget the page and the icons. A forgotten call shows as a missing icon or a page one row off, which the launcher's tests for late batches and wheel moves cover.

## Effort and risk

Small to medium. The launcher tests that count icon loads per event will show a missed call site. No pixels change.

## To assess

- Is the per-notify cost visible in a profile of a view with a spinner? If not, the argument left is readability and the two hand-made exceptions.
- Does the result list survive the two-lists todo (`01M8MJRXH62MK9KF5P6TZDMYJQ`)? If the results move onto the renderer, the page arithmetic goes with it.

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: small to medium.
- Holds, one count wrong: 38 `cx.notify()` sites (21 in `mod.rs`, 17 in `view.rs`), not 61.
- Do the `content_changed` helper and move `paint_view` out of `render` after the smaller step of 01M8MJRXH6, since the page arithmetic may move with the result list.
- 2026-12-26: easier after [Show the launcher's notice from one value computed from the models](01MAT293K3GRSAJGTXJF4EGQC2-show-the-launchers-notice-from-one-value-computed-from-the-models.md). The notice then changes in one function, which needs one call of `content_changed` instead of three.
- 2026-12-26: the module doc of `windows/launcher/mod.rs` and the comment at the content observer say that "`render` only reads". That is wrong until this todo is done. Check both when closing it.
- 2026-12-26: do it after the row icons have moved out of `Launcher`, the first step of [Queue a view's picture decodes in the launcher instead of submitting all and retrying the refused ones](01M8MJX446KM1Q6S9Y1Q6HCPDY-queue-a-views-picture-decodes-in-the-launcher-instead-of-submitting-all.md). This todo changes who asks for the icons, that one where the asking lives.
