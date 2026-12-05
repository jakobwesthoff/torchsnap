---
title: "Let launcher views run async tasks owned by their session"
kind: feature
component: gadget-host
status: blocked
origin: discussion
tags: [gpui-rewrite, api-design, concurrency, security]
---
# Let launcher views run async tasks owned by their session

Step U6 of the gadget UI and API plan.

A view's `update` answers at once; code that waits runs in a task: `Cmd::task(key, async { .. })` when the result changes the model (it ends in a message for `update`) and `Cmd::run(key, async { .. })` when it only lands in a capability. Step R3 builds the host's request table, the `requests` interface and the SDK executor with the gadget as the only owner. This step lets a launcher session own tasks and requests too, so a view can call `http::fetch_async` from its first line, and closing a session cancels what it waits on. The design is `plans/gadget-ui2/architecture.md` in the GPUI rewrite logbook (sections 6.4 to 6.6, 7.1 to 7.3, 11.8, 11.9, 14.2 "U6").

## Scope

**WIT, `torchsnap:gadget`'s next 0.x minor** (section 13): the `completed(u64)` case in `ui-types.event`, carrying a `torchsnap:host` request id; the outcome is read with `requests.take-*` because no package uses a type of the other. No record changes here: `view-update.wake` (other sessions of the same gadget whose tasks a waker of this call woke) exists since step U4, with `wake-gadget`, and stays empty until this step brings tasks.

**Host** (7.1, 7.2, 9.5):

- Sessions become request owners in the host's request table: starts from `open` and `update` calls are owned by the running session. R3 did not add the owner slot the architecture places beside `current_op`: its `RequestTable` (`crates/torchsnap-core/src/wasm/runtime/requests.rs`, one per instance, ids from a counter shared by the slot) has no owner, and `GadgetState` (`crates/torchsnap-core/src/wasm/runtime/state.rs`) holds only `current_op` and `requests`. This step adds the owner to the state and to each table entry. Session-owned starts are allowed from this step; any other start is refused.
- Closing a session cancels every request it owns on the host, whether or not the guest's `close` runs. Request ids are per gadget and looked up by (the caller's `GadgetState.gadget_id`, id); a foreign id behaves like an unknown one.
- `view-update.wake`: the host takes it from every result (a refused tree and a result it discards because the calling session closed included), looks each id up by (caller, id), ignores unknown and foreign ids, takes at most 8, and marks each named session "state changed": one `update` with no events and no stamp, coalesced in the lane. The calling session in its own `wake`, and `wake-gadget` from a gadget-scope call, is honoured once as "state changed": one more coalesced call with no events.
- The `completed` event is a barrier in the lane's coalescing rule (6.4). The host keeps an outcome until the guest takes it or the guest call that delivered its `completed` returns.
- Caps already set in R3 apply per gadget across its sessions: 4 running and 32 waiting HTTP, command or website-lookup requests, counted together (`RUNNING_NETWORK_REQUESTS`, `WAITING_NETWORK_REQUESTS` in `requests.rs`), and a 10 s default timeout for an awaited HTTP request (`AWAITED_DEFAULT_TIMEOUT` in `caps/http.rs`). R3's sleep cap is 16 per gadget (`SLEEPS`), each at least 50 ms (`SHORTEST_SLEEP_MS` in `wasm/runtime/host/requests.rs`); architecture 7.1 asks for 16 per session, which this step adds.
- Stamps (6.6): stamps are per call: a request started in a call inherits the newest stamp among that call's batch of user-caused events (query, selection, open, actions) and of completions that carry an inherited stamp, until 10 s after the user event, through any number of awaits. Sleep completions, ticks and messages never contribute a stamp. A task's tree still takes the dwell rule (9.6): inherited stamps and the dwell exemption are different things.

**SDK** (7.2, 7.3): R3's executor (`gadgets/gadget-sdk/src/executor.rs`) already has per-owner ready queues, `drop_owner`, `deliver` and `run(current, ..)`, with `Owner::Gadget` as the only owner. Extend it with `Owner::Session(SessionId)`, `woken_elsewhere(current)`, `drop_owner` on `ui.close` (before the author's `close`), and the driving in `ui.open` and `ui.update`, one rule for `open`, each event and `completed`: after `update` or `open`, spawn the returned tasks, then loop { `run`; feed the finished messages to `update`; spawn } until no task of the session is ready, at most 64 rounds per event; at the bound the session goes into `wake`. A `completed` event first calls `deliver`. A `view-update` call with no events (what `wake` produces) also runs the woken tasks through the same drive loop. Leftovers of a round-bounded session show in `wake` of other sessions' calls until drained. A task key is per session; a new task under a running key drops the old one and cancels what it waited on. The SDK holds no borrow of its session map while author code runs (it takes the model out for the call).

**Native views** (11.8): `ViewHost` drives tasks itself. Each `Cmd::task` or `Cmd::run` of a native view is a `Send` future spawned on core's runtime; its output is queued into the session's lane as a host-side completion carrying the message, which the lane hands to `update` like `completed` in WASM; a replaced key or a closed session calls `JoinHandle::abort`. Keys, owners and ordering are those of 7.2.

**Testing aid** (11.9): `session.pending()` lists the requests the session's tasks wait on, `session.answer_http(response)` resolves the oldest. Two tests every view gets from the harness's own suite: a batch of a completion followed by an action sees the model the task's message produced, and a task returned from `open` issues its start inside the open call.

Effect matrix (6.5): "tasks" in a `View::open` and a `View::update` call are honoured from this step, with or without a stamp.

## Breaks

No build outside the repository breaks, since none exists before step U7. `torchsnap:gadget` takes its next 0.x minor (the new `completed` event case), so built gadgets stop loading until rebuilt; the bundled gadgets, the other gadgets of the `gadgets/` workspace and the test fixtures are rebuilt in the same step, which Q31 accepted (section 10.2, 14.2).

## Decisions

- 2026-11-20, maintainer: application-level async. `Cmd::run` where the result lands in a capability, `Cmd::task` plus `update` where it changes state; no `async fn start`, no async exports; HTTP, commands and sleep awaitable, local capabilities (SQL included) synchronous (D3).
- 2026-11-20, maintainer: a stamp lasts 10 s across awaits (Q15).
- 2026-11-20, maintainer: the blocking `http.fetch` and `command.run` go as soon as their alternative exists, in R3 (Q37).
- 2026-11-20, lead: the executor is the SDK's own, about 200 lines, no dependency, no threads (7.2); a polling view declares a timer with `Sub::every` rather than a task that re-arms itself (6.7).

## Open questions

None open for this step. R3 (branch `rw-r3async`) built the executor and the request table at gadget scope, so this step's SDK and host work starts from R3's code. Of the two points section 17 listed as unverified, R3 settled the first: a cancelled command is killed (`Stop::Kill` in `wasm/runtime/requests.rs`, `9f7693f3`). The cost of one JSON string per action per item per render is still unmeasured.

## Done when

- Core tests: a completion within 10 s of a keystroke swaps the selected item and Enter 100 ms later is dropped (dwell); a completion selects another key and Enter 100 ms later is dropped; a sleep then `dismiss` in a call without user events is dropped; a task finishing 2 s after Enter with `open-settings` is dropped with a warn record; a foreign request id and a foreign session id for `cancel`, `take-*` and `wake` behave like made-up ones; closing a session cancels its requests even when its `close` never runs; `wake` honours at most 8 ids; a closed session's result still has its `wake` and subscriptions applied.
- SDK tests on the host target with the `testing` feature: the two harness tests above; a woken task runs on a call with no events; a task refused at start whose message spawns a second task that starts a request has issued both starts by the end of the call; a replaced task key cancels the first request; a task panic ends the session through the crash path.
- Native views: the same keys, owners and ordering as WASM, `abort` on replace and close.
- In the running app: a view that fetches over `http::fetch_async` keeps typing and arrow keys responsive while the request runs and shows its result when it arrives.
- `just fullcycle` green; `CHANGELOG.md` entry under `[Unreleased]`; torchsnap-docs `next` documents tasks in views.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
- Depends on: [Add launcher views with lists driven by gadget sessions](01M7V7QKZ85R1RE17W56QA63AQ-add-launcher-views-with-lists-driven-by-gadget-sessions.md)
