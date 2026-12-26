---
title: "Use the host's view message, excerpt, open request and session id in the app's ports instead of copies of them"
kind: refactor
component: backend
origin: review
tags: [cleanup, simplification]
---
# Use the host's view message, excerpt, open request and session id in the app's ports instead of copies of them

From the cleanup review of 2026-12-26. Four reviewers found it independently. Read in the code at `24206be76` type by type, not tried. The launcher port copies four of the host's view types field by field and converts between them, while it re-exports nine others from the same module. This is the first of two steps on the view session; the second is [Return a handle from opening a view instead of passing the session to thirteen port methods](01MAT290BBBSNJQ31HFXJCC1HS-return-a-handle-from-opening-a-view-instead-of-passing-the-session-to.md).

## What is there now

`crates/torchsnap-app/src/ports/launcher.rs` re-exports from `torchsnap_gadget_services::host_api::views`: `ActionableEntry`, `CollectionEntry`, `RememberedItem`, `ViewImages`, `ViewTree`, `OpenRefused`, `EndReason`, `UpdateEntry`, and `Route` from the host crate. Its own doc says "The routes, refusals and view enums are core's own types, re-exported here". Beside them it declares:

- `ViewMessage`: the host's `ViewMessage` field for field. The one difference is `session: u64` instead of `SessionId`. `convert_view_message` in `adapters/launcher.rs` is about 38 lines that move twelve fields across.
- `ViewExcerpt`: the same five fields as `CollectionExcerpt` (`core_excerpt`).
- `OpenViewRequest`: `OpenView` plus the gadget id and minus `surface`, which `core_open` fills with the default.
- `ViewSession { gadget, id: u64 }`: exists because the port unwraps `SessionId`; the two adapters wrap it again 11 times (`SessionId(session.id)`).

A new field on a view update is written three times: host type, port type, conversion. Mentions in `crates/torchsnap-app/src` (by `rg`): `ViewMessage::` 59 in 13 files, `OpenViewRequest` 37 in 17 files, `ViewExcerpt` 22 in 9 files.

The port already names `torchsnap_gadget_services`, `torchsnap_gadget_host`, `torchsnap_gadget_runtime` and `torchsnap_builtin_gadgets`, so the copies keep no crate out of the windows.

## Target

- Re-export `ViewMessage`, `CollectionExcerpt`, `OpenView` and `SessionId` from `host_api::views` as the others are. `LauncherPort::open_view` takes the gadget id and an `OpenView`; the settings page's open keeps building its `OpenView` with `Surface::Settings` in the adapter.
- `ViewSession` keeps its name with `id: SessionId`, or goes with the handle of the second step.
- Delete `convert_view_message`, `core_excerpt` and `core_open`. `forward_view_messages` stays: it moves the messages to the sink and records the trace step.

Keep the port types that do a job:

- `ViewInput` (two of the six `UiEvent` variants): stops a window from sending `Action` or a tick; an action must go through `activate`.
- `Action`, `SourcedEntry`, `InlineView`: they leave the command in the host and flatten what the row code builds most often. The conversion is short.
- `PostAction` and `convert_effects`: a real fold.
- `SearchMessage::Results.source` should become the host's typed `ResultSource` instead of a `String`; that is the fix of [A gadget with the id `catalog` shares its result batch with the catalog](01MAT29080V4ZR6W7WQ9H91HK9-a-gadget-with-the-id-catalog-shares-its-result-batch-with-the-catalog.md).

## Size and risk

About 120 lines of production code go. The rest is mechanical edits in tests and screenshot fixtures that build `ViewMessage::Update { session: 1, .. }` and `OpenViewRequest { .. }`. Nothing changes at run time. `adapters/launcher_tests.rs` pins the conversions and shrinks with them.

## ADR 0039

No change of its rule. It says a port "takes and returns plain data"; the host's view types are plain data, and the port already re-exports nine of them. `adapters/` stays the only module that names core's handle types.

## Against it

A port type of its own lets the host type change without touching the windows. In practice both sides ship together, and every change of these four went through both types at once.

## Relations

- Relates to: [Test in the app's thin adapters only what the adapter adds](01M8MKKT4R6G1GWVY1C7Z8R6YY-test-in-the-apps-thin-adapters-only-what-the-adapter-adds.md), which loses the conversion tests this deletes
- Relates to: [Give the launcher port one scripted fake instead of fifteen hand-written ones and the demo backend](01M8MJYPJG7TX3RC12X34V00ZQ-give-the-launcher-port-one-scripted-fake-instead-of-fifteen-hand.md), which touches the same test files
