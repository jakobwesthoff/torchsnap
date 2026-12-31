---
title: "Queue a view's picture decodes in the launcher instead of submitting all and retrying the refused ones"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, security, performance]
---
# Queue a view's picture decodes in the launcher instead of submitting all and retrying the refused ones

The launcher asks the image pool for every picture a frame drew. The pool runs two decodes of a gadget at once, keeps eight waiting and refuses the rest. The launcher then keeps the refused ones in a set, waits on a watch channel for a freed place, redraws, and submits them again. For a grid of pictures this refusal loop is the normal path, not the exception. On top of it sits a second throttle, a limit of decoded pixels per second per gadget, with its own timer. A small queue in the launcher that never hands the pool more than it takes would remove the refusal handling and make the pixel limit redundant, with the pool's bounds unchanged as the protection.

## Finding

`crates/torchsnap-app/src/views/content_images.rs` (447 lines on 2026-12-05; line numbers below are from 2026-11-29, find the items by name):

- `want` (lines 249 to 285) submits every picture the frame lacks.
- The pool's bounds: `GADGET_PLACES = 2` running, `MAX_WAITING_PER_SOURCE = 8` waiting (`crates/torchsnap-gadget-services/src/images/image_pool.rs`). A frame with 30 thumbnails gets 10 accepted and 20 refused.
- The refusal path: `ContentLoad::Unavailable` (`models/launcher_jobs.rs:51, 196`), `refused` (line 157), `freed` and `waiting` (159 to 162), `wait_for_a_place` (413 to 428), `ask_refused_again` (317 to 322, also called for every new tree from `view.rs`, around line 1269), the `Loading` arm that tells "refused, not on its way" from "on its way" (268 to 276). Each freed place notifies the entity, the launcher draws a frame, `want` runs over all requests again and submits all refused ones again, of which the pool takes as many as it has room for.
- The pool also runs a gadget's picture transforms (ADR 133, `crates/torchsnap-gadget-services/src/images/transform_job.rs`, `transform_on`) in the same `DecodeSource::Gadget` share, so they take the same running and waiting places.
- The pixel throttle: `MAX_GADGET_PIXELS_PER_SECOND = 32_000_000` (55), `second` and `next_second` (163 to 166), `take_pixels` (331 to 359) with a one-second timer that notifies again.
- The result icons have the same loop in another shape: `IconLoad::Unavailable`, `icons_to_ask_again`, `icon_tasks` (`windows/launcher/mod.rs:406-418, 1778-1807, 1845-1857`), with the comment "notifying would only ask again at once".
- The cache budget (`MAX_GADGET_CACHE_BYTES`, 64 MiB per gadget) is a third bound and is not part of this finding.

## Why it is worth less than it costs

The pixel limit serves a gadget that keeps the decoder busy. But a gadget can never run more than two decodes at once, each for a box no larger than what a frame drew, and a decode that hangs is handled by the pool (`HUNG_THRESHOLD` and `MAX_HUNG` in `image_pool.rs`). 32 million pixels a second is about twenty full launcher cards at 2x: a view reaches it only by changing its pictures constantly, and then two busy pool threads are already the cap. The limit costs a per-gadget clock, a timer, a branch in `want` and a test with injected limits (`with_limits`).

The refusal loop serves "the pool is full", which for any picture grid is every first frame. It costs two sets that must stay consistent with the cache's `Loading` state, a watch channel through three layers, and a redraw of the whole launcher per freed place.

## Proposal

`ContentImages` keeps the requests of the last frame as its queue and runs at most `GADGET_PLACES` decodes of a gadget at once: when one ends it starts the next request the last frame drew and still lacks. Its view decodes alone then never fill the gadget's share.

- Gone: `refused`, `freed`, `waiting`, `wait_for_a_place`, `ask_refused_again`, `places_freed` on `LauncherJobs`, the pool's `freed` watch if nothing else reads it, `take_pixels`, `second`, `next_second`, `with_limits`' second parameter.
- `ContentLoad::Unavailable` stays as an error case only (the pool is shared with icons, websites and the gadget's own picture transforms, so a place can still be taken): treat it as "not now", and the next frame that draws the picture asks again. No set, no channel.
- Give the result icons the same queue, or let both go through one small "decode queue per gadget" type, so `icons_to_ask_again` goes too.

What it loses: the explicit per-second ceiling. A gadget that changes thirty pictures on every tick keeps two pool threads busy for as long as it does so, which the pool's design already allows. If a CPU ceiling per gadget is wanted, it belongs in the pool, where it would also cover icons, not in one of its callers.

## First step: the row icons in a type of their own

Two reviewers proposed this independently on 2026-12-26. `ContentImages` already keeps the state of content pictures. The row icons have no such type: `icons`, `icon_tasks` and `icons_to_ask_again` are fields of `Launcher`, and `request_visible_icons`, `load_icon` and `start_icon_task` are about 135 lines of `windows/launcher/mod.rs`. Move them into `RowIcons` in `windows/launcher/row_icons.rs`, with `request(visible)` and `picture(icon, pixels)`. The queue then replaces the inside of two types of the same shape.

- `row_icon` in `results_panel.rs` draws the fallback for an icon that waits to be asked again. `icon_pictures` in `view_panel.rs` does not look at that set. Choose one rule and test it.
- The tasks run with the window (`spawn_in`), so `RowIcons` becomes an entity or takes a callback.
- About eight places in `tests.rs` and ten in `jobs_tests.rs` read the fields.
- `IconLoad` and `ContentLoad` in `models/launcher_jobs.rs` say nearly the same. Look at them once both types exist.

## Effort and risk

Medium. `content_images_tests.rs` (529 lines) pins the refusal and the pixel second and needs rewriting. Check the visual tests of image grids for the order pictures appear in (frame order must stay), and that a view that scrolls fast drops decodes for pictures no longer drawn (the queue is the last frame's requests, so it does).

## To assess

- What asks again for a decode the pool refused because the gadget's transforms hold its waiting places? A view that stands still draws no next frame, so the queue needs a trigger of its own for this case, such as the end of a running decode.
- Did a measurement or an incident lead to the pixel limit, or was it added as a third bound by reasoning? If measured, keep the number and move it to the pool.
- Should icons and content pictures share one queue per gadget in the launcher?
- Is the pool's `MAX_WAITING_PER_SOURCE` still needed once its main caller never queues more than it runs? (A question for whoever assesses the pool; the simplification pair may have a view.)

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: medium.
- Holds; `content_images_tests.rs` is modified in the working tree by the image-key work now, so start after that lands.
- Decide together with 01M8MK065N, as both change what a refusal of the pool means. If the pixel-per-second limit came from a measurement, its number moves to the pool; I found none in the todo.
