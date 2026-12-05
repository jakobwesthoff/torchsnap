---
title: "Fold the API review into the 1.0 lockstep before the freeze"
kind: plan
component: gadget-sdk
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, api-design]
---
# Fold the API review into the 1.0 lockstep before the freeze

The API review of 2026-11-21 (reviewers OA and FA, logbook `plans/api-review-ledger.md`, every id below with evidence and the agreed fix) found shapes that the 1.0.0 freeze of step U7 would lock in. Each item lands in U7's last 0.x lockstep commit (C4) or before the freeze; U7's plan (`plans/rw-u7-plan.md`) takes them as its change list, and architecture section 13 is updated to the result before C4 (OA17).

## Agreed changes

- (OA2) Effects carry their Cmd boundary: `effects: list<list<effect>>` in gadget-update and view-update; the host judges each inner list and drops it whole on an unknown extension without `optional: flag(true)` (architecture 5.4); tests per entry point and a two-event batch test.
- (OA5) Every growable export takes an input record ending in `props`: `search(request: search-request)`, the update state, `stats-request`, a close-info for `ui.close`; enable, disable and the two describes stay bare, with the reason in U7's ADR. The SDK keeps the author-facing signatures. J1's rename can ride along.
- (OA6) `requests.start-*` return a typed `start-error` (permission-denied, invalid, busy, not-in-call, other); the services' start-time cases that never reach `take-*` are removed in 0.x after a per-case check; `http-error.permission-denied` stays, documented for a redirect or resolved address outside the grant (both refusals are in place). U7's WIT doc comment of `http-error.permission-denied` (`gadgets/gadget-sdk/wit/deps/host/host.wit`) says today "Message is the rejected origin". It must also cover a redirect hop off the list (the message is that hop's origin) and a private destination (the message is the refusal text, `<origin> is a private address` for a hop, `<host> resolves to the private address <address>` for a DNS answer), as the netredir doc note `plans/doc-notes/netredir.md` states; `website-metadata-error.permission-denied` goes (the gate refuses the import). SDK `RequestError` split, non_exhaustive, with a separate `Lost`.
- (flaky-command follow-up, 2026-11-21) `command-result` gets a field that says the output may be incomplete: the host already knows it as `output_incomplete` (`CommandResult` in `crates/torchsnap-core/src/caps/command.rs`; a process the command started still held the pipes when the 500 ms drain grace ended), but `command-result` in `gadgets/gadget-sdk/wit/deps/host/host.wit` has no such field. The SDK's `CommandResult` follows, and the docs sentence of the todo on the command output in the author docs is rewritten with it.
- (OA7) `catalog.publish` returns a publish-outcome (accepted, cut, reason, props); the SDK forgets its last-published copy on refusal and surfaces the outcome (a warn by default, a hook for report-problem).
- (OA3, OA4) `search-response` gets a typed `wake-gadget` and `open-request` a `collection: option<collection-state>` (done in U4's 0.9.0); the remaining record props and extension kinds are registered in new `records` and `extensions` sections of vocabulary.json (extensions empty at 1.0), pinned by a conformance test and rendered in U7's levels table.
- (OA12) The WIT doc of `view-update.wake` names the self-wake (own id, 50 ms floor, at most 8, unknown ids ignored); gadget-update.wake points to wake-gadget.
- (OA13) `stats` returns a tree (a ts.facts node); `timer` gains `props`; setting-change, prop, extension and image-bytes are confirmed final with one line of reason each in the ADR.
- (OA14) host.wit's package header states once that importing a gated interface without its grant refuses the gadget at load, and lists the gated interfaces; the website-metadata and opener docs follow; U7's doc note carries the four refusal shapes as a table.
- (OA15) A manifest addition within 1.x raises the gadget package line (content unchanged) in the same release; U7's check R6 accepts such a bump and the release guard flags a manifest schema change without one (J4, J5 in the questions file).
- (OA16) "command" names the action payload in every WIT doc and architecture 13; the settings item's `message` is described as its id.
- (OA18) `fs-error` gains not-downloaded, too-large(u64), not-a-file; permission-denied's doc says the text names no path; assets-error's doc is audited.
- (OA19) A typed `sql-error` (full, too-large, busy, constraint, invalid, other) on execute and query, classified by one function in gadgets/gadget-sql that the host and the SDK fake share; the SDK testing harness can inject busy; `connection` returns a result instead of trapping.
- (FA3) The model crate's value enums, Slot, Icon, ImageRef, CollectionLayout, TaskKind, Action and Actions get `#[non_exhaustive]`; the `*Node` structs leave the author-facing `ui::` re-export for a model module without a stability promise; a source-scan test pins it.

- (FA13) The placement rules and the refuse-or-repair split move into vocabulary.json (per kind: contexts, max per tree, needs-key, children arity; per rule its outcome), checked against the validator's constants by a conformance test; U7's released copy and check include them (within 1.x a rule may only loosen); U7's ADR states that a tree a 1.0 host shows, every 1.x host shows; the levels table gains the placement columns.
- (FA15) The SDK event names agree before 1.0: GadgetEvent::SettingChanged and Event::Selected { stop } (done on the U4 branch).

## Jakob's decisions (2026-11-21)

- Not 1.0 yet. U7 makes every change this list and the questions below need for a stable 1.0, but the packages stay 0.x; Jakob declares 1.0 later in a release of its own. Until then breaks are allowed.
- Release guard (follow-up asqr session, 2026-11-21): the guard's checks go live now. Before 1.0 a breaking change stays possible by switching the check off explicitly for that change, documented in the README and wherever else needed, so every break is noticed.
- J1: the WIT `search` becomes `query` in U7, together with OA5's input record. The SDK follows: `Gadget::search` becomes `Gadget::query`.
- J1 widened (2026-11-23, Jakob, asqr 01M83THQCK1FW9HY2X2JQMXS3Z): everything becomes `query`, not only the function: the interface, the function, the records (`query-request`, `query-response`) and `refresh-search` (to `refresh-query`). Jakob also asked for a look at the whole API, since the API is refactored anyway: "Schau dir die ganze API nochmal an und schlag mir was in asqr vor". A whole-API proposal is being prepared (logbook `plans/api-proposal-2026-11-23.md`) and goes to Jakob before U7 codes; decided below under "Whole-API decisions".
- J5: a manifest addition raises the package line (OA15), with the 0.x caveat above.
- J7: a gadget built for a newer API than the host is refused at install and load with a "needs a newer Torchsnap" message.
- J8: changes stay possible until the first release ships the version.
- J12 (SA6b): U7 brings an author tool (or cargo subcommand) that builds, copies the wasm, stamps the API version and packs; `just build-gadget` calls it.
- J13: redirect hops and resolved private addresses are checked, refused as `http-error.permission-denied` (item netredir, before C4).
- J10 (a): `open-url`, `open-path`, `reveal-path` and `clipboard.write-text` need a user activation. The activation check uses its own short window, not the 30-minute stamp lifetime that the limits item sets for show-message and dismiss.
- J10 window (2026-11-23, Jakob): the user-activation window is 30 seconds from the key press, also for requests that the action started.
- J11 (a): views get actions of their own, shown in the footer (view-scoped actions).
- J2: a Unix-socket transport does not go into the HTTP request; if a gadget needs it, it gets its own capability and its own API.

## Whole-API decisions (2026-11-23)

The whole-API review (logbook `plans/api-proposal-2026-11-23.md`, proposals P1 to P19 with current and proposed shapes, costs and the step of U7 each rides) is decided. All of it fits U7's lockstep on 0.11.0, so no extra rebuild. Lead calls (Jakob delegated the rename's shape) and Jakob's answers (asqr 01M83W43D8T2DGJRKXZPQ3MKFG):

- (P1, Jakob confirmed) The export is `interface query { describe: func() -> query-info; answer: func(request: query-request) -> query-response; }`, not `query.query`; the effect `refresh-search` becomes `rerun-query` (not `refresh-query`, which beside `set-query` reads as "change the text"). SDK: `Gadget::query`, `QueryRequest`, `QueryResponse`, `Cmd::rerun_query()`, `QueryGuest`, `testing::query`; the SDK module `search` goes. "Search" stays the word of the app and the user docs. This replaces the separate rename todo, deleted with this change.
- (P2, lead) `requests` splits by capability: `requests` keeps `request-id`, `start-error`, `start-sleep`, `cancel`; new gated interfaces `http` (`start`, `take`) and `command` (`start`, `take`) hold what the type-only `http-types` and `command-types` held, which go; `website-metadata` gains `start-fetch` and `take-fetch`. A missing grant is a load refusal for every capability; `start-error.permission-denied` stays for per-call refusals.
- (P3, lead; overturns the lead's own Q1/D2 decision that host records stay final) A type-only host interface `props` (`value`, `prop`); `http-request`, `http-response`, `command-options`, `command-result`, `file-metadata`, `cache-entry` and `frecency-item` end in `props: list<prop>`; unknown props are ignored on both sides; C4 registers them.
- (P4, lead) `command-result.timed-out` (always false) goes; `output-incomplete: bool` comes (the flaky-command line above).
- (P5, Jakob) `insecure-tls` stays as it is for now and is decided again before 1.0 (todo on gating insecure TLS).
- (P6, lead) `frecency.top-items(view: option<string>, limit)`, `frecency-item { key, score }`; the host's `view:<view>:<key>` format leaves the contract; the SDK frecency-key helper todo shrinks or goes.
- (P7, lead) Prefixes come from `query.describe` (`query-info { prefixes, props }`); `gadget-events.describe` and `gadget-info` go.
- (P8, Jakob) `[[tasks]]` becomes `[schedules.<id>] cron = "..."`; every manifest id (schedules, shortcuts, settings items) and every `View::NAME` follows the gadget-id charset (lowercase ASCII letters, digits, inner hyphens), checked by the manifest parse and the host's describe check; setting keys are exempt. Closes the task-id todo 01KWFZ4KKAQ7SPWNM2NCKET1G6.
- (P9, Jakob) A settings-page item's `message` becomes `id`.
- (P10, Jakob) `sql-storage = true` goes (`[storage.sql]` is the grant); `settings` and `frecency` are ungated and their keys go; `icon-cache` becomes `app-icons`; `path-resolver` stays gated and its WIT doc is fixed.
- (P11, lead) One set of host error case names: `permission-denied(string)`, `invalid-<what>(string)`, `not-found`, `io(string)`, `timeout`, `other(string)`; `backend-failure` goes, `opener-error` gains `invalid-path`, `assets-error.io-error` becomes `io`.
- (P12, lead) `tree.root` goes; the root is node 0.
- (P13, Jakob) SDK: `Gadget::query(&self, request: &QueryRequest)` and `Gadget::stats(&self, request: &StatsRequest)`, both request structs `#[non_exhaustive]`.
- (P14, lead) The author `ui` module holds builders only; validator, encoder, `Valid*`, report types and `dump` move with the `*Node` structs (FA3, C6).
- (P15, lead) One SDK module per capability named like its WIT interface, no `*_host` names in the prelude, an HTTP request builder.
- (P16, Jakob) SDK async helpers lose `_async`: `http::fetch`, `command::run(..).output()`, `website_metadata::lookup`.
- (P17, Jakob) The effect `close` becomes `close-view` (`Cmd::close_view()`).
- (P18, lead) Units in names: `timer.interval-ms`, `start-sleep(duration-ms)`, `max-body-bytes`, `logging.log(.., duration-us)`.
- (P19, lead) `filesystem.read`, `exists`, `metadata`.

## Landed elsewhere

- J3 (gadget ids: hyphenated reverse-domain, no dots, a refused id names the id to use, `--` allowed) and J4 (`version` semver, unknown top-level keys warn, unknown `[permissions]` keys refuse): in the shared manifest rules, ADR 0127 (`gadgets/gadget-manifest`).

## Open with Jakob

OA9/J9 (SQL rules in the promise) and J6 (limits only raised) are deferred by Jakob.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
- Relates to: [Make both gadget packages 1.0.0 with the additive-only promise](01M7V7V4PMH270VXMTR8972F2S-make-both-gadget-packages-1-0-0-with-the-additive-only-promise.md)
