---
title: "Extend CI with full app builds on Linux and release builds on tag push"
kind: chore
component: project
status: needs-discussion
tags: [ci, linux]
---
# Extend CI with full app builds on Linux and release builds on tag push

`.github/workflows/ci.yml` has three jobs. `fullcycle` runs on `macos-latest` and ends in `just bundle-smoke`, then runs `just test-tools`. `visual` runs `just test-visual` on `ubuntu-latest` with the system packages GPUI needs; it compiles the whole workspace, the app included, and runs the screenshot tests. `portable` runs `cargo check --locked --tests` over the portable crates (the same list as `just check-portable`) with `RUSTFLAGS=-D warnings` on `ubuntu-latest` and `windows-latest`, and the tests of `torchsnap-clipboard` on Ubuntu. What CI does not run on Linux is the rest of `just fullcycle`: the other tests, clippy, `just bundle-smoke`, which works on Linux too, and `just test-tools`. The release files for Linux are built locally in a Debian 12 container (ADR 70). Windows is a todo of its own.

## Scope

- Run the tests, clippy and `just bundle-smoke` on `ubuntu-latest`, in the `visual` job or in one of its own. The job has the system packages already.
- Release builds on tag push producing platform bundles attached to a GitHub Release. macOS releases are built, signed and published from a developer machine on purpose (AGENTS.md, "Releases"). ADR 70 fixed the Linux path to the same model: `just release-build` builds the AppImage and the tarball in the container, signs the AppImage and writes one feed with the macOS release. Jakob would build Linux releases in CI, since no notarization is needed (2026-12-10); that would change ADR 70 and is the open question here.

## Decisions

- 2026-12-10, Jakob: once the app builds on Linux, CI builds and tests it on Linux too. The `visual` job is the first part of that.

## Done when

- The workflow builds, lints and tests the app on `ubuntu-latest`, and assembles the Linux bundle there.
- A tag push builds the Linux release bundle in a way that keeps the signing model of AGENTS.md, or the idea is dropped with the reason.
