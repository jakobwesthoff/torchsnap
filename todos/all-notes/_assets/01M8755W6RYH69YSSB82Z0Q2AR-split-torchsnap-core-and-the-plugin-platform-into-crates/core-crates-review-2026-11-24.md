# Core step: splitting torchsnap-core into crates

Worktree 758b2672. Line counts are production code lines from the fact pack (`archreview-core-facts.md`). Where a module is cut in two, the part sizes are my own count of non-blank, non-comment lines before the test module, so treat them as +-10 %. Edges were re-read with `rg -n` and a script that drops test code; positions are repo-relative to `crates/torchsnap-core/src/`.

## 1. Summary

- The 19-module cycle (28 331 lines) is not real coupling. Against a sensible layering, only 9 production edges of the cycle point upward, each fixable by moving 20 to 1 100 lines. A script over all production `crate::` uses finds no other upward edge once they are cut.
- Proposal: 14 new crates plus `torchsnap-core` kept as a facade and composition root (`gadget_loader`, `mascot`). The wasmtime host (about 12 000 lines, a third of the crate with its tests) becomes its own crate; wasmtime sits only there.
- Do the 9 cuts first, inside the one crate, as separate commits. They are worth doing even if the split stops there.
- Then extract the crates that nothing else uses (updates, control, install), then bottom-up, with `pub use` re-exports in core so `crate::best_effort::..` paths do not change per step.
- Honest limit: edits to the foundation crates (base, console, storage, settings, host-api) still rebuild almost everything above them. The gain is for edits above that line, and for tests running apart.

## 2. Inventory table

### Proposed crates (new names are suggestions, taste is Jakob's)

| item | verdict | effort | evidence | note |
|---|---|---|---|---|
| `torchsnap-base`: best_effort 22, error 48, panics 67, paths 42, unicode 74, app_dirs 65, fs_read 132, runtime handle part (spawn, spawn_blocking, block_on, init, about 60) = about 510 lines | split | S | fact pack rows; `runtime.rs:79-106,1199` | pulls anyhow, log, thiserror, dirs, tokio, unicode-segmentation, gadget-manifest |
| `torchsnap-console`: console without `start` = about 2 060 | split | S | `console/mod.rs:5-16`; prod uses only `runtime::spawn` (`collector.rs:823`), `panics` (`stack.rs`), `best_effort` | log, serde_json, chrono, tokio; exports the `record!` macro |
| `torchsnap-storage`: storage 1 659 | split | S | fact pack: uses only best_effort | rusqlite (bundled), rusqlite_migration, gadget-sql, blake3. The only crate besides wasm with `rusqlite` in code (`wasm/runtime/host/sql.rs`) |
| `torchsnap-settings`: settings without `dispatch`, plus `console::start` = about 690 | split | S | `settings/mod.rs:5-15`, `console/start.rs:10-12` | needs console only for `Level` (`settings/keys.rs:153-167`) |
| `torchsnap-gadget-source`: wasm/{source, discovery, source_registry, path_safety, argv_matcher, manifest/prefix_rules} = about 980 | split | M | `argv_matcher.rs:9` ("no wasmtime, no tokio"); users: `caps/command.rs:27-30`, `caps/filesystem.rs:38`, `gadget_install/*` (wasm::source 7 files) | globset, regex, zip. Could merge into caps (install already depends on caps) |
| `torchsnap-host-api`: commands 375, entry_store 125, sinks 15, inline_pool 32, host 105, shortcuts 72, views 776, frecency 369, gadget_name 71, `gadgets/mod.rs` contract about 214, notes half of gadget_status about 250 = about 2 400 | split | M | `gadgets/mod.rs:175-420` (Gadget, ErasedSearch), `views/mod.rs`, `host.rs:131` (HostServices) | gadget-ui, markdown, global-hotkey, unicode-*; depends on base, console, settings, storage. `commands -> frecency` stops being an edge because both sit here |
| `torchsnap-images`: ImagePool (about 700 from `runtime.rs:107-1198`) + icons 219 = about 920 | split | S | `runtime.rs:28,535,853-858,965` use HostNotes; `icons/app_icon.rs` | image, blake3, tempfile; depends on host-api for HostNotes |
| `torchsnap-network`: network 1 680 | split | S | prod uses commands::EntryIcon (`website_metadata/mod.rs:46`), icons, ImagePool, storage, settings notifier | reqwest, scraper, infer, image |
| `torchsnap-caps`: caps 2 221 + manifest conversions 75 = about 2 300 | split | M | `caps/mod.rs`; prod uses host, network, images, storage, notes, frecency, settings, console | reqwest (error types only, `caps/http.rs`), tokio, gadget-sql, plist |
| `torchsnap-wasm`: wasm minus gadget-source minus conversions, plus gadget_notes 54 = about 12 000 | split | L | `wasm/runtime/*`, `bridge.rs`, `bindings.rs:16` (bindgen path `../../gadgets/gadget-sdk/wit`) | wasmtime, wasmtime-wasi, wasmtime-wasi-io, zip. Fixtures and 3 integration tests move with it |
| wasm internals (runtime, bridge, bindings, ui_tree ...) | keep-together | - | `bindings.rs:34` names `runtime::SqlHandleEntry`; runtime uses bindings (`runtime/host/*.rs`) | one bindgen world ties them; splitting further needs surgery for no dependency gain |
| `torchsnap-builtin-gadgets`: gadgets minus contract (about 2 760) + platform 255 = about 3 000 | split | S | `gadgets/{app_launcher,clipboard,system_commands,system_preferences,commands}` use caps, platform, views, commands, host, icons, storage | clipboard-rs, image, objc2*. Nothing but `gadget_loader` uses it |
| `torchsnap-gadget-host`: gadget_host 2 085, search_refresh 221, lifecycle half of gadget_status about 110, settings::dispatch about 119 = about 2 500 | split | S | `gadget_host.rs:36-63` imports; `search_refresh.rs:26` already points back at GadgetHost | nucleo-matcher. Above wasm, builtin, caps |
| `torchsnap-install`: gadget_install 2 437 | split | S | used by nothing in core (fact pack); uses wasm only for manifest re-exports and `wasm::source` | plist, ulid, semver; no wasmtime |
| `torchsnap-updates`: updates 2 829 + welcome 68 | split | S | used only by welcome; prod deps error, runtime, best_effort, settings | tar, flate2, minisign-verify, semver, reqwest |
| `torchsnap-control`: control 2 051 | split | S | used by nothing in core; prod deps best_effort, runtime, settings (`control/mod.rs`) | tokio |
| `torchsnap-core` facade: gadget_loader 358, mascot 530, re-exports | keep-together | S | `gadget_loader.rs` uses wasm 33, gadgets 17, gadget_host 10 | composition root; keeps app's 372 `torchsnap_core::` paths valid |
| `mascot` as its own crate | keep-together | - | 530 lines, no crate deps, no dependents | no gain; leave in the facade |

### Edges to cut (inner edges of the cycle)

| edge | verdict | effort | evidence | note |
|---|---|---|---|---|
| runtime -> gadget_status | cut | S | `runtime.rs:28` imports HostNoteKind, HostNotes; used by ImagePool only (535, 853-858, 965) | move ImagePool (107-1198) to its own module and later crate; handle part stays in base |
| gadget_status -> runtime, -> gadgets | cut | S | `gadget_status.rs:21` (Gadget, GadgetMessage), `:497` (`ImagePool::shared().gadget_started`); all inside `enable_gadget`, `start_gadget`, `apply_enabled_setting`, `retry_with` (394-540) | those four are used only by `gadget_host.rs:46-47,742,763,1797`; move them there. The notes half then needs console only |
| console -> settings | cut | S | only `console/start.rs:10-12` | move `start` (209 lines with tests) to the settings crate; facade re-exports as `console::start` |
| settings -> gadget_host | cut | S | only `settings/dispatch.rs:28`; `panic_message` from that file is also used by `gadget_host.rs:788`, `wasm/native_ui.rs`, caps, gadgets | move `spawn_settings_dispatch` into gadget-host, `panic_message` into `panics` |
| commands -> frecency | keep-together | - | `commands/types.rs:15,377,457` implement `FrecencyTarget` (`frecency/mod.rs:93`) | frecency uses only settings and storage, so it moves up into host-api with commands. No code change |
| host, views -> gadgets | cut | S | `host.rs:22`, `views/mod.rs:23` use only `UserStamp` (`gadgets/mod.rs:54-75`) | the Gadget contract (`gadgets/mod.rs`) joins host-api; builtin gadgets leave. Facade re-exports `gadgets::*` from both |
| icons -> wasm | cut | S | `icons/app_icon.rs:60` implements `wasm::bindings::ResolveAppIcon` (`bindings.rs:345`, 3 lines) | define the trait in images; bindings import it. Also pass `platform::{app_path_for_identifier, icon_image_for_path}` (`app_icon.rs:66-67`) in at construction so images needs no platform |
| caps -> wasm | cut | M | prod: `caps/command.rs:27-30`, `filesystem.rs:38`, `sql_storage.rs:167` (a constant equal to `gadget_ui::limits::SQL_RESULT_BYTES`, `wasm/runtime/host/sql.rs:87`) | move argv_matcher, path_safety to gadget-source; import manifest items from `torchsnap_gadget_manifest` directly. Tests: see section 5 |
| wasm -> caps | keep-together | - | `wasm/runtime/state.rs`, `host/*.rs` use ProvisionedCaps (36), CapRequest | correct direction after the cut. Exception: `wasm/manifest/conversions.rs` (From impls into caps types) must move to caps, orphan rule |
| gadget_notes -> wasm | cut | S | `gadget_notes.rs:23` uses `wasm::runtime::clock::Clock`; users are wasm (`lane.rs:38`, `lane_sessions.rs:29`) and `gadget_host.rs:44,1069` | move the 54-line module into wasm, make it `pub` |
| wasm -> gadget_host | cut | S | test code only: `wasm/manifest/error_texts.rs:14`, `page_error_texts.rs:11` (`#[cfg(test)]` mods, `wasm/manifest/mod.rs:29-33`) test `LoadFailure` texts (`gadget_host.rs:896`) | move both test files to gadget-host |
| search_refresh <-> gadget_host | keep-together | - | `search_refresh.rs:26,174,204`; only gadget_host uses it | same crate, no edge left |
| gadget_install -> wasm | cut | S | only `wasm::manifest` (re-exports, `wasm/manifest/mod.rs:17-26`) and `wasm::source` (7 files) | re-point to gadget-manifest and gadget-source |

## 3. Proposal, in order

Each step keeps `just fullcycle` green and is its own commit.

0. **Cuts inside the crate** (no crate moves yet). Order: `UserStamp` and contract placement (host, views, gadgets), `ResolveAppIcon` to icons, `panic_message` to panics, `console::start` to settings, `settings::dispatch` and gadget_status lifecycle into `gadget_host`, ImagePool out of `runtime.rs`, gadget_notes into wasm, argv_matcher and path_safety out of `wasm::` into a plain `gadget_source` module, conversions into caps, move the two `error_texts` test files. Gate: rerun the fact pack's cycle script; every group except wasm's own must be size 1. Needs nothing first.
1. **Leaves that need no cut**: `updates` (+ welcome), `control`, `gadget_install`. Each becomes a crate that still depends on `torchsnap-core`; nothing in core uses them. Needs: `fs_read` (`updates/extract.rs`) and the `log_capture` helper reachable (see section 5). The app switches 116 import sites (`updates` 42, `gadget_install` 51, `control` 15, `welcome` 8).
2. **Foundation**, bottom-up, each with `pub use torchsnap_x::module;` in core's `lib.rs`: base, then console (move the `record!` macro, 58 sites, fix `$crate::console::` paths in `console/log.rs:197-220`), storage, settings.
3. **host-api**, then images, network. Needs step 0.
4. **gadget-source**, then caps. Needs step 0 and the caps test moves.
5. **wasm** (git mv of about 53 600 lines with tests, `tests/fixtures`, three integration tests, update of the bindgen path check), then builtin-gadgets, then gadget-host. Needs steps 3 and 4.
6. Re-point the step 1 crates from `torchsnap-core` to base and settings, so they stop rebuilding with core. Core becomes facade.
7. Update the guards in the same commits as the moves: `crates/torchsnap-app/tests/architecture.rs` (`CRATES` :55, `CRATE_RULES` :190, `rule_gaps` :338), `just/rewrite.just:77-91`, `just/quality.just:144`, `just/release.just:110,205`, `just/gadgets.just:155,258,296`, `Cargo.toml:18`; amend ADR 0073 and add one ADR. Add `[workspace.lints]` so 15 crates do not copy the lint table by hand (five copies exist now).

Optional merges if 14 is too many: gadget-source into caps, images into network, base with console, updates and control left in the facade. That gives 9 new crates and keeps the wasm split.

## 4. Gains the code supports

No timings, I did not build. Rebuild sets follow from the proposed graph.

| edit in | crates rebuilt | not rebuilt |
|---|---|---|
| `wasm/**` | wasm, gadget-host, core, app | everything else, including caps, network, storage, builtin, install, updates, control |
| `caps/**` | caps, wasm, builtin, install, gadget-host, core, app | network, images, storage, console, settings, updates, control |
| `network/**` | network, caps and above | images, storage, settings, host-api, updates, control |
| `gadget_host.rs` | gadget-host, core, app | wasm, caps, builtin |
| builtin gadgets | builtin, core, app | wasm, caps, gadget-host |
| install, updates, control | the crate and app | all of core's other crates |
| base, console, storage, settings, host-api | nearly everything above | only the unrelated branch (for example storage edits skip console, updates, control) |

Tests that run alone: `cargo test -p torchsnap-wasm` is the big one. wasm is 53 602 lines of 159 000, and its tests (hostile_tests, native_ui_tests, published_catalog_tests, runtime/*tests, `tests/bundled_gadget_wasm.rs` 1 428 lines, `trap_handler_signals`) are the only ones that need wasmtime and the `.wasm` fixtures. Next in size: caps 10 826 lines, gadget_host 10 297, gadgets 10 047, gadget_install 9 959, updates 9 070, storage 8 999, console 6 719, network 6 340. Mutation runs rebuild only the mutated crate and its dependents; a mutant in updates, control or install rebuilds one crate plus the app.

Heavy dependencies: wasmtime and zip only in wasm; rusqlite in storage (plus one wasm file); reqwest in network, caps (error types) and updates; clipboard-rs and objc2 in builtin; tar, minisign, flate2 only in updates; nucleo-matcher only in gadget-host.

## 5. Risks

- **`pub(crate)` becomes `pub`.** The core has 524 `pub(crate)` uses in 66 files. The ones that cross a new boundary, found by name: wasm `NativeViews`, `set_sink`, `set_link_opener`, `SlotLinks`, `open_view_link`, `Clock`, `SystemClock`, `FakeClock`, `RuntimeTimers`, `MAX_WASM_BYTES`, `MAX_ASSET_BYTES`, `bundled_dev_ids`; storage `raw_connection`, `size_bounds`, `RowTooLarge`, `LONG_SQL_TIME`; network `is_private`, `GuardedResolver`, `PrivateAddressRefused`; caps `timeout_ceiling_ms`, `output_ceiling_bytes`; views `TreeReply`, `SessionReply`, `SessionOutcome`, `CallKind`; gadget_status `clean_problem_text` and the lifecycle fns; frecency `is_view_item`; gadget_host `MIGRATION_LIMIT`; plus the private modules `fs_read`, `gadget_notes`, `inline_pool`, `search_refresh`. My name-based count is rough, the compiler gives the real list. These items lose the dead-code lint and join the API. `HostNoteKind` is `#[non_exhaustive]` (`gadget_status.rs:177`), so matches outside its crate need a wildcard arm.
- **Shared test helpers.** `log_capture` (55 lines) serves 9 modules, `test_support::ReadOnlyDir` serves 3 (clipboard storage, icon_cache, favicon_store), `host::testing::RecordingHost` serves gadget_host, wasm and gadget_loader tests, `views::native::tests` serves 19 uses in `gadget_host.rs:5263-5334`, `wasm::manifest::test_helpers` serves install and `wasm/source.rs:973`. Options: a small `torchsnap-test-support` dev crate (the platform crate already keeps its own `log_capture.rs`, a duplicate) and `test-support` features on host-api and gadget-source. Each feature needs the `test_support_violations` rule (`architecture.rs:425`) and the check in `just/rewrite.just:77`.
- **Tests that cross a new boundary.** About 11 caps tests call `Wit::from(cap_error)` (`caps/http.rs:1045-2004`, `opener.rs:716,754`, `filesystem.rs:1165,1376`, `clipboard.rs:106`, `command.rs:3568`) and the From impls live in wasm (`runtime/host/*.rs`), so they move to wasm and need caps' private test builders exported. Storage guest_sql tests use wasm constants (5 sites). One clipboard test uses `wasm::native_ui::NativeViews` (`gadgets/clipboard/mod.rs:804`). `caps/filesystem.rs:727` uses `gadget_install::permission_groups` in a test.
- **Orphan rule.** `wasm/manifest/conversions.rs` cannot stay in wasm.
- **Macro.** `record!` has 58 call sites and uses `$crate::console::` paths.
- **Guards and recipes** name core, its fixtures path and its features (list in step 7). A missed `rule_gaps` entry fails the architecture test for ui, gadget-sql and gadget-tool.
- **Features.** `test-support` and `test-update-trust` must be forwarded by the facade, and `test-update-trust` belongs to updates.
- **More crates.** More Cargo.toml dependency lists to keep in step; more test binaries to link (not measured). Cross-crate inlining of generics and `#[inline]` hints can change.
- **Overlap not solved by the split.** `core::platform` (255 lines, objc2) duplicates part of `torchsnap-platform`, which core must not depend on (ADR 0073). The split carries the duplicate into builtin-gadgets.

## 6. Open questions for Jakob

1. Crate count and names: all 14, or the 9-crate variant? I recommend all 14 for foundation crates that are tiny but cheap, and the merge only for gadget-source into caps. Reason: tiny crates cost a Cargo.toml each, a wrong merge costs a later cycle.
2. Should updates, control and install be imported by the app directly (`torchsnap_updates`), or re-exported by the facade? I recommend direct imports: 116 sites, mechanical, and the facade keeps no upward arrows.
3. Fold `core::platform` into `torchsnap-platform` behind traits later? I recommend filing it as its own todo; it changes ADR 0073's direction and is not needed for the split.

## 7. Not checked

- Repeated per-capability structures (start, take, error code of command, HTTP, website metadata): not part of the five questions, left for another step.
- Internal cycles inside wasm beyond the bindgen tie; the inner structure of gadget_host.rs (2 085 prod lines, 10 297 with tests) beyond its imports.
- Exact `pub(crate)` crossings; only the compiler can list them.
- Build times and link times; I did not build.
- Whether the three integration tests besides `bundled_gadget_wasm.rs` (`sql_gadget_memory`, `trap_handler_signals`, `bundled_gadget_pages`) belong in wasm or storage; I read only their imports.
- Docs repositories (torchsnap-docs) for references to core module paths.
