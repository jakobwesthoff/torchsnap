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
on the type, and helpers sit in the test files or the test-support
modules. What remained were test-only enum variants, struct fields,
counters and hooks inside production types and paths. They make the
production type carry test machinery and let a test steer a production
path through a back door. Jakob asked on 2026-11-24 that we follow the
practice everywhere.

The app and ui sites are done (2026-11-25). What remains is the
torchsnap-core family and two counters of gadget-ui.

## Sites still open (2026-11-24, by the audit agent; check each again before work)

- Counters in production functions of gadget-ui: `filter.rs`
  `MATCHER_RUNS` and `window.rs` `CLEANED`. Alternative: observable
  return values, a probe trait, or a test setter on the type.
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

What the app and ui round settled, to follow here (`docs/development.md`,
section on the bridge, has the list):

- A seam is something production also uses: a trait with a production
  implementation, or a global the app installs at start and that a
  reader fails loudly on when missing. A global that production never
  sets and that defaults when absent is a back door and does not count.
- A test constructor or setter on the type may stay (`LogFile::with_parts`,
  `VirtualList::count_built_rows`).
- Every red goes on the production side of the seam too: mutate the code
  the seam reaches and see a test fail. A mutation that survives means a
  test is missing (the per-source share of `call_image_decode` was one).
- Tests of threads and orderings use gates and channels, and run under
  `ITERATIONS` and `SEED` (gpui's test macro) before and after a change
  of scheduling: ten identical runs repeat one schedule.

## Relations

- Relates to: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
