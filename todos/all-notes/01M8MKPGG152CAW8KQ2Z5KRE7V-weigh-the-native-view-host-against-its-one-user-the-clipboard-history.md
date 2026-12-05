---
title: "Weigh the native view host against its one user, the clipboard history"
kind: investigation
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, api-design]
---
# Weigh the native view host against its one user, the clipboard history

Gadget views run as sessions on a gadget's lane. For WASM gadgets the guest runs the view loop; for gadgets compiled into the app a second implementation of the same loop exists in the host, with its own lane target, its own event type and a Cargo feature that changes a trait bound of the shared model crate. One view uses it: the clipboard gadget's history. This todo records what that second path costs, so the choice to keep it is made with the number in view.

## Finding

- `crates/torchsnap-host-api/src/views/native.rs` (685 lines; `native_tests.rs` 1 107, `native_testing.rs` 325): `ErasedUi`, `ViewHost<V>`, `NativeReply`, `NativeEvent`. The module doc: "a call runs the loop the SDK runs for a WASM view: `update` once per event, then `view` cut to the host's excerpts and `subscriptions` once, and the tree goes out only when it changed."
- `crates/torchsnap-gadget-runtime/src/native_ui.rs` (378 lines; tests 734): `NativeUiTarget`, the second implementation of `LaneTarget` beside `GuestTarget`.
- `gadgets/gadget-ui/src/cmd.rs:259-295`: the `send-tasks` feature. With it a task's future must be `Send` ("a native view's task runs on the host's runtime"), without it not; `MaybeSend` is defined twice under `cfg`, and a doctest exists in two forms. Six host crates turn the feature on in their `Cargo.toml` (`torchsnap-core`, `-host-api`, `-gadget-runtime`, `-caps`, `-gadget-host`, `-builtin-gadgets`). A feature that removes capability from a signature is not additive, which Cargo's feature unification assumes it is; it works because the gadgets build in their own workspace.
- The one `View` implementation outside the WASM gadgets: `crates/torchsnap-builtin-gadgets/src/clipboard/view.rs:410` (`HistoryView`). The other four native gadgets (app launcher, system settings, commands, system commands) have search results only.

Together about 1 060 production lines and 2 170 test lines, plus the feature.
- A cost found later (2026-11-29, second reading): `ui-host.notify`. A gadget tells its own views "something changed" through the host: the SDK wraps the message in a JSON envelope with the view's name (`gadgets/gadget-sdk/src/views.rs:134-160`), the host import hands it to the lane, the lane holds it while a view call runs and for `NOTIFY_DELAY` (50 ms) after, caps it at `MAX_UNDELIVERED` (64) per session and sends it to every open session of the gadget, and each session's loop drops the envelopes of other views (`crates/torchsnap-gadget-runtime/src/runtime/lane.rs:450-490`, `lane_sessions.rs:795-845`). One gadget calls it (calculator, two sites). For a WASM gadget both ends live in the same instance, and a call's answer already names the sessions it woke (`wake` in the WIT's update records), so the SDK could put the message into the session's own queue and report the session as woken, without the host. The host side has to stay as long as a native view exists, because the clipboard watcher notifies its view from host threads (`native_ui.rs:199`). Without native views the import `ui-host`, the envelope, the hold and the cap could all go.

## Why it is worth less than it costs

The second loop has to stay equal to the SDK's loop in every rule (excerpts, subscriptions, when a tree goes out, how tasks and their completions are ordered), and each change of the view model is made twice. The benefit is that the clipboard history, which needs the pasteboard watcher, its own SQLite and file store and paste-back, can show a gadget view without being a WASM gadget.

Whether that is worth it depends on where the clipboard gadget is going, which this review cannot decide. Three ways exist:

## Proposal

1. Keep it, and say so: the native view host is the price of a native clipboard gadget. Then at least drop the `send-tasks` feature by making task futures `Send` in both builds, if the SDK's gadgets can live with that bound (a WASM gadget's futures hold `Rc` today in some places, so this needs a look).
2. Run the SDK's own loop for native views instead of a second one: the SDK's adapter is plain Rust and could be compiled into the host for the one native view, so there is one loop and two transports.
3. Move the clipboard history to a WASM gadget once the capabilities it needs exist (a pasteboard watch, paste-back, binary storage). Then `native.rs`, `native_ui.rs` and the feature go. This is the largest step and depends on capability work that is not planned here.

What would be lost with 3: a trusted, fast path for the gadget that handles the most sensitive data.

## Effort and risk

1 is small to medium, 2 medium to large, 3 large. Each touches the lane and the view tests.

## To assess

- Is the clipboard gadget meant to stay native for good? (The memory of earlier sessions says built-in gadgets were migrating to WASM; that may no longer hold.)
- Would a second native view be written soon (the app launcher or system settings with a detail view)? Two users change the weighing.
- Can option 2 work with the SDK's executor, which assumes one thread?

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: decide. Holds: about 1 060 production and 2 170 test lines, one native `View` (`HistoryView`), six crates turn on `send-tasks`.
- Question for Jakob: does the clipboard history stay a native gadget for good? If yes, option 1 (keep the native host, try to make task futures `Send` in both builds so the `send-tasks` feature goes); if it is to become a WASM gadget, option 3 later, once a pasteboard watch and paste-back exist as capabilities. I would not start option 2 (the SDK loop compiled into the host) without a second native view.
