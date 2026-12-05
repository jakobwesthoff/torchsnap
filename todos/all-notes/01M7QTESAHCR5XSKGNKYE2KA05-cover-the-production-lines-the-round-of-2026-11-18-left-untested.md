---
title: "Cover the production lines the round of 2026-11-18 left untested"
kind: chore
component: backend
impact: low
origin: review
tags: [testing, gpui-rewrite]
---
# Cover the production lines the round of 2026-11-18 left untested

The coverage run after the round that ended with 803b7e2e (clean llvm-cov
target, lines 95.84 %) found a few production lines that the round added
and no test reaches. Each is small and testable without the platform.

## Lines

- `crates/torchsnap-core/src/settings/keys.rs`, `impl From<console::Level> for FileLevel`
  (all five arms). Its caller is `crates/torchsnap-app/src/adapters/console.rs`,
  where `keys::FileLevel::from(initial)` turns the console's level into the
  stored value.
- `crates/torchsnap-core/src/updates/location.rs`,
  `LocationProblem::message`, the `NotInBundle` text.
- `crates/torchsnap-core/src/runtime.rs`, the image pool's `start`: the
  arm for a job cancelled before a thread took it, and the arm for a job
  already running or finished.
- `crates/torchsnap-app/src/actions.rs`, `close_active_window`: the branch
  for the launcher, which dismisses it through its control.

## Not in scope

Missed lines in test fakes and helpers (`updates/state.rs`, the `Ordered`
wrapper in `dock.rs`, `ui/test_support/screenshot.rs`) and the AccessKit
closures, which the test platform never runs, stay as they are.
