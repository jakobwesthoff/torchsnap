---
title: "Watch the first CI run of the Linux and Windows checks"
kind: chore
component: project
status: blocked
tags: [ci]
---
# Watch the first CI run of the Linux and Windows checks

`.github/workflows/ci.yml` on `gpui-rewrite` has two jobs: `fullcycle` on `macos-latest` (ending in `just bundle-smoke`) and `portable`, which runs `cargo check --locked --tests` over the 17 portable crates (`-p torchsnap-base` through `-p torchsnap-platform`, the same list as `just check-portable`) with `RUSTFLAGS=-D warnings` on `ubuntu-latest` and `windows-latest`. Both jobs carry `if: ${{ !github.event.repository.private }}`, so they skip while the repository is private. The workflow runs on pushes to `main` and on pull requests; since 2026-12-05 `main` on GitHub is this branch, so the push the todo waited for has happened. Whether a run exists is not checked (no `gh` login in the 2026-12-05 sweep). Locally, `just check-portable` (`just/quality.just`) runs the same checks for `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-gnu` (with zig as the C cross compiler) and passed on 2026-11-16 (commits e814d0b7, b56ff612). The app itself builds on macOS only; the app on Linux is its own todo, [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md).

## Remaining work

- The first runner results. Not verified: the Windows MSVC build of `aws-lc-sys` (needs NASM and cmake on the image) and the git fetch of the `gpui` dependency when cargo resolves the workspace.
- Checking `torchsnap-ui` and `torchsnap-app` on Linux needs the system packages GPUI's Linux backends use, which the Linux build todo settles.

The test code of core and platform is checked too since `db2b625d`; the unguarded `std::os::unix` uses in the tests of `crates/torchsnap-gadget-services/src/caps/filesystem.rs` are behind `#[cfg(unix)]` now.

## Stretch goals

- A full build of the app on Linux and Windows runners, which catches linker errors `check` misses.
- Release builds on tag push producing platform bundles attached to a GitHub Release. Releases are built, signed and published from a developer machine on purpose (CLAUDE.md, "Releases and signing"), so this would need to fit that model rather than replace it.

## Relations

- Blocked by: the repository being public, since both jobs skip while it is private; the earlier blocker, the first push of the rewrite to `main` (Jakob, 2026-11-17, asqr 01M7MNTJ7JJGAFGSMY1KR35S8R), ended on 2026-12-05. Drop this line and `status: blocked` when a run exists or the repository is public and the first run can be read
