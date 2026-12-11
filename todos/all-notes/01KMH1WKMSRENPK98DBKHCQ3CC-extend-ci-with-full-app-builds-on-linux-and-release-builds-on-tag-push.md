---
title: "Extend CI with full app builds on Linux and release builds on tag push"
kind: chore
component: project
status: needs-discussion
tags: [ci, linux]
---
# Extend CI with full app builds on Linux and release builds on tag push

`.github/workflows/ci.yml` has two jobs: `fullcycle` on `macos-latest` (ending in `just bundle-smoke`) and `portable`, which runs `cargo check --locked --tests` over ten portable crates (`-p torchsnap-base` through `-p torchsnap-platform`, the same list as `just check-portable`) with `RUSTFLAGS=-D warnings` on `ubuntu-latest` and `windows-latest`. The repository is public since 2026-12-05, and the first runs passed: CI run 48184612888 on `main` (2026-12-08) is green for `portable` on both runners and for `fullcycle`. That settled the open questions of the first run, the Windows MSVC build of `aws-lc-sys` and the git fetch of the `gpui` dependency. Locally, `just check-portable` (`just/quality.just`) runs the same checks for `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-gnu` (with zig as the C cross compiler). The app itself builds on macOS only in CI; the app on Linux builds locally and in the Debian 12 container of the release (ADR 90), and `just bundle-smoke` runs on Linux too. The Windows half moved to its own todo on 2026-12-11.

## Scope

- A Linux job that builds `torchsnap-ui` and `torchsnap-app`, which `portable` does not check today. A full build also catches linker errors `check` misses. It needs the system packages GPUI's Linux backends use, which the build guide of torchsnap-docs (`start/building-from-source.mdx`) and `packaging/linux/Containerfile` list.
- Release builds on tag push producing platform bundles attached to a GitHub Release. macOS releases are built, signed and published from a developer machine on purpose (CLAUDE.md, "Releases and signing"). ADR 90 fixed the Linux path to the same model: `just release-build` builds the AppImage and the tarball in the container, signs the AppImage and writes one feed with the macOS release. Jakob would build Linux releases in CI, since no notarization is needed (2026-12-10); that would change ADR 90 and is the open question here.

## Decisions

- 2026-12-10, Jakob: once the app builds on Linux, CI builds and tests it on Linux too.

## Done when

- The workflow builds the full app on `ubuntu-latest`.
- A tag push builds the Linux release bundle in a way that keeps the signing model of CLAUDE.md, or the idea is dropped with the reason.
