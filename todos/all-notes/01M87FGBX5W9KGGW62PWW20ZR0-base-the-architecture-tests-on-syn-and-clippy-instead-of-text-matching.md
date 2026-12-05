---
title: "Base the architecture tests on syn and clippy instead of text matching"
kind: refactor
component: project
origin: discussion
tags: [gpui-rewrite, testing]
---
# Base the architecture tests on syn and clippy instead of text matching

`crates/torchsnap-app/tests/architecture.rs` (1 642 lines, about 100
functions, 2026-11-24) enforces the rules of ADR 0073 that the compiler
does not by reading source files as lines of text. That breaks on
comments, strings, multi-line formatting and macros; on 2026-11-24 two
rules misread code (test code in the wrong part of a file, and
`cfg(any(test, target_os = "macos"))` taken for test-only). Jakob asked
whether working on Rust syntax would be the better practice and decided
on 2026-11-24 to switch now.

## Goal

- Rules that forbid a call or a type outside named places (for example
  only the registry calls `remove_window()`, only the key and click
  handlers build a `UserActivation`, which windows start background
  tasks) move to clippy `disallowed-methods` / `disallowed-types` in the
  crate's `clippy.toml` where clippy can express them; every allowed
  site carries `#[expect(clippy::disallowed_methods, reason = "...")]`.
  Clippy resolves types, so re-exports and aliases cannot hide a call.
- Rules about structure (inline test modules, which module may import
  which, raw pixel sizes, product words in the UI crate, test files)
  parse each file with `syn` (MIT OR Apache-2.0, already in `Cargo.lock`
  as 2.0.119; add it as a dev-dependency of torchsnap-app with
  `cargo add --dev`, checking the licence of the exact version) and
  walk it with `syn::visit::Visit`.
- Crate dependency rules keep using `cargo metadata`.
- Every rule keeps its planted tests, now feeding Rust snippets through
  the parser, and every rule still catches what it caught before.

`syn` does not expand macros, resolve names or evaluate `cfg`; say so in
the file's head where a rule depends on it.

## Relations

- Relates to: [Let the layout engine size every view element and enforce it](01M8755BQXKNBBY0D1EKARASFY-let-the-layout-engine-size-every-view-element-and-enforce-it.md)
