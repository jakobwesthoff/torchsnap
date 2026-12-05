---
title: "Add launcher views with lists driven by gadget sessions"
kind: feature
component: ui
status: blocked
origin: discussion
tags: [gpui-rewrite, api-design, security, accessibility, ux]
---
# Add launcher views with lists driven by gadget sessions

Step U4 of the gadget UI and API plan.

A gadget can open a view in the launcher's content area: a session in the Elm shape (`open`, `update`, `view`, `subscriptions`, `close`) whose model lives in the gadget, whose tree the host validates and draws, and whose keys, focus, selection, scroll, Escape, footer and accessibility tree stay with the host. This step builds the whole session machinery and the first collection (rows), and migrates the two gadgets whose views are small: the calculator behind `=` and hello-world. Larger collections, the grid, the detail pane and images follow in step U5, async tasks in views in step U6. The design is `plans/gadget-ui2/architecture.md` in the GPUI rewrite logbook (sections 3, 4, 6, 8, 9, 11, 12.1, 13, 14.2 "U4"); this todo carries what an implementer needs and cites the section for the rest.

## Scope

Everything below is U4's list from section 14.2. Names and numbers are proposals of the architecture unless marked as today's code. "R3" points at code of step R3 (branch `rw-r3async`, ADR 0119), which lands before this step; its paths are read there on 2026-11-20 at `f10564b5`.

**WIT, `torchsnap:gadget`'s next 0.x minor** (section 13). The `ui` export, the `ui-host` import and the view types of `ui-types` (`open-request`, `view-info`, `collection-state`, `host-state`, `event`, `view-update`). `subscription`, `setting-change` and `session-id` already arrive with R3, `prop` and `value` with U1, the node types with U3. The signatures:

```wit
interface ui {
  describe: func() -> list<view-info>;   // once after `enable`, before any query
  open:   func(session: session-id, request: open-request) -> result<view-update, string>;
  update: func(session: session-id, events: list<event>, state: host-state) -> result<view-update, string>;
  close:  func(session: session-id);
}
interface ui-host { notify: func(session: option<session-id>, message: string); }
// ui-types (new here: all but session-id, subscription, setting-change): session-id (u64), view-info { name, prefix, record-frecency, props },
// open-request { view, argument, query, props }, host-state { resend, collection, props },
// collection-state { start, count, selected, props },
// event: query-changed | selection-changed | action | tick | setting-changed | message
//        | extension   (`completed` arrives in step U6),
// subscription: every(timer) | selection | setting(string) | extension,
// view-update { render, images, effects, subscriptions, wake, wake-gadget: bool, props }   (`wake` is empty until step U6 brings tasks)
```

Effects and `view-request` exist since step U1 and `refresh-search` and `report-problem` since R3. This step adds no `effect`, `subscription` or `session-id` type. Every closed type that may grow ends in `extension` or `props` (section 10.5). Package, tree and model-crate pieces come from earlier steps (the `tree` interface and the validator from step U3).

**Author API** (section 11.4 to 11.7): the `View` trait with `NAME`, `PREFIX`, `RECORD_FRECENCY`, `Context`, `Msg`, `open`, `update`, `view`, `subscriptions`, `close`; `Event`, `OpenRequest`, `ViewRequest`, `Sub`, `notify::<V>(&msg)`, and the one wiring macro `define_gadget!(X)` or `define_gadget!(X, views: [A, B])` in the SDK (`gadgets/gadget-sdk/`). The form without views emits the empty `ui` impl (`describe` returns an empty list), since the SDK world exports `ui`; `define_views!` and `impl_noop_views!` do not exist. The macro keeps each session's model, last subscriptions, last tree hash and sent image keys in a `thread_local` map by session id and runs the loop of section 6.1: the author's `update` once per waiting event in order, then `view` and `subscriptions` once. The SDK hashes the encoded tree and returns `render: none` when it equals the last one it sent; `resend` clears that memory.

**Routing and describe** (3.1, 3.3): the host calls `ui.describe` once after `enable` succeeds and keeps the answer until disable; core `route(prefix)` picks the view by longest prefix. R3 built the same for search prefixes: `Gadget::PREFIXES` reaches the host through `gadget-events.describe`, `crates/torchsnap-core/src/wasm/manifest/prefix_rules.rs` checks their shape, and `prefix_owners` and `prefix_claims` in `crates/torchsnap-core/src/gadget_host.rs` route a prefix two gadgets claim to the bundled one, else the one that started first. This step applies those rules to view prefixes too. Rules for what `ui.describe` returns: every view prefix is 1 to 8 characters after text cleaning, and its first or last character is neither a letter nor a digit (`=`, `:`, `!`, `gh ` and `tpl:` pass; `g`, `pass` and `1` fail); a gadget outside `bundled.toml` may not take a prefix that starts with a bundled gadget's prefix (no `:s` under `:`), and both rules fail the enable with the reason in Settings; view `NAME`s are non-empty and unique within the gadget; a prefix that another view or one of the gadget's own search prefixes (`Gadget::PREFIXES`) already uses fails the enable with the reason in Settings under the gadget's switch; a prefix that an already enabled gadget holds (view prefix or search prefix) is not routed to the later gadget (the cross-gadget rule for equal prefixes): bundled gadgets win, otherwise the gadget enabled first. The later gadget still enables, its view stays reachable by action, and Settings shows the conflict under its switch. Each case gets a test. No `[views]` table in the manifest; the empty frame shows until the first tree.

**The lane and sessions** (6.3, 6.4, 6.11, 6.12): R3 built the per-slot `GadgetLane` for gadget scope (`crates/torchsnap-core/src/wasm/runtime/lane.rs`: one queue of jobs, the `draining` flag, `busy_since` and `busy_for`); this step adds session entries to the same lane (`Opening`, `Open`, `Closing`) and does not build the lane. New here: `UiSessions`, per-gadget monotonic session ids (never reused while the process runs, no authority, looked up by (owner, id)), `ErasedUi` and `ViewHost<V>` for native views (core's `Gadget::ui()`), at most 8 sessions per gadget, one launcher session per gadget. Event rules: coalescable events (`query-changed`, `selection-changed`, `tick` per key, `setting-changed` per key) replace a pending one of the same key only when it sits after the last barrier; `action`, `message` and (later) `completed` are barriers; selection events wait about 50 ms (unverified) for the selection to rest, and every held-back event is sent before an action. The settings dispatcher's coalescing rule (`crates/torchsnap-core/src/settings/coalescing_dispatcher.rs`, replace and move to the back) is wrong for this and must not be reused. Crash, disable and quit paths: R3 built the deadline path at gadget scope. `disable_by` in `crates/torchsnap-core/src/wasm/bridge.rs` waits up to 3 s (`idle_wait`, above the 2 s per-call bound) for the lane to go idle and otherwise takes the instance out of the slot without calling the guest's `disable` and `clear_caps`, as `quarantine` does; `lane_busy_longer_than` skips `search` for a gadget whose lane call has run longer than 2 s; `QUIT_WAIT` (3 s, `crates/torchsnap-core/src/gadget_host.rs`) bounds the quit. This step adds the sessions to it: the crash hook marks sessions closed and sends `Ended(Crashed)`; disable marks them closed and queues one `close` each before that wait.

**Settings page: view prefixes.** The Settings page lists each gadget's view prefixes, drawn by the host, with conflicts shown, next to the search prefixes and their conflicts that R3 lists there (commit `a1163172`).

**Effects and the stamp rule** (6.5, 6.6): the effect honour matrix of 6.5 by entry point, with a warn record for every drop. R3 built the user-stamp counter (`InteractionCounter`, `crates/torchsnap-app/src/interaction.rs`), `UserStamp` with its 10 s `LIFETIME` (`crates/torchsnap-core/src/gadgets/mod.rs`), stamp inheritance through a gadget-scope request, and the honouring of stamped background effects (`crates/torchsnap-app/src/windows/launcher/gadget_effects.rs`). This step stamps the view events and `open`: `set-query`, `select`, `open-view`, `dismiss` honoured only for a result that carries the newest stamp, `open-settings` only with a direct stamp. Inheritance through a session's own requests is U6's. The `close` effect does what Escape on an empty query does at that level: a prefix view at the bottom removes the prefix and shows the plain launcher, a shortcut view at the bottom dismisses, otherwise it goes back one level. One `escape_outcome` serves both. Only a `close` that resolves to dismissing (a shortcut view at the bottom) or to removing the prefix (a prefix view at the bottom) takes `dismiss`'s stamp class; going back one level in the middle of the stack stays stampless, so a view can close itself after a task.

**Subscriptions and `notify`** (6.7, 6.8): `every(key, ms)` clamped to at least 50 ms, at most 16 per session, same key and interval keep their phase; `selection`; `setting(key)`. `notify` delivers no earlier than 50 ms after a UI call of the same gadget, at most 64 undelivered per session.

**Tree nodes in views** (4.1 to 4.5, 4.7): the rows `collection` (`ListRow` items with up to 3 accessories, the section table, the empty state as a selection stop, `loading`, `initial`), the `inline` node in views as the first stop before the collection (L1), display nodes above the list with the room scrolling as one (Q13), `status` with the announcer (Q23), the placement table of 4.5, item keys and paths. `EmptyState` (the `empty` node) is part of this step. The collection here is rows only. At this step every list is sent whole, capped at 512 items, and the host filters lists marked `.filter_matcher()` itself with the model crate's matcher (title, subtitle and `keywords`, highlights, score order inside each section, its own "No matches"), so the calculator migrates exactly as 12.1 shows. Windowing, the SDK-side matcher before windowing, the grid, `split`, `detail`, `code` and images follow in step U5. The `time` node and `TimeLabel` come with step U3 (inline content). The launcher's page arithmetic moves to points.

**Renderer and interaction** in `crates/torchsnap-app/src/shared/gadget_view/`: it takes plain data and names neither port nor model (`crates/torchsnap-app/tests/architecture.rs`). Versioned action tables (at most 8 versions kept), the painted-version report, the dwell rule with its three conditions and `answers_input` (9.6, 400 ms; R3's dwell for rows a refresh changed, `ROW_CHANGE_DWELL` and `row_changed_just_now` in `crates/torchsnap-app/src/windows/launcher/mod.rs`, shows the footer text a view's dwell reuses), `UserActivation` with its source scans in `tests/architecture.rs`, the destructive confirmation (Q25, a host overlay in the well), the footer message line with the gadget's name (Q42), the shortcut allowlist (Q18), the Escape function `escape_outcome` (the outcome for a prefix view is named `RemovePrefix`) replacing `Launcher::cancel` (`crates/torchsnap-app/src/windows/launcher/actions.rs`), the view stack of at most 4 levels with the return point (3.3, Q39; the todo "Restore the launcher state after an execute-triggered custom UI closes" waits for it), the busy indicator after 150 ms (Q7), the error state of a view the host cannot draw (Q32, 5.4). Tab traversal and the `surface_focus` key routing come in step U5.

**Opening a view that has a `PREFIX`** (3.3, review fix F9). Whoever opens such a view (a result action, a shortcut or another view), the host writes the prefix plus the requested query into the field and treats it as typed: activation is Prefix, the stack is cleared, and Escape clears the text after the prefix, then the prefix, then dismisses from the plain launcher. A test covers this.

**Waking the gadget scope** (review fix O10). `view-update` carries `wake-gadget: bool`; when it is true the host marks the gadget-scope lane entry state-changed, so one gadget-scope `update` with no events runs.

**The rebuild `open` on going back** (3.3, review fix O1). When the host goes back one level (Escape, or a `close` effect) it rebuilds the previous view by running its `open` again. That `open` carries no stamp, and the host drops every UI effect it returns (`close`, `dismiss`, `open-view`, `set-query`, `select`, `open-settings`), each with a warn record; only `show-message` and tasks pass. A gadget therefore cannot veto Escape. Going back, the remembered selected key wins only in the rebuilt view's first tree: if that tree lacks it, the open rule of 4.7 applies (the inline, else `initial`, else the first item) and the key is forgotten; any user selection input before the first tree cancels the restore. If the rebuild `open` returns `Err`, the host goes one more level back (or to the result list) and shows the message in the footer line with the gadget's name.

**Guest-call hygiene**: dataless files are refused inside UI calls (9.11 point 4). R3 removed the blocking `http.fetch`, `command.run` and metadata lookup imports (commit `38143047`), so no refusal of them is needed. The hardening of `filesystem.read_file` itself is step U2.

**Accessibility** (9.10): each kind maps to a `torchsnap-ui` component that sets the role; the selection speaks through the field's `ActiveOption` (the inline is an option before the list's); `live` on `Accessible` (`crates/torchsnap-ui/src/a11y.rs`); headings clamp to levels 2 to 4.

**Testing aid**: `testing::open` comes with `session.query(..)` and `session.run_slot(slot)` (which returns the `Cmd`), beside `session.tree()` and `session.outline()`, in the SDK `testing` feature (11.9). `testing::open` is U4's addition to the harness that R1 builds; the feature itself starts in step U3.

**Migrations**: the calculator behind `=` (12.1): `CalcView` with `PREFIX = Some("=")`, the current result as an inline above the history list, `result_inline` shared with the search response, and the history searched over the whole history with the fuzzy matcher over expression and result (today it is a substring match on the expression in SQL over the newest 100); hello-world's view. Remove `=` from the calculator's search prefixes (`Gadget::PREFIXES` in `gadgets/calculator/src/lib.rs` since R3): the view's `PREFIX` takes it, and a prefix the gadget already uses would fail its enable. The manifest's `prefixes = ["="]` goes with R6, which drops `[gadget] prefixes` from the manifest parse. `open-view` stops being answered with today's "view not available" notice (`convert_effects` turns `Effect::OpenView` into `PostAction::ViewUnavailable`, `crates/torchsnap-app/src/adapters/launcher.rs`). The old per-gadget `CustomUi` rows behind prefixes go.

## Breaks

No build outside the repository breaks, since none exists before step U7. `torchsnap:gadget` takes its next 0.x minor, so built gadgets stop loading until rebuilt; the bundled gadgets, the other gadgets of the `gadgets/` workspace and the test fixtures are rebuilt in the same step, which Q31 accepted. `old-api-gadget` stays at the old version as the refusal test (section 10.2, 14.2).

## Decisions

- 2026-11-20, maintainer: a view is a session in the Elm shape; name and prefix come from code, not the manifest (3.1).
- 2026-11-20, maintainer: an action that opens a prefix view writes the prefix and query into the field as if typed (Q5); a gadget may write the query with `set-query` under the stamp rule (Q6); busy indicator after 150 ms (Q7); a view is gone when the launcher reopens (Q8); no cap on what stands above a list (Q13).
- 2026-11-20, maintainer: Escape with focus in gadget content moves focus to the field first (Q16); shortcuts on gadget actions from an allowlist (Q18); no confirmation on Escape for anything a gadget holds (Q19).
- 2026-11-20, maintainer: one announced `status` node per view (Q23); a host confirmation for actions a gadget flags destructive, the clipboard's single remove stays without (Q25); 400 ms dwell (Q26).
- 2026-11-20, Jakob: the Settings page lists each gadget's view prefixes, host-drawn, with conflicts; search prefixes are listed from R3.
- 2026-11-20, maintainer: a view stack of about 4 levels, Escape goes back and the previous view is rebuilt, a full stack replaces the top, dismissing clears it (Q39).
- 2026-11-20, maintainer: a view the host cannot draw is refused, at load with the reason in Settings, at run time as the session's error state (Q32); the gadget's message line in the footer carries its name (Q42).
- 2026-11-20, maintainer: no gadget chip and no marker for gadgets from outside the bundle (Q21, Q41); launcher only, no panels or forms for now (Q22, Q28).
- 2026-11-20, lead: no card item in views, a prominent value above a list is an `inline` node (L1); the inline with the highest score wins, only with the permission (L2).

## Open questions

Verify during the work (section 17):

- That `define_gadget!(X, views: [..])` can check at compile time that a view's `Context` is the gadget type.
- The rest interval of about 50 ms before `Selected` is unverified.
- That VoiceOver reads the field's active option, its description and a polite live region written through `write_node`, and that GPUI passes a synthetic `live` flag to `accesskit_macos`. Gaps found become todos tagged `accessibility` (9.10).
- The cost of rebuilding a view when the stack goes back (3.3) is not measured.

## Done when

- Core tests: one per structural rule and cap that this step touches; the gate (stale version, closed session, absent path, dwell with its three conditions, two gadgets with the same path); stamps (a `dismiss` in a call without user events is dropped); the view stack (back rebuilds the view with its query and selected key, a full stack replaces the top, dismiss clears it); `ui.describe` (a duplicate prefix fails the enable with its reason); identity (a foreign session id behaves like a made-up one); a gadget looping in `update` does not block disable or quit (section 9.12).
- App tests: role and label per component with the ADR 0085 helpers; the Escape table, one test per cell, hint and action agree; the destructive confirmation; each row of the key-routing table that this step implements; the control snapshot's `gadget_view` for end-to-end runs behind the control channel's setting.
- A test that going back after the remembered row was removed selects the inline.
- A harness test where the rebuilt `open` returns `open-view` or `close` and the user still lands on the previous view; and one where the rebuilt `open` returns `Err` and the user lands one level further back with the gadget's name in the footer.
- Author tests: the calculator's view tests of 11.9 pass on the host target with the SDK `testing` feature.
- In the running app: typing `=2+2` opens the calculator view with the result as the first stop, Enter copies, Escape clears then removes the prefix; the busy indicator shows for a slow gadget; ADR 0085 holds for the new surface.
- `just fullcycle` is green; `CHANGELOG.md` has an entry under `[Unreleased]`; torchsnap-docs `next` documents the view API; an ADR records the decisions that become permanent (ADR 0073's crate table and `CRATE_RULES` updated where the renderer crate boundary changes).

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
- Depends on: [Remove the legacy gadget interfaces the new API replaced](01M7V7YAY63XWGVA9142ACMHD9-remove-the-legacy-gadget-interfaces-the-new-api-replaced.md); it needs the model crate, the validator and the tree interface of step U3 and the guest bounds of step U2, both reached through R6
- Relates to: ADR 0114, the decision for gadget UI
- Relates to: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md), the accessibility mapping of 9.10
- Relates to: [Decide whether gadget views get a host-drawn name label](01M7V5SDASBTPK8KSTXSETVT79-decide-whether-gadget-views-get-a-host-drawn-name-label.md), the chip is out of this step
