---
title: "Move every inline test module into a sibling test file"
kind: refactor
component: project
origin: review
tags: [gpui-rewrite, testing]
---
# Move every inline test module into a sibling test file

Source files are hard to read because most of their lines are tests. On
2026-11-24, `crates/` and `gadgets/` held 152 439 lines of inline test
modules in 477 files against 77 732 lines in separate test files; 161
files had more test lines than code (for example `gadget_host.rs`:
3 005 lines of code, 7 293 of tests). Jakob decided on 2026-11-24 that
no test module stays inline.

## Goal

- Every `#[cfg(test)] mod tests { ... }` block moves into a sibling
  file, declared as `#[cfg(test)] mod <name>_tests;` or with
  `#[path]`, following the existing `*_tests.rs` files
  (`crates/torchsnap-app/src/windows/launcher/view_tests.rs`,
  `crates/torchsnap-app/src/shared/gadget_view/hostile_tests.rs`). The
  tests stay a child module, so they keep access to private items.
- Other test-only items inside production files (`#[cfg(test)]`
  helpers, constructors) stay where they are unless they belong to the
  tests alone.
- An architecture test fails a production file that contains an inline
  test module, so the rule holds.

## How

Purely mechanical: one crate at a time, haiku with an exact recipe,
`cargo test -p <crate>` after each crate, full gates once per batch, a
review only of hunks that are not moves (`git diff --color-moved`).
Coverage and mutation results do not change. The production-line
counter in the logbook (`plans/archreview-scripts/prodcode.py`) already
treats `*_tests.rs` files as test code.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
