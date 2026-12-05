---
title: "Check Linux and Windows compilation in GitHub Actions CI"
kind: chore
component: project
tags: [ci]
---
# Check Linux and Windows compilation in GitHub Actions CI

`.github/workflows/ci.yml` runs `just fullcycle` on a `macos-latest` runner on every push to `main` and on pull requests. `fullcycle` ends in `just bundle-smoke`. The job skips private-repository runs (`if: ${{ !github.event.repository.private }}`), so no run exists yet. The app builds on macOS only: `crates/torchsnap-platform/src/unsupported/` answers every platform call with `PlatformError::Unsupported`, and the app on Linux is its own todo, [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md).

Still missing: a check that the code outside the macOS paths compiles on Linux and Windows, so a macOS-only dependency added by mistake is caught early.

## Remaining work

- Add a `cargo check` job (or matrix leg) for `ubuntu-latest` and `windows-latest` on the crates that have no GPUI dependency, `torchsnap-core` and `torchsnap-platform` (ADR 0073). Whether they compile on Linux is not verified.
- On Windows the check fails today: `crates/torchsnap-core/src/control/mod.rs` imports `std::os::unix` without a `cfg`. The job needs that module gated first, or Windows left out.
- Checking `torchsnap-ui` and `torchsnap-app` on Linux needs the system packages GPUI's Linux backends use, which the Linux build todo settles.

## Stretch goals

- A full build of the app on Linux and Windows runners, which catches linker errors `check` misses.
- Release builds on tag push producing platform bundles attached to a GitHub Release. Releases are built, signed and published from a developer machine on purpose (CLAUDE.md, "Releases and signing"), so this would need to fit that model rather than replace it.
