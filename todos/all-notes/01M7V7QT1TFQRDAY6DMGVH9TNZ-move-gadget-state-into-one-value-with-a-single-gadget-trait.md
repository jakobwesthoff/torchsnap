---
title: "Move gadget state into one value with a single Gadget trait"
kind: refactor
component: gadget-sdk
status: blocked
origin: discussion
tags: [gpui-rewrite, api-design, migration]
---
# Move gadget state into one value with a single Gadget trait

Step R1 of the gadget UI and API plan. Today a WASM gadget keeps its state in `thread_local!` cells and spreads its behaviour over four traits (`Lifecycle`, `Search`, `Messaging`, `TasksGuest`). This step gives the SDK one `Gadget` trait and one gadget value that `start` returns and the SDK holds for as long as the gadget is enabled. Every WASM gadget of the `gadgets/` workspace moves to it. The change is SDK-side only: the SDK implements today's exports by forwarding to the trait, so no WIT changes and no built gadget stops loading. It is first among the R steps so that every view built later is written once, on the final shape: `View::Context` is the gadget value from the first view and no view keeps state in `thread_local!` (architecture 14.1, Q36). The architecture is `plans/gadget-ui2/architecture.md in the GPUI rewrite logbook`, sections 11.1 to 11.3, 11.7 and 14.2.

## Scope

SDK, `gadgets/gadget-sdk/src/` (`lib.rs`, `lifecycle.rs`, `search.rs`, `messaging.rs`, `settings_page.rs`):

- The `Gadget` trait, `GadgetEvent`, `StartContext` as in architecture 11.3, shape (signatures abridged):

  ```rust
  pub trait Gadget: Sized + 'static {
      type Msg: Serialize + DeserializeOwned + 'static;
      const PREFIXES: &'static [&'static str] = &[]; // search prefixes, reported by R3's gadget-scope describe
      fn start(ctx: StartContext) -> Result<(Self, Cmd<Self::Msg>), String>;
      fn stop(self) {}
      fn update(&mut self, _event: GadgetEvent<Self::Msg>) -> Cmd<Self::Msg> { Cmd::none() }
      fn search(&self, _query: &str, _matched_prefix: Option<&str>)
          -> (SearchResponse<Self::Msg>, Cmd<Self::Msg>) { (SearchResponse::nothing(), Cmd::none()) }
      fn stats(&self, item: &str) -> Result<StatsReply, String> { Err(..) }
      fn subscriptions(&self) -> Sub<Self::Msg> { Sub::none() } // gadget scope from R3
  }

  #[non_exhaustive]
  pub enum GadgetEvent<M> {
      Msg(M),                      // action on a result or the inline
      SettingsAction(String),      // filled by R2
      Setting { key: String, value: serde_json::Value },
      Shortcut(String),
      Scheduled(String),
  }

  #[non_exhaustive]
  pub struct StartContext {}       // empty for now
  ```

- `start` and `stop` are `lifecycle.enable` and `disable`. The SDK keeps the value in a `thread_local!` cell, takes it out for each call and puts it back, so a `notify` or a view call made from inside does not double-borrow (architecture 11.3).
- The SDK implements today's exports (`enable`, `disable`, `search`, `execute`, `on-setting-changed`, `shortcut-pressed`, `run-task`) by forwarding to `Gadget`. `search.execute` maps to `GadgetEvent::Msg`, `on-setting-changed` to `Setting`, `shortcut-pressed` to `Shortcut`, `tasks.run-task` to `Scheduled`.
- `Gadget::search` answers with the interim `search` shape of U1 (`SearchResponse<Command>` with `Scored` rows) until U3 and R5 replace it with the tree shape. Where the interim shape applies, effects are `Cmd<Never>` as U1 defined them.
- `define_gadget!` is the wiring macro for the `Gadget` impl; a gadget writes no stub for what it does not use, the trait defaults answer. `impl_noop_search!` (U1, open point O2) goes away here because the trait has a default.
- The old traits stay usable and deprecated for the step, so gadgets move one at a time.
- Which effects each gadget-scope entry point honours (architecture 6.5, gadget-scope columns): `Gadget::start` honours only `refresh-search`, `report-problem` and tasks; `Gadget::search` drops every effect and keeps tasks; `to_gadget` from a view is judged by the view's batch stamp. Every drop writes a warn record naming the effect and the entry point, and the `testing` harness fails a test on such a drop (9.12). Tasks exist from R3, so until then a task is dropped as described above.
- A `Cmd` whose task its export cannot run yet (tasks exist from R3 at gadget scope) is dropped with a warn record naming the task key, per the table of the api part, step 6.
- Gadgets to migrate: awake, bangs, calculator, emoji-picker, hello-world, open-url, template, zerotier (`gadgets/Cargo.toml` workspace members). Today `thread_local!` is used by awake, calculator, emoji-picker, hello-world and zerotier (`rg thread_local gadgets --glob '*.rs'`); bangs, open-url and template implement the old traits and move to the one `Gadget` impl as well. The change is mechanical: state into the struct `start` returns, four trait impls into one.

The SDK `testing` base (architecture 9.12, 11.9), moved here from U3 (review change F6): `testing` feature, SDK wrapper modules with native fakes for every capability service in place of today's raw bindgen re-exports (`gadgets/gadget-sdk/src/lib.rs`), and `testing::start::<G>()`, `testing::search`, `testing::update`, `testing::stats` driving the gadget scope. A capability without a fake returns a "not faked in this test" error instead of panicking. Fake state is per test thread: `testing::start` creates it fresh and it lives until the next `testing::start` on that thread; `testing::open` (U4) takes the started gadget and never resets the fakes; a test of a view without a `Gadget` (native-only or interim) gets fresh fakes from `testing::fakes()`. `sql-storage` runs on an in-memory SQLite with the manifest's migrations applied. The licence of that SQLite crate is checked for the exact version, and for what it pulls in, before it is added (project rule). `testing::pending()`, `answer_http` and `http_ok` arrive with R3, `validate`, `dump` and the inline assertions with U3.

Native gadgets keep core's own `Gadget` trait for now (architecture 11.2, 11.8); the SDK-only trait is not shared with them.

## Breaks

No. No WIT change and the SDK forwards to the same exports, so no built gadget stops loading, inside or outside the repository. "Breaks" here means builds from outside the repository stop loading; none exist before U7 (Q31).

## Decisions

- 2026-11-20, Jakob: search prefixes come from code, as `const PREFIXES: &'static [&'static str] = &[];` on `Gadget`. R3 reports it to the host and R6 removes `[gadget] prefixes` from the manifest.
- 2026-11-20, maintainer: R1 comes first among the R steps (Q36).
- 2026-11-20, maintainer: two update levels, the gadget value with `Gadget::update` and a model with `update` per open view (D4).
- 2026-11-20, lead: `Gadget` is SDK-only; native gadgets keep core's trait (architecture 11.2).

## Open questions

- Whether native gadgets take the same trait now or later (architecture 14.2, R1 "Leaves open"; architecture 15 keeps the move possible).
- O2 (architecture 16.2): the name of the no-results macro lives only for U1 to R1; its name is U1's concern and it is deleted here.

## Done when

- Every WASM gadget of the `gadgets/` workspace has one `Gadget` impl and no gadget state in `thread_local!`.
- `Lifecycle`, `Search`, `Messaging` and `TasksGuest` are deprecated, still compile and still forward, with a test of the forwarding in `gadgets/gadget-sdk`.
- The `testing` base works for the migrated gadgets: each gadget's tests start it with `testing::start` and drive `search`, `update` and `stats` against the fakes, with a test for the per-thread fake state rule and for an unfaked call returning its error.
- The SDK tests cover: the value is held between calls, a re-entrant call from inside a call does not double-borrow, each export maps to its `GadgetEvent`, a `Cmd` with a task is dropped with a warn record before R3, `Err` from `start` keeps the gadget off with the text.
- The bundled gadgets are rebuilt (`just` gadget build recipes) and their tests pass; `just fullcycle` is green. No user-visible change, so no CHANGELOG entry.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
- Depends on: [Give gadgets the new interface with optional exports and effects](01M7V7QEP11PYST6WWFNDR3V9Y-give-gadgets-the-new-interface-with-optional-exports-and-effects.md)
- Relates to: [Replace `thread_local!` gadget state with WIT resource exports](01KR22RJKE30JCAHQYJ20Y7DQJ-replace-thread-local-gadget-state-with-wit-resource-exports.md), the same ergonomics problem solved by a value the SDK holds instead of a WIT resource
