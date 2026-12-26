---
title: "Let the gadget host offer its own change streams instead of announcing through the embedder's `HostServices::emit`"
kind: refactor
component: gadget-host
status: needs-discussion
impact: low
origin: review
tags: [cleanup, simplification, api-design]
---
# Let the gadget host offer its own change streams instead of announcing through the embedder's `HostServices::emit`

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code at `24206be76`, not tried. The gadget host tells the app that its own state changed by calling a method of the service trait the app gave it. Every other source of changes (the install queue, the settings store, the update machine) offers a subscription itself.

## Changes a decision

ADR 0039, "Cross threads through a main-thread queue, reach core through one port per model and run blocking calls on core's pools", says: "Host events (`HostServices::emit`) go to a broadcast channel that the models pump."

- What it wanted: one way for host changes to reach the models, at a time when `emit` was the event call left from the Tauri build.
- What it costs today: `HostServices::emit` and the enum `HostEvent` (two variants) in `crates/torchsnap-gadget-services/src/host_api/host.rs`; five senders, all in `crates/torchsnap-gadget-host/src/lib.rs` (four `set_on_change` hooks for `GadgetStatusChanged`, one `ShortcutProblemsChanged`); a broadcast channel that the app creates in `adapters/core.rs` and hands to `GpuiHostServices`, `CoreGadgets` and `CoreShortcuts`; and two filters, `gadgets_change` in `adapters/gadgets.rs` and `affects_problems` in `adapters/shortcuts.rs`, where each adapter throws away the other's event.
- Why change: the sender and the receivers are the host and the host's adapters. The app's service trait is only the detour.
- What would be lost: nothing a model sees. The headless example loses a no-op method.
- What the amending ADR would say: "The gadget host offers its changes itself: `GadgetHost::status_changes()` and `GadgetHost::shortcut_problem_changes()`. The adapters turn them into the ports' change streams, which the models pump. `HostServices` has no event call."

## Target

`GadgetHost` owns the sender and offers the two subscriptions, each a receiver of `()` or a `watch` of a counter, which cannot lag. `emit`, `HostEvent`, the channel in `core.rs`, the `events` fields of three adapters and the two filters go. About 60 lines.

## To decide

- Do it, or leave it. Recommendation: do it, but not alone. The gain is small by itself; it pays together with the other two changes that shrink `HostServices` (directories as a value, the commands gadget), or as part of the status record todo, which turns the four hooks into one.
- `watch` of a counter or broadcast of `()`. Recommendation: `watch`, since `Resync` after a lag then has no case.

## Watch out

`RecordingHost` records `emit` calls and host tests assert on them; they subscribe instead. `adapters/gadgets_tests.rs`, `adapters/shortcuts_tests.rs` and `adapters/host_services_tests.rs` hold today's behaviour.

Effort: small.

## Relations

- Relates to: [Keep what is wrong with a gadget in one status record instead of four stores](01M8MJPCFXNRKS3M85B8YX2A81-keep-what-is-wrong-with-a-gadget-in-one-status-record-instead-of-four.md), whose one store would own the sender
- Relates to: [Hand the gadget host its directories as a value and its services once](01MAT28Z89YB98N4T3K72SY6XN-hand-the-gadget-host-its-directories-as-a-value-and-its-services-once.md), which shrinks the same trait
