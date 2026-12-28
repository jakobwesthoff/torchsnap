---
title: "Return a handle from opening a view instead of passing the session to thirteen port methods"
kind: refactor
component: backend
status: needs-discussion
origin: review
tags: [cleanup, simplification, api-design]
---
# Return a handle from opening a view instead of passing the session to thirteen port methods

From the cleanup review of 2026-12-26. Six reviewers found it independently, with four different target shapes. Read in the code at `24206be76` and sketched against the launcher and the settings page, not tried. One concept, an open view session, has no type on the app's side. It is an id pair that a window passes back into its port for every call, and the launcher and the settings page each have their own set of port methods for it.

## Changes a decision

ADR 0039, "Cross threads through a main-thread queue, reach core through one port per model and run blocking calls on core's pools", says: "Each model reaches core through one port trait (`SettingsPort`, `GadgetsPort`, ...) that takes and returns plain data."

- What it wanted: a model can be tested on a fake without starting core, and no window names a core handle.
- What it costs today: a view session is used by two models, the launcher and the settings page. The rule is kept only by declaring the session calls twice, as `LauncherPort::{activate, report_painted, open_view_link, close}` and `GadgetsPort::{activate_settings_view, report_settings_view_painted, open_settings_view_link, close_settings_view}`, with two sets of forwards and two sets of fake methods. `ports/gadgets.rs` already imports `ViewSession`, `ViewSink` and `OpenRefused` from the launcher's port, and `CoreGadgets` uses `forward_view_messages` from the launcher's adapter, so the two ports are coupled anyway.
- Why change: the session is the thing with a lifetime and calls of its own. `LauncherPort` already returns one such object, `SearchHandle`, whose drop cancels the search. A view session is the second.
- What would be lost: the property that every port answer is plain data. A fake has to hand out a fake handle.
- What the amending ADR would say: "A port call that opens something with a lifetime returns a handle: `SearchHandle` for a search, `ViewHandle` for a view session. The handle's methods address what was opened, and dropping it ends it. `LauncherPort` and `GadgetsPort` return the same `ViewHandle`, which `adapters/` implements once over the gadget host and `test_support/` fakes once. Every other port call takes and returns plain data." (With the flat shape below instead, it would say: "A port may serve two models when both use the same core object; `ViewsPort` serves the launcher and the settings page.")

## What is there now

The same eight operations are declared four times:

1. `ViewSessions` in `crates/torchsnap-gadget-services/src/host_api/views/mod.rs`: `open`, `send`, `close`, `want_excerpt`, `activate`, `report_painted`, `open_link`, `dismiss`. One implementation, the lane.
2. `GadgetHost::{open_view, send_view, activate_view, report_view_painted, want_view_excerpt, open_view_link, dismiss_view_overlay, close_view}` in `crates/torchsnap-gadget-host/src/lib.rs`. Each looks the gadget up (`sessions_of`) and forwards. Two add something: `open_view` checks that the gadget runs and has the view, `activate_view` records frecency.
3. `LauncherPort::{open_view, send, activate, report_painted, collection_excerpt, open_view_link, dismiss_view, close}` in `crates/torchsnap-app/src/ports/launcher.rs`, forwarded in `adapters/launcher.rs`. Three of them have default bodies (`{}` or `false`) so that the test implementations need no edit.
4. `GadgetsPort::{open_settings_view, activate_settings_view, report_settings_view_painted, open_settings_view_link, close_settings_view}` in `ports/gadgets.rs`, forwarded in `adapters/gadgets.rs` to the same host methods. The only real difference is `Surface::Settings` at the open. One difference is an accident: the launcher's adapter logs why a link was refused, the settings one drops the reason.

`LauncherPort` has 18 implementations (`rg "impl LauncherPort for"`), 17 of them in tests and screenshot fixtures; `GadgetsPort` has `FakeGadgets`. A new call on a session (as `dismiss_view` was) is written in the trait, the lane, the host, the launcher port, its adapter and the fakes, and again for the settings page if it needs it.

The two users:

- Launcher, `crates/torchsnap-app/src/windows/launcher/view.rs`: `OpenedView.session: ViewSession`; every call is `session::services(cx).port.<call>(&open.session, ..)`. `close_view` takes `self.view` and calls `port.close`.
- Settings page, `crates/torchsnap-app/src/windows/settings/page_view/view_item.rs`: `ViewBlock { port: Arc<dyn GadgetsPort>, session: Option<ViewSession>, .. }`; calls are `block.port.<call>_settings_view(session, ..)`; `close_views` drains the blocks and closes each.

## The shapes, sketched

A. A handle (recommended):

    pub trait ViewHandle: Send + Sync {
        fn gadget(&self) -> &GadgetId;
        fn id(&self) -> SessionId;
        fn send(&self, input: ViewInput, stamp: Option<UserStamp>) -> Option<u64>;
        fn activate(&self, version: u64, path: &str, slot: Slot,
                    activation: UserActivation) -> bool;
        fn report_painted(&self, version: u64);
        fn want_excerpt(&self, excerpt: CollectionExcerpt);
        fn open_link(&self, version: u64, path: &str, index: usize,
                     activation: UserActivation) -> bool;
        fn dismiss(&self, version: u64, path: &str,
                   activation: UserActivation) -> bool;
    }   // dropping it ends the session, as dropping a SearchHandle cancels a search

    // LauncherPort
    fn open_view(&self, gadget: &GadgetId, request: OpenView, sink: ViewSink)
        -> Result<Box<dyn ViewHandle>, OpenRefused>;
    // GadgetsPort
    fn open_settings_view(&self, id: &GadgetId, view: &str, sink: ViewSink)
        -> Result<Box<dyn ViewHandle>, OpenRefused>;

  The adapter has one `struct CoreView { host: Arc<GadgetHost>, gadget: GadgetId, id: SessionId }` that implements the trait by calling today's `GadgetHost` methods, and `Drop` calls `close_view`. Both adapters build it through one function. The host does not change.

  Launcher: `OpenedView.session: Box<dyn ViewHandle>`, calls become `open.session.send(..)`; `close_view` keeps its `self.view.take()` and the drop closes. Settings page: `ViewBlock.session: Option<Box<dyn ViewHandle>>`, the `port` field goes, `close_views` becomes a `clear()`.

  Port methods: 13 become 2. Fakes that test no views implement one method (`Err(OpenRefused::Closed)`) instead of five. Fakes that test views share one recording handle in `test_support/`, for the launcher and the settings page alike.

B. A flat port shared by both windows: `trait ViewsPort { open(gadget, OpenView, sink) -> Result<ViewSession, OpenRefused>; send(&ViewSession, ..); activate(..); .. close(&ViewSession) }` with one adapter `CoreViews`. 13 methods become 8. The 17 launcher fakes lose all view methods. Price: the launcher's `Session` global carries a second port, `PageSource::views` returns an `Arc<dyn ViewsPort>`, every test that builds a launcher supplies one, and the session stays an id pair that the window can pass to the wrong port or forget to close.

C. A shared port for the calls after the open only, each port keeps its own `open` (one reviewer). A window then opens on one port and calls on another. More to wire than B for no gain over it.

D. Hand out the gadget's `Arc<dyn ViewSessions>` from the host and drop the host's six plain forwards (two reviewers, as a step further or alone). It saves about 70 lines in `GadgetHost`, but a caller then holds the lane across a turn-off and turn-on of the gadget, where today every call looks the gadget up again, and `activate` and `open` must stay on the host for the frecency record and the checks. That is a question for the split of `GadgetHost`, not for the ports.

## To decide

1. Shape A, B or leave it. Recommendation: A. It removes the most (11 port methods, 11 forwards, the five settings twins in `FakeGadgets`, the id pair), needs no new wiring through the launcher's session or the page source, and has a precedent in `SearchHandle`. B is the fallback if a handle in a port answer is not wanted. Leaving it costs a second edit for every session call the settings page gains; three open todos widen settings views toward what the launcher has.
2. Whether the drop closes, or an explicit `close(self)`. Recommendation: the drop, as for `SearchHandle`. The settings page today forgets nothing only because `close_views` is called at each of its exits.
3. Whether the messages keep going to a sink or the open returns them as a stream, as `GadgetsPort::changes` and `InstallPort::changes` do. Today a message crosses two channels and two tasks: the lane's tokio channel, `forward_view_messages`, the boxed sink, a `futures` channel that each window builds, and the window's pump task. Returning the stream would remove the closure and the second channel in both windows and in `start_search`. It changes how every view fake drives its session, so decide it with shape A and do it in the same pass or not at all.

## Watch out

- Order of close and open. The launcher closes the old view before it opens the next (`close_view` then `open_view_with`), and the host refuses a second launcher view of the same gadget (`OpenRefused::AlreadyOpen`). With a drop that closes, `self.view = Some(new)` without the `take()` first would open before the old one closed.
- A handle dropped after `Ended` or `Failed` closes a session that is gone. Session ids are never reused per gadget while the process runs, so that must stay a no-op; one test should pin it, with a gadget turned off and on between open and drop.
- `gadget_initiated` and `stamp` of an update stay as they are: the hold-back rule reads them.
- `windows/launcher/view_session_tests.rs` (about 9 000 lines) builds its port by hand. Do this together with or after the scripted launcher fake, or the edit is made 17 times.
- Behaviour is held by `view_session_tests.rs`, `adapters/launcher_tests.rs`, `adapters/gadgets_tests.rs`, `view_item_tests.rs` and the host's tests.

## Against it

The flat port is easy to fake call by call, and a drop that closes hides a host call. The settings page uses five of the eight calls today.

## Done when

- A session call exists once on the app's side, and the settings page and the launcher use the same type for an open session.
- `rg "_settings_view" crates/torchsnap-app/src` finds only the open.
- ADR 0039 has its amending ADR, linked both ways.

Effort: large.

## Relations

- Relates to: [Use the host's view message, excerpt, open request and session id in the app's ports instead of copies of them](01MAT29046SB67EH54J0QYRYW6-use-the-hosts-view-message-excerpt-open-request-and-session-id-in-the.md), the first step; do it before or in the same series
- Relates to: [Give the launcher port one scripted fake instead of fifteen hand-written ones and the demo backend](01M8MJYPJG7TX3RC12X34V00ZQ-give-the-launcher-port-one-scripted-fake-instead-of-fifteen-hand.md), whose fake then covers views through one handle
- Relates to: [Split the gadget host's lib.rs into one file per responsibility](01KR3AKQVMTXDN037M7XJKQ820-split-the-gadget-hosts-lib-rs-into-one-file-per-responsibility.md), which owns the question of the host's own eight forwards (shape D)
