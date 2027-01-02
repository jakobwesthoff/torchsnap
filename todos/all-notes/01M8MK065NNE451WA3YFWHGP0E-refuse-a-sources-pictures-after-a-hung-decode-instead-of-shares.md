---
title: "Refuse a source's pictures after a hung decode instead of shares, replacement threads and hung counting in the image pool"
kind: refactor
component: backend
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, simplification, security]
---
# Refuse a source's pictures after a hung decode instead of shares, replacement threads and hung counting in the image pool

The image pool protects the app from a picture whose decode never ends. To keep the other sources working while such decodes hang, it gives every gadget and every website a share of places, counts a job as hung after 15 s with a 2 s grace for jobs that only just started, replaces up to 6 hung jobs with new threads, takes the queue away from a gadget whose two places hang, and sets one of two host notes on the gadget's card. The pictures are already bounded: 4096 px a side and 64 MiB, for a PNG that a view shows 16,384 px a side and 256 MiB of pixels, and an untrusted SVG drawn at most 512 px a side. So a view's decode that hangs is a decoder bug or a hostile file, rare in both cases. A pool that refuses every further picture of a source once one of its decodes ran past the deadline would keep the same protection with a fraction of the states.

## Finding

- `crates/torchsnap-gadget-services/src/images/image_pool.rs` (1117 lines) and `image_pool_tests.rs` (1544 lines): `GADGET_PLACES` (2), `MAX_WAITING_PER_SOURCE` (8), `MAX_PENDING` (64), `MAX_HUNG` (6), `HUNG_THRESHOLD` (15 s), `START_GRACE` (2 s), `DecodeSource` with per-source queues, `ImageDecodeError::TimedOut { hung }`, the replacement threads, `check_overdue`, `places_freed`, `watch_gadget` with the `Pictures` notes `ONE_PICTURE_HANGS`, `TWO_PICTURES_HANG`, `PICTURES_HUNG_ENDED`, and a `PoolClock` for tests.
- A gadget's picture transforms (ADR 133) run on the same pool, in the gadget's share: `crates/torchsnap-gadget-services/src/images/transform_job.rs`, `transform_on`, called from `crates/torchsnap-gadget-runtime/src/runtime/host/images.rs`. Their sources may have 16384 pixels a side, 64 megapixels and 256 MiB of decoded pixels, and on a slow computer a large one can decode for more than 15 s; the pool then counts it as hanging.
- Callers that carry the model further: `crates/torchsnap-app/src/bridge/call.rs` (around 251-293: `places_freed`, `check_overdue`), `services/decode_job.rs` (`JobProbe`), `services/launcher_jobs.rs`, `models/gadgets.rs`, `test_support/gate.rs` (holds `MAX_PENDING` jobs), `crates/torchsnap-gadget-services/src/network/website_metadata/favicon_store.rs` (its own `DECODE_TIMEOUT` and stall handling, "never decoded again in the process"), `crates/torchsnap-gadget-host/src/lifecycle/slot.rs` (`apply_queued`) and `lifecycle/start_stop.rs` (`start_anew`) (the pool is handed into the start records).
- ADR 0039 (run gadget, untrusted-input and opener calls on core's blocking pools), "The image pool" and the icon and favicon paragraphs (lines 84-147) and Consequences (153-175): roughly 90 lines that describe the shares, the grace, the replacements and the two notes.

## Why it is worth less than it costs

The case: a decode that runs longer than 15 s on a picture within those limits. For a view's picture that takes a decoder that loops or a crafted file aimed at one; a large picture of a transform can get there on a slow computer. It is worth protecting against (a thread cannot be interrupted), but the protection does not need to keep the hostile source half working. The costly parts all serve "the gadget whose picture hangs still gets its other pictures, one at a time" and "up to 6 hangs do not stop the pool": per-source places and queues, the grace that tells a slow job from a hung one, replacement threads with their limit and warning, two note texts and the clearing when a hung job ends late. Together about 2600 lines with tests, plus the app-side refusal and retry handling another todo describes.

## Proposal

Keep one pool of a few threads with a bounded queue and the size limits. When a job of a source runs past the deadline, mark the source refused for the rest of the process (a gadget until it is turned off and on): its queued jobs fail, every later job fails at once, and the gadget's card gets one note ("A picture of this gadget did not finish decoding; its pictures are off until you turn it off and on"). The thread stays lost until the decode ends, as today. No per-source places, no grace, no replacement threads, no "one hung" vs "two hung" notes. Favicons: the website host is refused the same way, which is what the favicon store already does for its own file ("never decoded again in the process").

To keep the pool from being drained by many hostile sources, one cap on lost threads stays: past it the pool refuses everything and logs it once.

What is lost: a gadget with one bad picture shows no pictures at all until it restarts, instead of showing its other pictures one at a time. Nine sites with hostile favicons would stop favicon decoding for the process, as they nearly do today (nine hung jobs stop the pool).

## Effort and risk

Medium: the pool's tests are large and pin the current states. Check the launcher's and Settings' icon paths and the favicon store, the `Pictures` host note, and ADR 0039 (run gadget, untrusted-input and opener calls on core's blocking pools; amend with a new ADR). The app-side queue in the related todo should be decided together, since both change what a refusal means.

## To assess

- Is "the other pictures of a gadget keep working while one hangs" a behaviour to keep?
- Has a hung decode ever been seen with the current size limits, or is it only the hostile-input case?
- Does the per-source share still matter for fairness without hangs (one gadget flooding the pool)? If yes, the share can stay and only the hung handling goes.

## Assessment (2026-11-30)

- Verdict: refine. Effort: medium.
- Two views: one refuses a source after one overdue decode, the other asks whether a hung state is needed at all. The second view is stronger as the first step: measure the worst decode the limits allow, as proposed. If it stays far below 15 s, a plain pool with a semaphore and the waiters' deadline is enough; if not, the per-source refusal is the middle.
- The measurement has to include the picture transforms of gadgets: ADR 133 accepts that a large one passes 15 s on a slow computer. A refusal per source then has to spare them, or a slow computer loses a gadget's pictures without any fault.
- Do together with 01M8MJX446KM1Q6S9Y1Q6HCPDY-queue-a-views-picture-decodes-in-the-launcher-instead-of-submitting-all.md; if 01M8MKFYYFBJXYK3JAQAN64Y3S-reconsider-refusing-svg-pictures-from-outside-the-app-instead-of.md removes untrusted SVG, the worst case shrinks further.

## Relations

- Relates to: [Queue a view's picture decodes in the launcher instead of submitting all and retrying the refused ones](01M8MJX446KM1Q6S9Y1Q6HCPDY-queue-a-views-picture-decodes-in-the-launcher-instead-of-submitting-all.md), the launcher side of the same pool

## The hung state may not be needed

The shares, the grace and the replacement threads cost more than their case. This view goes one step further than the proposal above.

- The bound: `crates/torchsnap-ui/src/image.rs`, `decode_bounded`, checks a raster picture through `image::Limits`: 4096 pixels a side and 64 MiB (`DECODE_LIMITS`), for a PNG that a view shows 16,384 pixels a side and 256 MiB of pixels (`BOX_PNG_LIMITS`). An untrusted SVG is rendered at most 512 pixels a side after the SVG policy (`MAX_UNTRUSTED_RASTER_SIDE`). Icon files and data URLs have byte caps (`MAX_ICON_FILE_BYTES`, `MAX_DATA_URL_BYTES`).
- With input bytes and output pixels both capped, the decoders of the `image` crate do work in proportion to those caps. A decode that "never ends" then needs a bug in a decoder, not merely a hostile file. That is the same class of risk as a bug in the zip reader, the TOML parser or the Markdown parser, which all read untrusted gadget input on ordinary threads without a pool that expects them to hang.
- So the first question: is the hung state needed at all? The simplest design that keeps the protection that matters (the UI never waits on a picture) is a fixed pool of a few threads with a bounded queue, the size limits, and the deadline the waiters already have. A job past the deadline is given up by its waiter and nothing else happens. If a decoder bug ever pins all threads, pictures stop until restart and one warning says so. No refusal state per source, no notes, no `JobProbe`, no `check_overdue`, no `places_freed`.
- What that loses compared with the proposal above: a hostile gadget that knows a decoder bug can stop all pictures of the app, not only its own, with three files. If that matters, "refuse the source after one overdue job" is the right middle. If it does not, the pool shrinks to a thread pool and a semaphore.
- A measurement would settle it cheaply: decode the worst cases the limits allow (a 4096 by 4096 picture of each format, a PNG with 256 MiB of pixels, the heaviest SVG the policy lets through at 512 pixels) and see how far below 15 s they stay.
