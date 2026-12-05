# archreview2 wasm: where the lines of `crates/torchsnap-core/src/wasm` go

Code: worktree torchsnap-rw-archreview2 at 98dfbb0e. Fact pack: archreview2-wasm-facts.md. Paths are relative to `crates/torchsnap-core/src/` unless they start with `gadgets/`. Estimates are marked "est.".

## 1. Summary

- The block is mostly needed. Of 11 608 lines, about 850 (7 %) can go, plus about 125 outside the block.
- Biggest single saving: `wasm/logging/`, 544 lines of a log system nobody reads any more. Effort S.
- About 4 600 lines (39 %) are the lanes, sessions, request table and guest bounds (epoch, limits, slow watch). I found no size saving there, only a handful of small repeats.
- Generated-to-host conversion code is about 340 lines (3 %). It is a small part, not the known bulk.
- Duplicates with the platform crates exist but are small: caps permission structs against manifest tables, and `commands::types` against gadget-ui item types.

## 2. Inventory

Against the block total of 11 608 lines: needed 10 407, oversized 538 (saving about 230, est.), duplicate 119 (saving about 95, est.), removable 544 (saving about 520, est.). Total saving about 845 lines, 7 %.

| Sub-area | Lines | What it does | Verdict | Estimate | Evidence |
|---|---|---|---|---|---|
| `wasm/logging/` (spans, channel, mod, storage) | 544 | Async log channel, ring buffer and span registry of the Tauri era | removable | -520 | Only `LogContext.console` is read outside it (`gadget_loader.rs:155`, `runtime/engine.rs:230,250`). `LoggingSystem::start` runs at `torchsnap-app/src/adapters/core.rs:334` and is held as `_logging` (`core.rs:68`). `rg` for `.span_registry`, `.logger(`, `.storage()`, `SpanGuard`, `RingBufferStorage` finds no caller outside `logging/`. `channel.rs:109-111` calls the sender legacy "until it is removed". |
| `runtime/host/` conversions (From impls inside fs, website_metadata, command, clipboard, sql, paths, opener, http) | ~246 of 1209 | WIT type to cap type and back | oversized | -80 to -100 (est., needs a spike) | `host/fs.rs:23-60`, `website_metadata.rs:109-143`, `command.rs:29-90`, `http.rs:88-150`, `sql.rs:360-392`, `opener.rs:24-50`, `paths.rs:19-27`, `clipboard.rs:18-25`. Same-shape records and enums (HttpMethod, SqlValue without `List`, command options) could use bindgen `with:` and a derived `ComponentType`/`Lift`/`Lower` on the host type. Not tried; the cap types stay separate where they carry extra variants. |
| `runtime/host/` rest (logic, bridges to caps) | ~963 | One file per WIT import: permission-checked calls, SQL statement bounds, request start/take | needed | 0 | `sql.rs:104-260` (statement bounds, rebuild, failure mapping) is real logic. The other files are 8 to 100 lines. |
| `bindings.rs` conversions and `outcome_of` | ~190 of 349 | WIT `tree`/`ui_types` to gadget-ui types; drops commands with unknown extensions and writes one record | oversized (part) | -40 (est.) | `bindings.rs:86-148, 264-296` are the conversions (~90 lines, needed). `outcome_of` `bindings.rs:165-262` is 98 lines, about 45 of them log formatting (kind counts, `plural`, rest fold) for a case no bundled gadget triggers (reason for the detail unknown). |
| `bindings.rs` icon resolution | ~160 | Rewrites asset and app icons, classifies asset paths | needed | 0 | `bindings.rs:345-471` per the fact pack. |
| `bridge.rs` lifecycle, scheduler, start-up, quarantine | ~1150 | Gadget life cycle, cron scheduler, start/stop, failure handling | needed | 0 | Items `bridge.rs:337-710` (slot, instance, quarantine), `1024-1200` (scheduler). I did not read these in full. |
| `bridge.rs` migration notices | ~134 | Console records while a database open (migrations) runs: first after 2 s, then every 30 s, then a closing record | oversized | -60 (est.) | `bridge.rs:179-312` (`MigrationNotices`, `MigrationWatch`, `MigrationWatchEnd`). Same pattern as `runtime/slow.rs:36-47` (`SlowCallReport`, started and ended). One watcher with a pluggable text could serve both. |
| `runtime/lane.rs` | 1017 | Per-gadget event queue, merging, one drain thread, lock order | needed | 0 | `lane.rs:5-27`. `Event`, `Queued`, `Job`, `Awaiter`, `LaneTarget` (20 methods). |
| `runtime/lane_sessions.rs` | 1240 | One state machine per open view: phases, action tables, image store, window state | needed | 0 | `lane_sessions.rs:5-16`. Size follows the contract (open/close ordering, coalescing, owed closes). Whether views need this much machinery is a design question, not a size one. |
| `guest_lane.rs` and `native_ui.rs` | 854 | The two `LaneTarget` implementations (WASM guest, native gadget) | needed, small repeat | -40 (est.) | `warn`/`debug` are identical: `guest_lane.rs:604-622`, `native_ui.rs:156-176`. `settle`, `settle_late`, `deliver`, `end_call` are no-ops in `native_ui.rs:101-109`. Default trait methods and a `console()` accessor remove them. Native views have one consumer, the clipboard gadget (`gadget_host.rs:571`, `gadgets/clipboard/mod.rs:810`). |
| `runtime/requests.rs` | 451 | Request table for HTTP, command, website and sleep requests with owners, stages, byte caps | needed | 0 | `requests.rs:41-230`. |
| `runtime/epoch.rs`, `limits.rs`, `slow.rs`, `wasi_bounds.rs` | 757 | Epoch ticker, call budgets, memory limits, slow-call watch, bounded WASI waits | needed | 0 | One thread per runtime, deadline math, rebuild budget (`epoch.rs:5-30` doc). Security and robustness; `hostile_tests.rs` and `bounds_tests.rs` cover it. |
| `runtime/instance.rs`, `cached_component.rs`, `engine.rs`, `exports.rs`, `state.rs`, `mod.rs`, `clock.rs` | 1798 | Wasmtime store and typed bindings per gadget, compile cache on disk, export loading | needed | 0 | Per the fact pack. `instance.rs` carries `GuestCall` (bounds on drop) and `SlowReport`. |
| `timer_set.rs` | 239 | Subscriptions of a gadget or view session to timers | needed | 0 | One user per scope; the lane's `Timers` trait (`lane.rs:175`) and `RuntimeTimers` (`guest_lane.rs:626`) are the second timer mechanism. Merge candidate, not sized. |
| `source.rs`, `discovery.rs`, `source_registry.rs` | 371 | Directory and archive gadget sources with size caps | needed | 0 | `source.rs:233-575`. No zip or path code repeated in `gadget_install/` or `caps/filesystem.rs` (checked with `rg`). |
| `interface_gate.rs`, `argv_matcher.rs`, `path_safety.rs` | 537 | Import allow-list, command argv rules, canonical-under-root checks | needed | 0 | Security-critical, tested. `caps/command.rs:30,787,1120` uses `path_safety`, so it sits one layer too low, which changes no line count. |
| `view_images.rs`, `view_markdown.rs`, `published_catalog.rs`, `judge.rs` | 703 | Image intake and cache, markdown parse once per node, published catalog, effect judging | needed | 0 | Per the fact pack. |
| `ui_tree.rs` | 257 | Validates a search or view tree, converts to host entries, icon gate | duplicate (part) | -45 in block, -80 outside (est.) | `ui_tree.rs:86-128` maps `Icon` to `EntryIcon` and `Actions` to `EntryActions` field for field. `EntryIcon`, `Action`, `EntryActions`, `ScoredEntry` (`commands/types.rs:140,182,322,346`) repeat gadget-ui `Action` (`gadgets/gadget-ui/src/actions.rs:22`), `Actions` (`actions.rs:84`), `Icon` (`item.rs:13`), `Scored` (`item.rs:312`). Rest of the file (~210) is needed. |
| `manifest/conversions.rs` | 74 | Manifest permission tables to caps request structs | duplicate | -50 (est.) | `OpenerPermissions` (`caps/opener.rs:67`), `HttpPermissions` (`caps/http.rs:181`), `FilesystemPermissions`, `SqlStorageConfig` (`caps/sql_storage.rs:37`) repeat the manifest Defs with a rename or an `Option` unwrap (`conversions.rs:15-90`). `CommandPermissions` already wraps its Def (`caps/command.rs:247`). Caps could hold the Defs. |
| `manifest/prefix_rules.rs`, `manifest/mod.rs` | 186 | Search prefix and view title rules | needed | 0 | `prefix_rules.rs:71-192`. Could move to gadget-manifest (its doc says the rules live there); no line change. |

Subtotals: removable 544; duplicate 119 (`conversions.rs` 74, `ui_tree.rs` 45); oversized 538 (host conversions 246, `bindings.rs` `outcome_of` 98, migration notices 134, lane targets 60); the rest, 10 407, needed.

### Conversion code between generated and host types

About 340 lines, 2.9 % of the block: `bindings.rs` about 90 (Value, Prop, Effect, Node, Tree, frecency item, search response), `runtime/host/` about 246. The generated bindings themselves are not in the tree. The same shapes are converted again on the guest side (`gadgets/gadget-sdk/src/logging.rs:101,113`, `sql_storage.rs:44,56`), so each WIT type with a rich shape is written about twice. `HostSqlValue` (`storage/sql_storage.rs:42`) and the SDK's `SqlValue` (`gadget-sdk/src/sql_storage.rs:36`) are the same five variants, the host one with an extra `List`.

### Duplication against the platform crates

- Manifest types: the Defs live once in `gadgets/gadget-manifest`; `wasm/manifest/mod.rs` re-exports them. Repeat is only the caps request structs above.
- UI tree types: the model lives once in `gadget-ui`; `wire` types convert from WIT once (`bindings.rs:264-282`). The repeat is `commands::types` against gadget-ui items.
- `caps/`, `views/`, `gadget_install/`: no second copy of loading, zip or path code found. `gadget_install/` reads archives through `wasm::source`.

## 3. Proposal

Ordered by lines saved per effort.

1. Remove `wasm/logging/` (est. -520, S). First: reduce `LogContext` to the `console::Log` it carries (users: `gadget_loader.rs:147,400-458`, `runtime/engine.rs:202`, `cached_component.rs:38`, tests with `test_context`), drop `LoggingSystem::start` in `adapters/core.rs:334` and `examples/headless.rs:328`. Confirm with Jakob that no tool wants the old stream (question 1).
2. Let caps hold the manifest Defs for opener, http, filesystem and sql (est. -50, S). First: decide whether the Def stays in gadget-manifest (then caps depend on it, as `caps/command.rs:247` already does).
3. Default methods on `LaneTarget` for the no-ops and `warn`/`debug` (est. -40, S).
4. Trim `outcome_of` log formatting into a small helper or a simpler record (est. -40, S). Needs a decision on how much detail the record should keep.
5. One watcher for slow calls and migration notices (est. -60, M). First: read `slow.rs` and `bridge.rs:179-312` side by side; the timers differ (`Timers` trait against `SlowWatch`).
6. Spike bindgen `with:` for same-shape records and enums in `runtime/host/` (est. -80 to -100, M, uncertain). First: check that wasmtime derives accept the host types; keep hand code where the host type has extra variants.
7. Use gadget-ui `Icon`, `Actions`, `Action` instead of the `commands::types` copies (est. -125 in all, M to L). First: count the users of `EntryIcon` and `EntryActions` in `torchsnap-app` and `gadget_host.rs`; the types may have been kept apart on purpose (reason unknown).

## 4. Open questions for Jakob

1. Does any tool still want the Tauri-era log stream (ring buffer, spans, subscribe)? Recommendation: no. Nothing calls it and the console collector replaced it; remove it.
2. Is `commands::types` kept apart from gadget-ui on purpose (native gadgets, GPUI app types)? Recommendation: merge only after the first wave's crate split, as the saving is small against the churn.

## 5. Not checked

- `bridge.rs` and `lane_sessions.rs` bodies beyond the heads and the migration watcher: read targeted parts only, so "needed" for them rests on the module docs and item lists.
- Test files (excluded from the counts).
- Whether bindgen `with:` works for the host types: not compiled, rules forbid it.
- Size of the generated bindings: not in the tree.
- Whether the lane could be built on a shared actor or channel crate: that is a design question, not a measurement; not estimated.
