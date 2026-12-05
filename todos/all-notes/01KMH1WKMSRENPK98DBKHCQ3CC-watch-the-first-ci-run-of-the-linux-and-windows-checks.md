---
title: "Watch the first CI run of the Linux and Windows checks"
kind: chore
component: project
status: blocked
tags: [ci]
---
# Watch the first CI run of the Linux and Windows checks

`.github/workflows/ci.yml` on `gpui-rewrite` has two jobs: `fullcycle` on `macos-latest` (ending in `just bundle-smoke`) and `portable`, which runs `cargo check --locked --tests` over the 17 portable crates (`-p torchsnap-base` through `-p torchsnap-platform`, the same list as `just check-portable`) with `RUSTFLAGS=-D warnings` on `ubuntu-latest` and `windows-latest`. Neither has run on a runner: the workflow runs on pushes to `main` and on pull requests, and `gpui-rewrite` is not pushed. `main`'s own CI (checked 2026-11-20 with `gh run list`) has only the Tauri-era `fullcycle` job on macOS. Locally, `just check-portable` (`just/quality.just`) runs the same checks for `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-gnu` (with zig as the C cross compiler) and passed on 2026-11-16 (commits 9daedef8, 4b4e6f4c). The app itself builds on macOS only; the app on Linux is its own todo, [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md).

## Remaining work

- The first runner results. Not verified: the Windows MSVC build of `aws-lc-sys` (needs NASM and cmake on the image) and the git fetch of the `gpui` dependency when cargo resolves the workspace.
- Checking `torchsnap-ui` and `torchsnap-app` on Linux needs the system packages GPUI's Linux backends use, which the Linux build todo settles.

The test code of core and platform is checked too since `ad3787b6`; the unguarded `std::os::unix` uses in the tests of `crates/torchsnap-caps/src/filesystem.rs` are behind `#[cfg(unix)]` now.

## Stretch goals

- A full build of the app on Linux and Windows runners, which catches linker errors `check` misses.
- Release builds on tag push producing platform bundles attached to a GitHub Release. Releases are built, signed and published from a developer machine on purpose (CLAUDE.md, "Releases and signing"), so this would need to fit that model rather than replace it.

## Relations

- Blocked by: the first push of `gpui-rewrite` to GitHub; Jakob merges it into `main` only when the rewrite is ready for release and wants no push or draft PR for a first CI run before (Jakob, 2026-11-17, asqr 01M7MNTJ7JJGAFGSMY1KR35S8R)
