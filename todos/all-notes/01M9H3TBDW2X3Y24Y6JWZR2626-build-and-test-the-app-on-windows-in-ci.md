---
title: "Build and test the app on Windows in CI"
kind: chore
component: project
horizon: someday
origin: discussion
tags: [windows, ci]
---
# Build and test the app on Windows in CI

Split on 2026-12-11 from the todo that now covers CI on Linux. `.github/workflows/ci.yml` has three jobs: `fullcycle` on `macos-latest`, `visual` (the screenshot tests) on `ubuntu-latest` and `portable`, which runs `cargo check --locked --tests` over 11 portable crates (the same list as `just check-portable`) with `RUSTFLAGS=-D warnings` on `ubuntu-latest` and `windows-latest`. CI run 48184612888 on `main` (2026-12-08) is green for `portable` on both runners, so the Windows MSVC build of `aws-lc-sys` and the git fetch of the `gpui` dependency are settled. Locally, `just check-portable` (`just/quality.just`) checks `x86_64-pc-windows-gnu` with zig as the C cross compiler. The app itself does not build on Windows today, and `torchsnap-ui` and `torchsnap-app` are not checked there.

## Scope

- A Windows job that builds `torchsnap-ui` and `torchsnap-app` on `windows-latest` and runs their tests, once the app has a Windows branch (ADR 0065). It needs the system requirements of GPUI's Windows backend, which nobody has looked up yet.
- The Windows twins of the unix-only tests run there, see the todo about them.
- Release builds for Windows on tag push, if Windows releases are built in CI. macOS releases are built, signed and published from a developer machine on purpose (AGENTS.md, "Releases and signing", ADR 0024).

## Done when

The workflow builds the full app on `windows-latest`, or the todo records why a runner cannot.

## Revisit when

When Windows support starts.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
