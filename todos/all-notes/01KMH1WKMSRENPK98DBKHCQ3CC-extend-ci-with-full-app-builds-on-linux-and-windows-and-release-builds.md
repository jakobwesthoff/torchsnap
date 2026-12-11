---
title: "Extend CI with full app builds on Linux and Windows and release builds on tag push"
kind: chore
component: project
status: needs-discussion
tags: [ci]
---
# Extend CI with full app builds on Linux and Windows and release builds on tag push

`.github/workflows/ci.yml` has two jobs: `fullcycle` on `macos-latest` (ending in `just bundle-smoke`) and `portable`, which runs `cargo check --locked --tests` over ten portable crates (`-p torchsnap-base` through `-p torchsnap-platform`, the same list as `just check-portable`) with `RUSTFLAGS=-D warnings` on `ubuntu-latest` and `windows-latest`. The repository is public since 2026-12-05, and the first runs passed: CI run 48184612888 on `main` (2026-12-08) is green for `portable` on both runners and for `fullcycle`. That settled the open questions of the first run, the Windows MSVC build of `aws-lc-sys` and the git fetch of the `gpui` dependency. Locally, `just check-portable` (`just/quality.just`) runs the same checks for `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-gnu` (with zig as the C cross compiler). The app itself builds on macOS only in CI; the app on Linux is its own todo, [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md).

## Scope

- A Linux job that builds `torchsnap-ui` and `torchsnap-app`, which `portable` does not check today. A full build also catches linker errors `check` misses. It needs the system packages GPUI's Linux backends use, which the build guide of the Linux build todo lists. The same for Windows runners.
- Release builds on tag push producing platform bundles attached to a GitHub Release. macOS releases are built, signed and published from a developer machine on purpose (CLAUDE.md, "Releases and signing"), so this would need to fit that model rather than replace it. Jakob would build Linux releases in CI, since no notarization is needed (2026-12-10). How that fits ADR 0024 and the signed feed is open in the todo "Build, bundle and verify a Linux release".

## Decisions

- 2026-12-10, Jakob: once the app builds on Linux, CI builds and tests it on Linux too.

## Done when

- The workflow builds the full app on `ubuntu-latest` and `windows-latest`, or the todo records why a runner cannot.
- A tag push builds release bundles in a way that keeps the signing model of CLAUDE.md, or the idea is dropped with the reason.
