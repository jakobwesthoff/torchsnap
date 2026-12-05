---
title: "Compile the platform fake only where tests use it"
kind: refactor
component: platform
origin: review
tags: [gpui-rewrite, review-2026-11-29, testing]
---
# Compile the platform fake only where tests use it

`crates/torchsnap-platform/src/fake/`, the stand-in for the operating system in the app's and the updater's tests, is a plain `pub mod fake;` in the crate's `lib.rs`: it is compiled into every build of the crate, release builds included, and is not behind `cfg(test)` or a feature (the crate has no feature for it, read 2026-11-30). Its users are tests in other crates (`torchsnap-app`, `torchsnap-updates`), so `cfg(test)` alone does not reach them; a feature such as `fake`, enabled from those crates' `[dev-dependencies]`, would.

## Proposal

Put `pub mod fake` behind a feature of `torchsnap-platform`, enable it in the dev-dependencies of every crate whose tests use the fake, and check that a release build of the app no longer compiles the module. Watch cargo's feature unification: a crate that enables the feature in a normal dependency would turn it on for the release build again.

## Done when

- `cargo build --release -p torchsnap-app` does not compile `torchsnap_platform::fake` (checked, for example, by a symbol or by a compile error when a non-test path names it).
- Every test that uses the fake still builds and passes.

## Decisions

- Jakob, asqr round 96, 2026-11-30: a test double gets tests only for the rules it takes over from the real code, and `CLAUDE.md` says so. That part is done (commit "Test a test double only for the rules it takes over from the real code"); this todo keeps the remaining proposal of the review finding.

Found by Opus in the review of 2026-11-29 (testing).
