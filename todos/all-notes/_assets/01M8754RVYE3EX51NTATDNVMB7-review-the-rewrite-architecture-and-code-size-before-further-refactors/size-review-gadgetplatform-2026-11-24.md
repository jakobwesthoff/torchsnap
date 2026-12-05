# Archreview 2, step gadgetplatform: do gadget-ui, gadget-sdk, gadget-manifest and gadget-sql need 19 776 lines?

Code at 98dfbb0e. Read-only. Savings are estimates. Fact pack: archreview2-gadgetplatform-facts.md (FP).

## 1. Summary

- Mostly yes. About 80 % of the block (15 700 lines) is the job: a hostile-input validator, an Elm-style view runtime in a single-threaded component, fakes for every host service, a manifest checker and an SQL policy.
- Clearly oversized or duplicate: about 4 000 lines. Realistic saving about 1 500 (8 %), mostly by macros and one shared table, not by deleting features.
- The SDK size is not driven by its public surface. Author-facing wrappers are about 1 040 lines (17 %), the plumbing about 2 600 (44 %), the test fakes 2 310 (39 %).
- The shape is set by decision, not by waste: ADR 0026 fixes a string-kind wire table with `props` lists, which costs vocabulary, validator, encoder and valid tree (about 4 500 lines). Typed WIT variants would shrink it, but lose additive evolution. Jakob's call, not mine.
- Biggest single saving per effort: one macro for the SDK's WIT mirrors (about 300) and one shared effect table (about 100, also removes drift).

## 2. Inventory

Total 19 776: needed 15 725, oversized 3 048 (saving about 1 100), duplicate 1 003 (saving about 570), removable 0 (`rg` found no unused module; every SDK module is used by an in-tree gadget, except `settings_page`, which the prelude re-exports).

Note on the FP: `gadget-manifest/src/api.rs` is listed with 410 lines but its tests start at line 284; the real figure is about 200. The block is overstated by about 210.

| Sub-area | Lines | What it does | Verdict | Estimate | Evidence |
|---|---|---|---|---|---|
| gadget-ui validate.rs | 2 458 | Wire table to checked tree, caps, refusals | needed | 0 | host boundary for hostile gadgets; core calls it at `crates/torchsnap-core/src/wasm/ui_tree.rs:169,211,250,332`. `decode_kind` (validate.rs:775) is per-kind policy, not repetition |
| gadget-ui encode.rs | 680 | Node tree to wire table | needed | 0 | the SDK calls it (`gadget-sdk/src/query.rs:69`). Lines 617-790 (`validate_with`, `warn_*`) are author test checks; they could move to the SDK `testing` feature, no saving |
| gadget-ui valid.rs, valid_view.rs | 883 | Checked tree types | oversized | about 250 | `map_icons` and `map_highlights` take 281 code lines across 9 types (valid.rs:189-303, valid_view.rs:91-175, 442-475). The tree is generic over the icon type and mapped twice: core `ui_tree.rs:256,337`, app `adapters/launcher.rs:489,622`, plus about 15 test sites with `\|_\| None`. Resolve the icon and the highlight unit once, in the validator, with a closure |
| gadget-ui vocabulary.rs | 502 | Kinds and props table for the decoder | duplicate | about 200 | same table as `gadget-ui/vocabulary.json` (42 KB), held equal by a test (`vocabulary_tests.rs:15`). Keep one source and generate the other |
| gadget-ui build.rs, panes.rs | 694 | One builder per node kind | oversized | about 250 | each builder repeats its node struct's fields and ends in a field-by-field `From` (build.rs:223-296 `Text` against node.rs:134 `TextNode`). 14 such pairs. A builder that wraps the node struct drops struct, defaults and `From` |
| gadget-ui collection, item, inline, actions, cmd, sub, view, node | 1 749 | Author model: rows, collection window, commands, subscriptions | needed | 0 | public author API (about 281 pub items). `sub.rs` and `cmd.rs` hand-write Clone, Debug and PartialEq for closure types (sub.rs:34-60, 166-190); a macro could take about 40, not counted |
| gadget-ui geometry, window | 546 | Row positions and windowing of long lists | needed | 0 | windowing input for the virtual list; the layout step covers the rule |
| gadget-ui layout.rs | 231 | Height estimates for inline views | duplicate | about 70 | `estimate_height` (layout.rs:99) and `estimate_valid_height` (layout.rs:206) are the same match over two tree types. Estimating heights is also geometry by hand, which Jakob's layout rule forbids; not covered by the layout step. If the rule applies here the saving is up to 231 |
| gadget-ui filter, link, text, highlight, wire, dump, report, prop, limits, lib | 1 000 | Matching, link rule, text cleaning, wire types, caps, reports | needed | 0 | each has a caller (`rg`); filter wraps `nucleo-matcher` |
| gadget-sdk WIT mirrors (http, command, sql_storage, website_metadata, filesystem, platform, frecency, opener, assets, path_resolver, clipboard) | 1 040 | Author types over the generated WIT types | oversized | about 300 | script count: 483 lines of `From`, 176 of `Display`, 9 of `Error` in the SDK, most in these files. `clipboard.rs:11-37` is the pattern: a copy of the WIT enum, a `From`, a one-line-per-case `Display`. A `wit_error!` macro takes each from about 25 lines to 8. Whether the generated types could be used directly: unknown (not checked against wit-bindgen's derive options) |
| gadget-sdk plumbing (views, executor, runtime, adapter, effects, query, catalog, tree, lib, gadget, logging, small modules) | 2 637 | Session map and view loop, task executor, typed core, WIT adapters, macros, logging | needed | 0 | none is author-facing except `Gadget`, `View` helpers and `logging`. `runtime`, `adapter` and `views` are `pub` but only the test driver and the macros use them (`gadget-sdk/src/lib.rs:62-80`); mark them `#[doc(hidden)]`. Executor: a library (`futures` `LocalPool`) not evaluated, the keyed cancel and owner rules may need the custom one |
| gadget-sdk effect matrix | about 60 (inside runtime and testing) | Which effects each call may carry | duplicate | about 100 incl. core | four copies: `runtime/mod.rs:84`, `testing/session.rs:77`, core `wasm/judge.rs:78`, core `views/mod.rs:416`. judge.rs:9-12 says the host repeats it because the guest cannot be trusted. One table beside `Effect` (`gadget-ui/src/cmd.rs:71`) serves all four |
| gadget-sdk testing (fakes, drivers) | 2 310 | Host service fakes and drivers for gadget tests | needed | 0 | 133 pub items; the fakes enforce manifest permissions like the host (`testing/host.rs:371-393` http, for example) and use the shared crates for manifest and SQL, so no policy is copied there |
| gadget-sdk testing, duplicated parts | about 210 | | duplicate | about 200 | `substitute` (host.rs:83) repeats `gadget-manifest/src/vars.rs:65`; `glob_matches` (host.rs:110) repeats `globset`, a dependency of the manifest crate the SDK already uses; `driver.rs:508-582` and `session.rs:243-331` hold the same answer_http, answer_command, answer_metadata, elapse and tick methods once per driver |
| gadget-manifest settings_page.rs | 431 | `[settings-page]` TOML to `SettingsPage` | oversized | about 150 | 13 `Raw*` structs (settings_page.rs:49-206) copy the `Item` variants of page.rs:52. The module doc (lines 6-9) gives error locations as the reason; a tagged serde enum with `serde_path_to_error` may give them, not checked |
| gadget-manifest page.rs, page_error.rs | 921 | Page types, item checks, error texts | needed | 0 | `validate_item` (page.rs:436-630) is per-item policy |
| gadget-manifest rest (command 542, error 393, lib 297, api about 200, vars 122, permissions 195, storage, paths and small files 213) | 2 162 | Manifest schema and every check | needed | 0 | shared by core and the SDK harness; core `wasm/manifest/mod.rs:18-28` only re-exports. The anchored-regex compile appears at `permissions/command.rs:597` and `argv_matcher.rs:237`, on purpose (parse check, then runtime) |
| gadget-sql | 1 522 | Allowlists, authorizer, overrides, FTS5 rules, migration, vacuum | needed | 0 | one copy, used by core and the SDK fake; security code. Not read in depth |

## 3. Proposal, by lines saved per effort

1. WIT mirror macro in the SDK. About 300 lines, S to M, no API change. Needs: check that `non_exhaustive` and the `Display` texts stay identical (the tests at `clipboard.rs:43` and `opener.rs` cover them).
2. One effect table in gadget-ui, used by the SDK runtime, the SDK fakes, core judge and core view judge. About 100 lines, S to M, and no more drift between four copies. Needs: the host keeps applying it itself.
3. Builders that wrap the node structs. About 250 lines, M. Needs: the builder API stays; the tests in `gadget-ui` hold it (`build` tests exist).
4. Resolve icons and highlight units in the validator. About 250 lines, M. Needs: core's `gate_icon` and the launcher's `convert_icon` become the one closure; touches core and app, so schedule it with the launcher work.
5. SDK testing dedupe: use `PathResolver::substitute_variables` and `globset`, and one shared driver body for the gadget and the session driver. About 200 lines, S to M.
6. One source for the vocabulary table. About 200 lines of Rust, S to M. Needs: pick JSON as source (loaded with `include_str!`) or Rust as source (JSON written by the existing test).
7. Settings page parse without `Raw*` structs. About 150 lines, M. Needs: error locations kept; try on three items first.
8. `layout.rs`: merge the two estimators (70, S). The rule question below decides more.
9. Mark `runtime`, `adapter` and `views` `#[doc(hidden)]`. 0 lines, S, shrinks the public API for authors.

Together about 1 500 lines. Items 1, 2, 5 and 9 are independent of every other step.

## 4. Open questions for Jakob

- Keep the string-kind wire table of ADR 0026? Recommendation: keep. Typed WIT variants could cut perhaps 1 500 lines of vocabulary and decode code, but each new prop would change the WIT, and the released-API check (ADR 0026) would break more often. I did not measure the saving.
- Do height estimates in `layout.rs` fall under the layout rule? Recommendation: yes, they feed the inline frame height; replace them when the inline frame is laid out by the engine (up to 231 lines).
- Split `gadget-ui` into an author model and a host crate (validate, valid, vocabulary, geometry, about 5 400 lines, 62 %)? Recommendation: yes, with the core crate split. Today every gadget links the host-only code; whether the linker strips it: unknown, not measured. The SDK testing feature needs both.

## 5. Not checked

- gadget-sql internals, `views.rs` and `executor.rs` in depth.
- Whether wit-bindgen can derive `Display` and `Error` for the WIT error types (would remove item 1).
- Wasm size of a gadget, so no number for the host-only code in gadget-ui.
- The renderer side (`crates/torchsnap-app/src/shared/gadget_view`); the windows step lists it.
- The lines of core that hold the other copies of the host service types (`caps/`, `network/`).
