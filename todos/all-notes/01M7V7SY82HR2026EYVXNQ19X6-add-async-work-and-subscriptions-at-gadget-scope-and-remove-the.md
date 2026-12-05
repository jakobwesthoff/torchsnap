---
title: "Add async work and subscriptions at gadget scope and remove the blocking imports"
kind: feature
component: gadget-host
status: blocked
origin: discussion
tags: [gpui-rewrite, api-design, concurrency, performance, security, migration]
---
# Add async work and subscriptions at gadget scope and remove the blocking imports

Step R3 of the gadget UI and API plan. A gadget that waits on the network or a command blocks its own instance today: `http.fetch`, `command.run` and the `blocking` mode of `website-metadata.lookup` hold the instance's mutex for the whole wait, so later keystrokes queue behind them. This step adds application-level async (architecture 7): the host-side `requests` interface and request table, the SDK executor that runs tasks, `Cmd::task` and `Cmd::run` at gadget scope, the `gadget-events` export, and the effects `refresh-search` and `report-problem`. The blocking imports leave the WIT in the same step (Q37) and every gadget that calls them moves to tasks. It is the largest and riskiest R step and comes before any view. Architecture: `plans/gadget-ui2/architecture.md in the GPUI rewrite logbook`, sections 6.5 to 6.8, 7, 8, 13 and 14.2 (R3). The executor and the request table are reused unchanged by U6, which only adds sessions as owners.

## Scope

WIT (both packages take their next 0.x minor, lockstep, architecture 10.2 and 13):

- `torchsnap:host`: new interface `requests`, ungated (each start checks the same manifest grant as the capability's 0.3 import), abridged from architecture 13:

  ```wit
  type request-id = u64;   // minted per gadget, never reused while the process runs
  start-http: func(request: http-request) -> result<request-id, string>;
  start-command: func(binary: string, options: command-options) -> result<request-id, string>;
  start-metadata: func(domain: string) -> result<request-id, string>;
  start-sleep: func(milliseconds: u32) -> result<request-id, string>;   // clamped to >= 50
  cancel: func(request: request-id);   // no `completed` follows; unknown ids ignored
  take-http: func(request: request-id) -> option<result<http-response, http-error>>;
  take-command: func(request: request-id) -> option<result<command-result, command-error>>;
  take-metadata: func(request: request-id) -> option<result<lookup-result, website-metadata-error>>;
  ```

  `http` and `command` keep only their records in the type-only interfaces `http-types` and `command-types`; the blocking `http.fetch`, `command.run` and the `blocking` lookup mode of `website-metadata` are removed (Q37). `website-metadata` returns its favicon as a plain asset reference and has no blocking mode.
- `torchsnap:gadget`: the optional export `gadget-events` (architecture 13), which the host calls for every case it covers:

  ```wit
  variant gadget-event {
    action(string), settings-action(string), setting-changed(setting-change),
    shortcut(string), scheduled(string),
    completed(u64),      // a request a gadget-scope task started is done
    tick(string),        // key of a gadget-scope timer
    extension(extension),
  }
  record gadget-update { effects: list<effect>, subscriptions: list<subscription>,
                         wake: list<session-id>, props: list<prop> }
  record gadget-info { prefixes: list<string>, props: list<prop> }
  describe: func() -> gadget-info;   // once after enable, before ui.describe
  update: func(events: list<gadget-event>) -> result<gadget-update, string>;
  stats: func(item: string) -> result<list<stat-row>, string>;
  ```

  The host calls `update` once with no events right after `enable` (and, once views exist, after `ui.describe`) for the first subscription list. Effects gain `refresh-search` and `report-problem(string)` (typed cases, since R3 lands before the first compatibility promise, 6.5).
- Types R3 has to bring into the package for `gadget-events` (review change S1): from `ui-types`, `setting-change`, `subscription` with its `timer` case (`every(timer)`, `selection`, `setting(string)`, `extension`) and `session-id`. `extension`, `prop` and `value` exist since U1 (where `tree` ships with only `prop` and `value`). `gadget-update.wake` exists from R3 and stays empty until views exist (U4 and U6).
- Interface gate: `requests`, `http-types`, `command-types`, `tree`, `ui-types` join the ungated names (`crates/torchsnap-core/src/wasm/interface_gate.rs`, `UNGATED`), matched per package; the fail-closed rule from U1 stays.

Host (`crates/torchsnap-core/src/`):

- The request table: owner (the gadget; session owners arrive in U6), abort handle, stamp, held outcome. `current_owner` slot in `GadgetState` beside `current_op` (`wasm/runtime/state.rs`). A start never blocks: it checks the grant, mints the id, notes the owner and hands the work to core's runtime. Gadget-owned starts are allowed from R3, any other start is refused. Ids are looked up by (calling gadget, id); a foreign id behaves like an unknown one.
- The async twin of the HTTP send sharing the origin check with the blocking one (`caps/http.rs`; async client in `network/http.rs`). `start-command` runs the command matcher (`caps/command.rs`). Today's capability does not kill its child when the future is dropped: `run_child_with_caps` in `caps/command.rs` spawns without `kill_on_drop` (tokio's default is false), and `SpawnDirs` lives in `run` around `block_on`. So `start-command` runs an async twin that owns the `SpawnDirs` guard inside the spawned future and sets `kill_on_drop(true)`, and a cancel first sends an abort that runs `kill_child_with_grace`. `start-metadata` over `caps/website_metadata.rs`.
- Caps, first values (7.1): 4 running and 32 waiting HTTP, command or metadata requests per gadget (metadata requests count); 16 sleeps for the gadget scope beside 16 per session, each at least 50 ms; gadget-scope timers (`Sub::every`) are capped at 16 per gadget scope like the sleeps, and a subscription over the cap is dropped with a warn record; a start over a cap returns `err` and the awaiting code gets `RequestError::Rejected`; the bound on outcomes the guest has taken but not consumed covers every `take-*` kind; an awaited HTTP request defaults to a 10 s timeout. `start-http` honours a host default response cap of 16 MiB: a guest `max_body_size` may lower it, never raise it, and a response over the cap is an `http-error`. The cap itself lands in U2. Cancel, disable and gadget removal cancel the gadget's requests.
- The per-slot lane, named `GadgetLane` (it was U4's): a gadget-scope entry with the coalescing rule (ticks coalesced per key; actions and completions are barriers), drained on core's blocking pool with `busy_since`, the deadline path of architecture 6.12 and the 2 s `search` skip (a gadget whose lane call runs longer than 2 s is skipped by `search`). Gadget-scope and session work share this one lane; U4 adds the session entries to `GadgetLane`. A result action keeps an awaited job: the launcher awaits the batch result that contains it.
- Stamps per call (6.6): a request inherits the newest stamp among the batch's user-caused events (actions, settings actions, shortcuts; on the view side query, selection and open) and among its completions that carry an inherited stamp, through any number of awaits until 10 s after the user event (Q15). Ticks, scheduled tasks, setting changes and sleep completions never contribute. A call without such events gives no stamp, and requests a task starts after a stampless completion inherit nothing. A gadget-scope batch's effects are judged the same way.
- `refresh-search` (6.5, 14.2): re-runs one gadget's `search` in the current search generation for its stored query, sends its batch through the active search's sink and is dropped when the generation moved (`entry_store.rs`, `wasm/runtime/instance.rs`, `search_generation`). A refresh carries no stamp, runs no effects, runs at most once per gadget per 250 ms and never while that gadget's keystroke search runs. The launcher applies the dwell rule to result rows a refresh changed: an Enter or slot key within 400 ms of a change to the selected row's title, subtitle or command is dropped, and the same holds for the shown inline view: a refresh that changed its owner gadget, key, title, content or any slot message drops an Enter or slot key within 400 ms. The footer text is "Changed, press again". The app side of the re-run is not verified (architecture 17.2).
- `report-problem(text)` shows its text in Settings under the gadget's switch, like a failed `enable` (Q38).
- Effects honoured per gadget-scope entry point (architecture 6.5, gadget-scope columns). A setting change, a scheduled task, a tick and a task message honour `refresh-search` and `report-problem`. A task message with an inherited stamp also honours `dismiss` and `show-message`. `open-view` and `open-settings` need a direct stamp. `set-query` and `select` are dropped. Every drop writes a warn record naming the effect and the entry point.
- Search prefixes (decision of Jakob, 2026-11-20): `gadget-events` gains `describe: func() -> gadget-info` with `record gadget-info { prefixes: list<string>, props: list<prop> }` (architecture 13), which reports the gadget's `Gadget::PREFIXES`. The host calls it once after `enable`, before `ui.describe` and before the gadget takes part in any query. Host checks: the prefix shape rules (1 to 8 characters after cleaning, the first or last character is not a letter or digit; no prefix starting with a bundled one for non-bundled gadgets) and the cross-gadget rules (the longest prefix wins between gadgets, `gadget_host.rs` prefix lookup; the duplicate-prefix refusal of architecture 3.1 applies, and conflicts show in Settings). The Settings page lists each gadget's search prefixes, drawn by the host, with conflicts (`crates/torchsnap-app/src/windows/settings/`).
- Gadget-scope subscriptions (`every`, `setting`) and host event sources as `extension` subscription kinds (6.7). Setting changes reach `gadget-events` from the settings dispatcher after the gadget-scope handler returned.

SDK (`gadgets/gadget-sdk/src/`): the executor of architecture 7.2 with the gadget as owner (one thread, wake-ups only when the host delivers a completion, outcomes taken in `deliver`); the SDK drives the executor with one rule on every path (`start`, each gadget event, `completed`): after `update` (or `start`) it spawns the returned tasks, then loops {run; feed each finished task's message to `update`; spawn its tasks} until no task of the current owner is ready, bounded at 64 rounds per event, and at the bound it reports the owner in `wake` so the host schedules another call. The host honours that owner in `wake` (or `wake-gadget`) even when it is the calling owner: once, as "state changed", one more coalesced call with no events, so a ready loop is paced by the lane and does not spin. A `gadget-events` call with no events (what `wake-gadget` produces) also runs the woken tasks through the same drive loop, and the leftovers of a round-bounded owner show in `wake` of other calls until drained (spike result, `plans/rw-u0guest-findings.md` section 2, in the GPUI rewrite logbook: the executor compiled for `wasm32-wasip2` with std only and passed nine scenarios); `Cmd::task`, `Cmd::run`, `Cmd::cancel`; `http::fetch_async`, `command::run_async`, `website_metadata::lookup_async`, `time::sleep`; `RequestError` (`Rejected(String)` or `Failed(E)`); `Cmd::refresh_search()`, `Cmd::report_problem(text)`; `testing::pending()` and the answers at gadget scope (`testing::answer_http`, and `testing::http_ok`, a 200 fake with a body, beside it). `define_gadget!` forwards `gadget-events`. R2's mapping of settings calls moves from `handle-message` to `gadget-events`.

Gadgets that block today and turn "ask and wait" into "state, a task and `refresh-search`" (call sites by file and symbol; line numbers of the architecture have drifted):

- bangs: `http::fetch` in `import_from_best_source` / `try_import_from_network` and the settings refresh in `gadgets/bangs/src/lib.rs`. From R3 it imports the bundled list synchronously in `start` and refreshes from the network with `Cmd::run("refresh", refresh_from_network())` (architecture 7.5, D3). Whether `import_bangs` replaces the bundled rows when the network list arrives is unverified.
- zerotier: `http::fetch` to the local daemon in `enable`, in `search` behind a 1 s cache and in `execute` (`gadgets/zerotier/src/lib.rs`).
- awake: `command::run` of `osascript` in `search` behind a cache and in `execute` (`gadgets/awake/src/lib.rs`, `gadgets/awake/src/backend/amphetamine.rs`).
- open-url: the blocking metadata lookup in `search` (`lookup_blocking` in `gadgets/open-url/src/lib.rs`). Its bare-domain results exist only if the host can reach the domain, so they must appear without another keystroke: that is what the task and `refresh-search` give it (the problem the cancellation todo below describes).
- template: off the blocking imports, as a model for authors.

An `execute` that waits for its work and then dismisses (awake starting a session, zerotier joining a network) answers at once and lets a task do the work.

Settings actions (from R2): a settings action also honours `report-problem`, `refresh-search` and tasks once this step builds them (architecture 6.5, gadget-scope columns). The host sends a settings action as the only event of its `gadget-update` call, since that call carries effects and an `Err` per batch. R2's interim SDK gate for `SettingsAction` becomes a mirror of core's `apply_effects`, like `execute` and shortcuts, and the `{"kind": ...}` payload R2 adds to `handle-message` goes with the separate `stats` function and `settings-action` event.

## Breaks

Both packages' next minor, lockstep; a gadget built against the previous minor stops loading. "Breaks" here means builds from outside the repository stop loading; none exist before U7 (Q31). The bundled gadgets, the workspace's other gadgets and the fixtures under `crates/torchsnap-core/tests/fixtures/` are rebuilt in lockstep in this step, which Q31 accepted for every 0.x minor. Build with `just build-test-fixtures`.

## Decisions

- 2026-11-20, maintainer: application-level async; `Cmd::run` where the result lands in a capability, `Cmd::task` plus `update` where it changes state; no `async fn start`, no async exports; HTTP, commands and sleep awaitable, local capabilities including SQL synchronous (D3).
- 2026-11-20, maintainer: the blocking `http.fetch` and `command.run` go as soon as their alternative exists, in R3 (Q37).
- 2026-11-20, maintainer: a failure after start shows in Settings under the gadget's switch (Q38).
- 2026-11-20, maintainer: a stamp lasts 10 s across awaits (Q15).
- 2026-11-20, Jakob: O4 decided as option (b): the launcher closes at Enter and an error goes to the gadget's console only, for work that used to block `execute` (`awake 1h`, joining a ZeroTier network). The busy-indicator variant, option (a) of architecture 16.2, gets its own later todo, filed by the lead.
- 2026-11-20, Jakob: search prefixes come from code: a const `PREFIXES` on `Gadget` (R1), reported through a gadget-scope `describe` on `gadget-events`; `[gadget] prefixes` leaves the manifest (R6). The host checks them by the prefix shape rules and the cross-gadget rules; the Settings page lists each gadget's search prefixes, host-drawn, with conflicts.
- 2026-11-20, maintainer: R1 comes first among the R steps (Q36).
- 2026-11-20, lead: both packages stay at 0.x until U7, so removing the blocking imports is a minor, not a new major (L3).
- 2026-11-20, lead: the executor is the SDK's own, not `futures::executor::LocalPool` (7.2).

## Open questions

- Which host event sources come first as `extension` subscription kinds.
- Whether a `Cmd::run` task may return effects (an output of `Result<Cmd<Never>, String>`).

## Done when

- A gadget reports its prefixes through `describe`; a prefix that breaks a shape rule or collides with a bundled prefix (non-bundled gadget) is refused with the reason, the Settings page lists prefixes and conflicts, and tests cover each rule.
- A gadget-scope task can await `fetch_async`, `run_async`, `lookup_async` and `sleep`, ends in a message that reaches `Gadget::update` through `gadget-events`, and is dropped and cancelled when replaced under its key, on disable and on removal. `Cmd::run` logs an `Err` as a warn record naming the key.
- The blocking `http.fetch`, `command.run` and `blocking` lookup are gone from the WIT; no gadget of the workspace and no fixture imports them.
- Host tests: a sleep then `dismiss` in a call without user events is dropped; the lane coalesces ticks per key and treats actions and completions as barriers, a result action's job is awaited by the launcher, `busy_since` and the deadline path take a stuck instance out without calling the guest, `search` skips a gadget whose lane call runs longer than 2 s; grant check on every start (a refused start answers `err` and the awaiting code gets `RequestError::Rejected`), request caps, foreign request ids behave like made-up ones, cancel stops the work and sends no `completed`, stamp inheritance through awaits and its break by a sleep, `refresh-search` (dropped when the generation moved, 250 ms rate limit, not during the gadget's own keystroke search, no effects run, dwell on changed rows), `report-problem` shows in Settings, the gate lists the new ungated interfaces.
- A test that a task whose start is refused, and whose message spawns a second task that starts a request, has issued both starts by the end of the call.
- A test that a woken task runs on a call with no events.
- A test that the 17th gadget-scope timer is dropped with a warn record and the 16 earlier ones keep firing.
- A test that cancelling a `start-command` request kills the child and keeps the spawn directories until it has exited.
- SDK tests with the harness: tasks answered by fakes, replaced and cancelled tasks, the order of completions and messages, a dropped `Cmd` warns.
- The five gadgets listed above work without blocking imports; typing fast in open-url no longer queues behind a cold lookup; awake and zerotier actions close the launcher at Enter and send an error to the gadget's console only (O4, decided). `just fullcycle` is green. CHANGELOG entry under `Changed` if the behaviour of those gadgets is visible to users.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
- Depends on: [Move gadget state into one value with a single Gadget trait](01M7V7QT1TFQRDAY6DMGVH9TNZ-move-gadget-state-into-one-value-with-a-single-gadget-trait.md)
- Depends on: [Spike the open technical questions of the gadget API rebuild](01M7V7PC1ZG5TZC4MGAA1H4KR6-spike-the-open-technical-questions-of-the-gadget-api-rebuild.md), for the executor build and the package split result
- Relates to: [Add host-side cancellation to blocking host imports](01KQF7H3R969ZKC9G2QMK7FBSR-add-host-side-cancellation-to-blocking-host-imports.md), the blocking imports it wants to cancel go away here
- Relates to: [Find out whether a slow gadget blocks the whole result list or only its own row](01KQF7H3R969ZKC9G2QMK7FBSQ-find-out-whether-a-slow-gadget-blocks-the-whole-result-list-or-only-its.md), the same open-url stall
- Relates to: [Blocking metadata lookups can stall about 8 seconds and cached lookups park threads](01KWG1Z574BRZA6N2FFJNHVG9H-blocking-metadata-lookups-can-stall-about-8-seconds-and-cached-lookups.md), the blocking mode goes
- Relates to: [Redirects and DNS rebinding let HTTP gadget requests bypass the origin allowlist](01KWH4J9BPTRAYF451YZD2145M-redirects-and-dns-rebinding-let-http-gadget-requests-bypass-the-origin.md), the async HTTP twin shares the origin check
- Relates to: [HTTP gadget requests read response bodies with no size limit by default](01M4HJWEFNPQ1XH70D1MTDZXQY-http-gadget-requests-read-response-bodies-with-no-size-limit-by-default.md), the async twin needs a body cap
- Relates to: [Per-rule command limits for timeout, output and stdin are parsed but never enforced](01KWG1AJRVFSMXYJMM7BVCS04B-per-rule-command-limits-for-timeout-output-and-stdin-are-parsed-but.md), `start-command` runs the same capability
