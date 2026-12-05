---
title: "Give gadgets the new interface with optional exports and effects"
kind: feature
component: gadget-sdk
status: blocked
origin: discussion
tags: [gpui-rewrite, api-design, migration, security]
---
# Give gadgets the new interface with optional exports and effects

Step U1 of the gadget UI and API plan.

Introduces the interface shape every later step builds on: both WIT packages at 0.4.0, `lifecycle` reduced to the one required export, every other export optional on the host, a fail-closed interface gate, and effects as the typed answer of `execute` and shortcuts. It is the one deliberate break of built gadgets (Q31). Architecture 14.2 U1, 10.2, 10.4, 13, 11.3 (interim shape), 11.6, 6.5.

## Scope

WIT and host (WIT today: `gadgets/gadget-sdk/wit/torchsnap-gadget.wit`, package `torchsnap:gadget@0.3.0`):
- Two packages, `torchsnap:host@0.4.0` (services, `http-types`, `command-types`) and `torchsnap:gadget@0.4.0`, unless U0 settles on one package. Interface table after this step: architecture 13, row "U1".
- The `tree` interface ships already at U1, holding only `prop` and `value` (architecture 13), because `ui-types.extension` and `view-request` carry `list<prop>`; the node types join it in the results-tree step.
- `ui-types` with only the cases U1 uses: `effect`, `view-request`, `extension`. Shapes (architecture 13): `record extension { kind: string, args: list<prop> }`; `variant effect { dismiss, close, open-view(view-request), open-settings, show-message(string), set-query(string), select(string), ..., extension(extension) }`; `refresh-search` and `report-problem` arrive in the async step. `view-request` is `{ view, argument: option<string>, query: option<string>, props }`. Which effect each entry point honours: matrix in architecture 6.5.
- `lifecycle` is `enable` and `disable` only and the only required export. Every other export is loaded optionally with bindgen's per-interface `Indices::new` (today every export is required: `Gadget::instantiate` in `crates/torchsnap-core/src/wasm/runtime/engine.rs`, one world in `crates/torchsnap-core/src/wasm/bindings.rs`). `on-setting-changed` and `shortcut-pressed` move to optional `setting-events` and `shortcuts`.
- Removed: `post-action`, `custom-ui`, `inline-ui`, `view-response`. `execute` and `shortcut-pressed` return `list<effect>`.
- Fail-closed gate: match (package, interface) for every `torchsnap:*` package, reject an unknown one, skip only `wasi:*`. Today the gate sees only the `torchsnap:gadget/` prefix (`crates/torchsnap-core/src/wasm/interface_gate.rs`, `UNGATED`) and a call without a provisioned cap panics the host (`crates/torchsnap-core/src/caps/mod.rs`). Add a test over every import of the world. Ungated names grow by the type-only interfaces.
- Manifest: parse `[gadget]` with `api` and `level` first, then the settings page, so a version mismatch is reported before a page error (today an unknown settings item fails `Manifest::parse` first, `crates/torchsnap-core/src/wasm/manifest/settings_page.rs`). Add the `level` field and its refusal; level 1 is the only level. ADR 0093 keeps its wording; `HOST_GADGET_API` (`crates/torchsnap-core/src/wasm/manifest/api.rs`, `"0.3"`) moves to 0.4 and stays the exact track until U7 (architecture 10.4).
- Prefix rules at manifest parse: every `[gadget] prefixes` entry must be 1 to 8 characters after cleaning, with its first or last character neither a letter nor a digit (`=`, `:`, `!`, `gh `, `tpl:` pass; `g`, `pass`, `1` fail). A gadget outside `bundled.toml` may not take a prefix that starts with a bundled gadget's prefix (no `:s` under `:`). Both fail the enable with the reason in Settings. Today's bundled prefixes all pass.
- Core: `NativeOutcome { effects: Vec<Effect>, host: Option<HostEffect> }` for native `execute` (architecture 11.8); `GadgetHost::execute` (`crates/torchsnap-core/src/gadget_host.rs`) returns the effect list and the app converts it; the shortcut effect table.
- Interim for the app: `ViewRequest::new::<V>()` needs the `View` trait of the launcher-views step, so before that step no WASM gadget can build an `open-view`; the notice applies only to native gadgets (the clipboard history). A native `open-view` is answered with today's "view not available" notice (`crates/torchsnap-app/src/adapters/launcher.rs`, around line 236). The calculator's `=`, the emoji picker's `:` and hello-world answer `Results(rows)` behind their prefix; the calculator's answer without a prefix stays invisible, as today's `InlineUi` is.

Model crate: U1 creates `gadgets/gadget-ui/` (`torchsnap-gadget-ui`) with the minimal part the interim API needs: `Cmd`, `Effect`, `Key`, `Prop` and `Value`, `ViewRequest`, `Actions`/`Action`/`Slot`, `Icon` (a result row needs them), `Scored`, `SearchResponse`, and a minimal `ui::Item` with private fields, built only through the final builder API (`ui::item(key, title).subtitle(..).icon(..).primary(..).scored(n)`), so gadgets do not break again in the results-tree step. The SDK and core both use the crate, core as a cross-workspace path dependency (a precondition the spike proves, for the host and for `wasm32-wasip2`). The results-tree step extends the same crate.

SDK (`gadgets/gadget-sdk/src/lib.rs`):
- A world with defaults for every area, so a gadget writes no stub for what it does not use.
- `Cmd`, `Effect`, `Scored`, `SearchResponse` with `results: Option<..>` (architecture 11.6, 11.3), re-exported from the model crate. `Search::execute` and `Lifecycle::shortcut_pressed` return `Result<Cmd<Never>, String>`; `search` returns `SearchResponse<Command>` with `Scored` rows. `ScoredEntry<C>` stays one release as a deprecated struct with `From<ScoredEntry<C>> for Scored<C>`; `PostAction` likewise with `From<PostAction> for Cmd<M>` (`Dismiss` is `Cmd::dismiss()`, `OpenSettings` is `Cmd::open_settings()`, `Nothing` and `KeepOpen` are `Cmd::none()`).
- `impl_noop_search!` stubs the `search` export for a gadget without results, like `impl_noop_messaging!` (interim; open question O2).

Gadgets and fixtures: every bundled gadget, the other gadgets of the `gadgets/` workspace and every fixture under `crates/torchsnap-core/tests/fixtures/` is rebuilt with `just build-test-fixtures` against the new WIT and its `.wasm` committed again, except `old-api-gadget`, which stays at 0.3 on purpose as the refusal test.

Docs: an ADR amending 0056 and 0093 (the 0.x timeline, two packages, optional exports, additive rule from U7). Update `../torchsnap-docs` for the changed gadget API.

## Breaks

Builds outside the repository stop loading, once; there are none before the third-party readiness step. The bundled gadgets, the other workspace gadgets and the fixtures are rebuilt in lockstep in this step, as at every 0.x minor, which Q31 accepted.

## Decisions

- 2026-11-19: older gadgets should keep running as the interface grows, but not at the cost of the UI focus; later narrowed by Q31 below (maintainer's constraint, architecture 2.1).
- 2026-11-20: no gadgets from outside the repository need to keep running; one break at U1 (Q31).
- 2026-11-20: both packages stay at 0.x until U7; each step that changes a package's WIT takes that package's next minor (L3).
- 2026-11-20: a view the host cannot draw is refused at load with the reason in Settings (Q32); the `level` refusal here is the manifest half of it.
- 2026-11-19: the gadget API is rebuilt step by step, no scope creep (maintainer's constraint, architecture 2.1).
- 2026-11-20, Jakob: the `[gadget] prefixes` checking stays until the legacy-removal step removes the field; from the async step on, search prefixes come from code.

## Open questions

- Two packages or one, the epoch result and whether the model crate works as a path dependency across both workspaces: from the spike.
- O2: the name of the macro for a gadget without search results. Recommendation in the architecture: `impl_noop_search!`, matching its siblings for its short life (it goes away when the `Gadget` trait has a default).
- Whether `ui-types` effect cases `refresh-search` and `report-problem` are typed cases: they are, if the async step lands before the first compatibility promise (architecture 6.5), which the recommended order does.

## Done when

- Gates green: `just fullcycle`; the fail-closed gate test covers every import of the world; a test refuses a manifest with an unknown `level` before it reports a settings page error; a test loads a component that exports only `lifecycle`.
- Tests for each prefix rule: the passing and failing examples above, and a non-bundled gadget's prefix under a bundled one, each failing the enable with its reason.
- Each shortcut and `execute` effect is covered in core tests per the 6.5 matrix, including the dropped cases with their warn record.
- `old-api-gadget` still refuses with the "rebuild" wording; every other gadget and fixture loads.
- Users see no change except that the prefix views still answer as rows and the calculator's answer without a prefix is invisible.
- The ADR is accepted and the CHANGELOG has an entry.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
- Depends on: [Spike the open technical questions of the gadget API rebuild](01M7V7PC1ZG5TZC4MGAA1H4KR6-spike-the-open-technical-questions-of-the-gadget-api-rebuild.md)
- Relates to: [Interface gate lists are hand-synced with the WIT file](01KWFZ4KKAQ7SPWNM2NCKET1G2-interface-gate-lists-are-hand-synced-with-the-wit-file.md)
- Relates to: [Decide how gadgets provide UI without a WebView](01M7G96Y9FAEZ0CXSZ261GQ37P-decide-how-gadgets-provide-ui-without-a-webview.md)
