---
title: "Work out what the clipboard history needs to become a WASM gadget"
kind: investigation
component: gadget-host
origin: review
tags: [gpui-rewrite, review-2026-11-29, api-design, capabilities]
---
# Work out what the clipboard history needs to become a WASM gadget

The clipboard history is the one gadget compiled into the app that shows its own view. For that view the host carries a second implementation of the view loop (the native view host), which the WASM gadgets do not need. Jakob decided on 2026-11-30 that the clipboard history is to become a WASM gadget, and that the native view host goes with it. This todo is the work package that finds out what the WIT and the host lack for that, and what the native view loop, the `send-tasks` feature and `ui-host.notify` cost until then. The question for all native gadgets is in its own investigation, which carries a link to this one.

## What the native view host costs today

Found by Fable in the review of 2026-11-29, counts as of then:

- `crates/torchsnap-gadget-services/src/host_api/views/native.rs` (685 lines; `native_tests.rs` 1 107, `native_testing.rs` 325): `ErasedUi`, `ViewHost<V>`, `NativeReply`, `NativeEvent`. A call runs the loop the SDK runs for a WASM view: `update` once per event, then `view` cut to the host's excerpts and `subscriptions` once, and the tree goes out only when it changed.
- `crates/torchsnap-gadget-runtime/src/native_ui.rs` (378 lines; tests 734): `NativeUiTarget`, the second implementation of `LaneTarget` beside `GuestTarget`.
- `gadgets/gadget-ui/src/cmd.rs:259-295`: the `send-tasks` feature. With it a task's future must be `Send` ("a native view's task runs on the host's runtime"), without it not; `MaybeSend` is defined twice under `cfg`, and a doctest exists in two forms. Four host crates turn the feature on in their `Cargo.toml` (`torchsnap-gadget-services`, `torchsnap-gadget-runtime`, `torchsnap-gadget-host`, `torchsnap-builtin-gadgets`). A feature that removes capability from a signature is not additive, which Cargo's feature unification assumes it is; it works because the gadgets build in their own workspace.
- The one `View` implementation outside the WASM gadgets: `crates/torchsnap-builtin-gadgets/src/clipboard/view.rs`, `HistoryView`. The other four native gadgets (app launcher, system settings, commands, system commands) have search results only.
- `ui-host.notify`: a gadget tells its own views "something changed" through the host. The SDK wraps the message in a JSON envelope with the view's name (`gadgets/gadget-sdk/src/views.rs:134-160`), the host import hands it to the lane, the lane holds it while a view call runs and for `NOTIFY_DELAY` (50 ms) after, caps it at `MAX_UNDELIVERED` (64) per session and sends it to every open session of the gadget, and each session's loop drops the envelopes of other views (`crates/torchsnap-gadget-runtime/src/runtime/lane.rs:450-490`, `lane_sessions.rs:795-845`). The calculator calls it from two sites. For a WASM gadget both ends live in the same instance, and a call's answer already names the sessions it woke (`wake` in the WIT's update records), so the SDK could put the message into the session's own queue and report the session as woken, without the host. The host side has to stay as long as a native view exists, because the clipboard watcher notifies its view from host threads (`native_ui.rs:199`). Without native views the `ui-host` import, the envelope, the hold and the cap could all go.
- `crates/torchsnap-gadget-host/src/lib.rs`: the slot keeps a second path for the one gadget with native views. Fields `native` and `native_views_wait` of `GadgetSlot`; `follow_native_views` and `stop_native_views`; the calls `native.set_sink(..)` and `native.set_link_opener(..)` in `initialize_and_start`; the special cases in `disable_slots_within` and `disable_slot` (stop the views first, skip `disable` when they did not stop, wind them down at quit); `Gadget::ui()` in the contract, which only the clipboard gadget overrides. All of it goes with the native view host.
- Two oddities that go with it and need no fix before: the three seconds the host waits for native views are written twice (`NATIVE_VIEWS_TIMEOUT` in the host's `lib.rs`, `IDLE_TIMEOUT` in `crates/torchsnap-gadget-runtime/src/native_ui.rs`, and the shorter one wins); and what a native view may open is decided inside the runtime (`NativeViews::set_link_opener` builds an opener for `http` and `https`), not through `CapRequest` and `build_provisioned_caps` like every other grant, so the clipboard's right to open links is not in `ClipboardGadget::cap_requests`. A WASM clipboard gadget gets this through its manifest's opener permission.

Together about 1 060 production lines and 2 170 test lines, plus the feature. When the clipboard history has moved, `native.rs`, `native_ui.rs`, the `send-tasks` feature and, if no WASM gadget still needs it, `ui-host.notify` can be removed.

## What the clipboard history uses that a WASM gadget cannot have yet

Read from `crates/torchsnap-builtin-gadgets/src/clipboard/` and `gadgets/gadget-sdk/wit/`:

- Reading the pasteboard. The WIT `clipboard` interface has `write` only, and its doc says read access is withheld on purpose ("a privacy footgun", wait for "an explicit, audited extension"). The history needs a read of every format it stores (text, HTML, RTF, images, files) and a change notification; the write of each format for paste is there (`write`, gadget API 0.17). Whether that is one capability with its own permission and install review line, and how the review words "reads everything you copy", is a design question for this work package.
- The watcher. The history gets each change, with every format and its marks, through a callback on a host thread (`SystemClipboard::watch`, `crates/torchsnap-builtin-gadgets/src/ports/clipboard.rs`). A WASM guest has no thread; it would receive a `gadget-event` (the WIT has `action`, `settings-action`, `setting-changed`, `shortcut`, `completed`, `tick` and `extension`, and none for a clipboard change), so a new event kind or a polling timer (`tick`) is needed.
- The marks. The history leaves out a change that is marked as concealed (password managers) or as Torchsnap's own paste (`ContentOrigin`, read in `record_change` of `watcher.rs`), and marks its own paste (`WriteMarks::own_write`). A guest cannot know the type names of the marks. The WIT `write` takes both as a record; the read and the change event must report them too.
- Storage. The history keeps SQLite (the WIT has `sql-storage`) and a file store for images and large payloads; the WIT has `filesystem` with an allowlist and `assets`, and what a gadget may write to its own home needs checking against the size and retention the history needs.
- Pictures. Image previews are made on the host's image pool (`preview.rs`, the `images` module of `torchsnap-gadget-services`) and shown in the detail pane. A WASM view needs the `image` node to load a picture from the gadget's own files, or a host call that makes a bounded preview.
- Settings and lifecycle. `retentionDays` and `bringToFrontOnPaste` through the manifest's settings (the history has its own `settings_page.rs`), the retention cleanup (a host job on `RecurringWork` today, every 30 minutes with a first run soon after the start) as a `Sub::every(...).soon_after_start()` timer, as the calculator does, `enable()` failing when the pasteboard cannot be acquired.
- Speed and memory. The history is the gadget that handles the most sensitive data and runs the busiest watcher; the cost of an event per copy and of hundreds of entries through the tree boundary is to be measured.
- Paste-back into the frontmost application and the "bring to front" bump are part of the same capability or an opener effect; check what the native gadget does today.

## Open questions

- Which of these is one new capability, and which are separate (a read-clipboard capability, a pasteboard event, an image preview call)?
- Does the work package belong before or after the other native gadgets' needs are known (see the investigation of all native gadgets)? The clipboard history is likely the largest case, so it can lead.
- Can `ui-host.notify` go in the same step, with the SDK queueing the message in the session itself?

## Decisions

- Jakob, asqr round 95, 2026-11-30: the clipboard history becomes a WASM gadget; the native view host is not kept for it. A session works out what that needs.
- Jakob, 2026-12-14, review of the `torchsnap-clipboard` crate: when the crate is wired in, the WIT `clipboard` interface replaces `write-text` with `write`, which takes every format (text, HTML, RTF, files, PNG image) and a record of the marks `own-write` and `concealed`. Built in gadget API 0.17 (ADR 75). Reading stays closed; the read capability, the change event and the move itself remain this todo's work.
