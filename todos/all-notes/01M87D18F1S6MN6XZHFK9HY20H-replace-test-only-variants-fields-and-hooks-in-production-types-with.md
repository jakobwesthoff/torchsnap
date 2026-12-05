---
title: "Replace test-only variants, fields and hooks in production types with injected traits"
kind: refactor
component: project
origin: review
tags: [gpui-rewrite, testing]
---
# Replace test-only variants, fields and hooks in production types with injected traits

After the tests moved into sibling files (2026-11-24), the audit of the
test-only code left in production files found that most of it follows
Rust practice: test constructors, setters and accessors of a type stay
on the type, and helpers now sit in the test files or the test-support
modules. What remains are test-only enum variants, struct fields,
counters and hooks inside production types and paths. They make the
production type carry test machinery and let a test steer a production
path through a back door. Jakob asked on 2026-11-24 that we follow the
practice everywhere.

## Sites (2026-11-24, by the audit agent; check each again before work)

- `crates/torchsnap-app/src/bridge/call.rs`: `BlockingPool::{ImageDecodeOn,
  TestExecutor, Failing, Deferred}`, `PrivatePool`, `ManualClock`,
  `DEFERRED_JOBS`, `run_deferred_jobs`. Alternative: one variant that
  holds a runner trait the test support implements.
- `crates/torchsnap-app/src/file_log.rs`: the `compressed` channel field,
  `fail_rename_to`, `step_hook`. Alternative: a file-system or step trait
  the tests implement.
- `crates/torchsnap-app/src/dock.rs`: test bodies of `note()` and
  `set_dock_menu()` with `DockEvents` and `DockMenuRecorder`.
  Alternative: a dock platform trait with a recording fake.
- `crates/torchsnap-app/src/log.rs`: the test split of the default max
  setter. Alternative: always inject the setter.
- `crates/torchsnap-app/src/shell/present.rs`: the `ACTIVATIONS` counter
  and the window handle stub. Alternative: a platform trait with a
  recording fake.
- Counters in production functions: `windows/console/rows.rs`
  `ROWS_BUILT`, `windows/launcher/content_images.rs` `started`,
  torchsnap-ui `loading/mod.rs` `LIVE_WAITS` with a test-only `Drop`,
  gadget-ui `filter.rs` `MATCHER_RUNS` and `window.rs` `CLEANED`.
  Alternative: observable return values or a probe trait.
- torchsnap-core hooks, each a test-only field or thread-local read in a
  production path: `caps/filesystem.rs` `root`; `caps/sql_storage.rs`
  `before_migrations`, its Condvar pair and connection lookup;
  `gadget_host.rs` `MIGRATION_LIMIT`; website metadata
  `test_panic_after`; `settings/coalescing_dispatcher.rs` `drained`;
  guest SQL `busy.rs` and the `clock` (`ClockSlot`) in its `mod.rs`;
  `wasm/bridge.rs` `before_instance`, `instantiating`, `built_tables`,
  `after_guest_start`, `after_start`; `epoch.rs` `thread`;
  `instance.rs` `search_registered`; `lane.rs` `BEFORE_ABANDON`;
  `slow.rs` `BEFORE_END_LOCK`; `view_markdown.rs` `parses`.
  Alternative: a hook or observer trait passed in through the
  constructor.

## Approach

Design work per type, not a mechanical move: for each site, decide
whether a trait passed in through the constructor, an observable return
value, or a probe the test support implements expresses the seam best,
and keep the tests as strong as they are (the gates and orderings they
pin must stay pinned). Group by crate; core's hooks are the largest set.
Follow the binding principle of the architecture review plan: clearer
structure first, line count second.

## Relations

- Relates to: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
