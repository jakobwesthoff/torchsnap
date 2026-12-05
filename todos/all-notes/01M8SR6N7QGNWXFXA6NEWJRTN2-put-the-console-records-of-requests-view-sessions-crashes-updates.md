---
title: "Put the console records of requests, view sessions, crashes, updates, installs and guest calls into threads"
kind: feature
component: gadget-host
horizon: next
origin: discussion
tags: [logging, gpui-rewrite]
---
# Put the console records of requests, view sessions, crashes, updates, installs and guest calls into threads

Console records can belong to threads (ADR 0120): `Record::threads`, a `ThreadKey` of a kind and an id written `kind:id`, set through `Log::with_thread`, `Operation::with_thread` or `log::warn!(thread = "install:abc"; ...)`, shown at the end of the field line, filtered by click, the `T` key and the toolbar chip. No producer sets a thread yet. This todo attaches the producers, steps 2 to 6 of the plan Jakob approved on 2026-12-02 (asqr round 145, "Bauplan"; rounds 143, 146 and 147 for the mechanism).

Background, Jakob 2026-12-01 (round 141): records that belong together across operations must be findable from one another, ideally by one general mechanism ("a generalized system in the logging system to track such threads of operations"). The chains below come from an agent's survey of 2026-12-02; line numbers are from that day.

## Steps

One commit per step with tests, one agent after another. A step that holds a choice goes to Jakob as a plan first; otherwise it is built straight through.

2. **Requests:** `request:<n>` on the start, the completion and the records in between; replaces the `requests=#12` field (ADR 0116) and the "completed #12" text. Also the command audit record (`host/command.rs:276`).
3. **View sessions:** `session:<SessionId>` (the id exists) on open, update and close and on the session's `gadget.ui` warnings (`guest_lane.rs:322-351, 383`).
4. **Crash:** the records after a trap get the **operation** of the call that crashed (`op`), not a thread, as it is exactly one call: the op fail record, `gadget.crash` (`bridge.rs:638, 648`) and the unsaved-switch warning (`gadget-host/lib.rs:870`), via `GuestCallFailed`.
5. **Update and install:** `update:<version>` and `install:<id>` (`InstallRequestId` exists) on all their records, plus **new info records on success**: check, download, install, restart (`updates/state.rs:664, 678, 686, 771, 781, 868`, `engine.rs:224-278`, `platform/macos/bundle.rs:599`); request accepted, reviewed, staged, result (`queue.rs:107, 270`, `install/lib.rs:296, 434`).
6. **The rest:** lane, task and effect-drop records get the operation of the call (`Instance::update` and `ui_*` hand out their operation; `guest_lane.rs:209, 453, 460, 494, 530, 552`, `gadget-host/lib.rs:367-398`, `bridge.rs:707, 1775`); `timer:<key>` and `task:<name>` on the update operation (`bridge.rs:1186`); SQL migration notes on the operation of the opening call (`bridge.rs:247, 271-283`).

Each step also updates the console page of the docs site (`../torchsnap-docs`, unreleased work on `next`).

## Decided

- Add a `ThreadKind` when a producer needs one; the enum grows on purpose (ADR 0120).
- No timer set or stop records; `timer:<key>` on the update operation only.
- No shared crash id across the two processes (panic record and `app.crash` note), and no retry link for `retry_enable`: low value.
- A successful search's effect drops name no operation (`instance.rs:1175` discards it); accepted.

## Relations

- Relates to: [Let a completed request in the console name the operation that started it](01M8SQYJATW97ZBS3EYDN6A37J-let-a-completed-request-in-the-console-name-the-operation-that-started.md)
