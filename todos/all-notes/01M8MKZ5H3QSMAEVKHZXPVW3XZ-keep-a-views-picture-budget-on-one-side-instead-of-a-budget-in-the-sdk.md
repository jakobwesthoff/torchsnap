---
title: "Keep a view's picture budget on one side instead of a budget in the SDK and a re-ask protocol in the host"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, api-design]
---
# Keep a view's picture budget on one side instead of a budget in the SDK and a re-ask protocol in the host

A view sends picture bytes under keys. Two parties keep them within the same budget of 32 MiB per session. The SDK sends only what fits, visible items first. The host counts again, with a stricter view of what is still alive, drops what does not fit into a "missing" list, and later tells the view which missing keys would fit now so it sends them again, with a session call made only for that. One budget keeper would do, and an overrun could be refused with a console record like other limits.

## Finding

- SDK: `gadgets/gadget-sdk/src/views.rs` (`send_images` from line 452): "put the bytes of the images the cut tree shows by key that the host does not hold into `answer`, while every key the tree names stays within the host's live budget ... A key that does not fit stays unsent and shows the placeholder until a later call has room." It tracks what it sent in `SentImages`, clears it on `resend`, and removes the keys of `ask.missing` so they go out again (around lines 412, 463 and 603).
- Host: `crates/torchsnap-gadget-runtime/src/runtime/lane_sessions.rs` (`ImageStore` from line 156, to about 250): `admit` counts every entry of every tree from the painted one to the newest against `MAX_LIVE_IMAGE_BYTES`; a key that does not fit goes into `missing` with its length. `ready` lists, once the launcher painted the newest tree, the missing keys that fit the room left. That list makes work for the session by itself (`has_work`, line 865; `report_painted` returns true for it, line 754), goes into the next call as `images_missing` (line 938), is removed when the call went out (around line 1126), travels as the `images-missing` field of the host state (`runtime/instance.rs`, `host_state`), and keeps a call from being skipped (`runtime/lane.rs`, line 1262).
- The constant both use: `gadgets/gadget-ui/src/limits.rs:36-38`.

The two counts differ because the host also holds the bytes of trees the launcher has not replaced yet, which the SDK cannot see. The re-ask exists to heal that difference.

## Why it is worth less than it costs

The case: a view whose pictures of two or three consecutive trees together pass 32 MiB, so that bytes the SDK thought would fit are dropped at the host. That needs large pictures (the limit per picture is 8 MiB) and fast changes of what is shown. For it the host keeps a second list with lengths, a second trigger for session calls, a field in the host state and a rule in the SDK, and the two budgets have to agree on what "fits" means.

## Proposal

Pick one side.

- Host only: the SDK sends the bytes of every key the cut tree names that it has not sent in this session. The host admits what fits and writes one console record per tree for keys that did not ("3 pictures of the view did not fit the 32 MiB a session may hold"); those show the placeholder until the view's next tree. Delete the SDK's budget loop, `Ask.missing`, `ImageStore::missing` and `ready`, `images_missing` in `HostView` and the `images-missing` field of the WIT. A picture dropped once comes back with the next tree that names it, because the host tells the SDK nothing was kept for that key in the simplest way available: the SDK forgets a key the host did not keep. That still needs one bit of feedback, so the honest minimum is "keys not kept" in the answer to the SDK, without lengths, without the fit calculation and without a call of its own.
- SDK only: the host trusts the SDK's count and frees bytes of older trees eagerly enough that the count holds, refusing a session that overruns.

What would be lost: after an overrun, the dropped pictures no longer appear by themselves once room frees; they appear with the next tree the view sends. For a view at rest that can mean placeholders that stay until the user moves.

## Effort and risk

Medium. The risk is the loss named above: it has to be tried with the emoji picker and with a view of large pictures before anything is removed. `lane_sessions.rs`, `lane.rs`, `instance.rs`, `HostView` in `torchsnap-gadget-runtime` (`session_types`), the gadget WIT, the SDK's `views.rs`, the docs of the image limits.

## To assess

- Does any bundled view come near the budget today? If none does, the overrun is a third-party case and the refusal with a record is in line with how a tree over the node cap is treated (commit `e4f026c6`: refused, not run again with a smaller excerpt).
- Is a placeholder that stays until the next tree acceptable? If not, this todo is dropped and the re-ask stays.

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: medium.
- Holds (line numbers drifted, `lane_sessions.rs` is being edited). The check found a gap today: `ImageStore` holds package files as `ImageSource` entries that never enter `missing`, so a package picture that did not fit stays a placeholder without a re-ask. Whatever the redesign, that case needs an answer.
- Take host-only with the minimal feedback the todo itself names (keys not kept, no lengths, no extra call). Try the emoji picker and a large-picture view before removing the re-ask. After 01M8MK88AG and the image-key work.

## Relations

- Relates to: [Drop the content hashing that lets two image keys of a view share one buffer](01M8MK88AGE68RV069J55SKQV4-drop-the-content-hashing-that-lets-two-image-keys-of-a-view-share-one.md)

Found by Fable in the review of 2026-11-29 (simplification).
