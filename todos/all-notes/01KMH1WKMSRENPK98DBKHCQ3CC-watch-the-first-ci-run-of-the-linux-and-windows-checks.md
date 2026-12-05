---
title: "Watch the first CI run of the Linux and Windows checks"
kind: chore
component: project
tags: [ci]
---
# Watch the first CI run of the Linux and Windows checks

`.github/workflows/ci.yml` has two jobs: `fullcycle` on `macos-latest` (ending in `just bundle-smoke`) and `portable`, which runs `cargo check --locked --tests -p torchsnap-core -p torchsnap-platform` with `RUSTFLAGS=-D warnings` on `ubuntu-latest` and `windows-latest`. Both skip private-repository runs (`if: ${{ !github.event.repository.private }}`), so neither has run yet. Locally, `just check-portable` runs the same checks for `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-gnu` (with zig as the C cross compiler) and passed on 2026-11-16 (commits 9daedef8, 4b4e6f4c). The app itself builds on macOS only; the app on Linux is its own todo, [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md).

## Remaining work

- The first runner results. Not verified: the Windows MSVC build of `aws-lc-sys` (needs NASM and cmake on the image) and the git fetch of the `gpui` dependency when cargo resolves the workspace.
- `cargo check --tests` on Windows fails: tests in `crates/torchsnap-core/src/caps/filesystem.rs` use `std::os::unix` without a `cfg`. The jobs check the libraries only.
- Checking `torchsnap-ui` and `torchsnap-app` on Linux needs the system packages GPUI's Linux backends use, which the Linux build todo settles.

## Stretch goals

- A full build of the app on Linux and Windows runners, which catches linker errors `check` misses.
- Release builds on tag push producing platform bundles attached to a GitHub Release. Releases are built, signed and published from a developer machine on purpose (CLAUDE.md, "Releases and signing"), so this would need to fit that model rather than replace it.
