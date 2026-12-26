---
title: "Build gadgets with nightly `build-std` and the immediate-abort panic strategy"
kind: improvement
component: project
status: needs-discussion
tags: [memory, performance]
---
# Build gadgets with nightly `build-std` and the immediate-abort panic strategy

Even with `panic = "abort"`, every `unwrap`, `expect`, slice index and overflow check pulls in panic formatting code that runs once, right before abort. Building `std` on nightly with the panic strategy `immediate-abort` removes that code. It is the largest size lever left after `wasm-opt`, profile tuning and dependency slimming, but it needs a pinned nightly toolchain, so it stays last.

**An option, not a plan.** Besides its saving, this change has downsides, so it is never simply done: it needs the saving weighed against its costs and a discussion with Jakob first (Jakob, 2026-12-06).

## Problem

Even with `panic = "abort"`, Rust still emits the panic *formatting*
machinery: every `unwrap`, `expect`, slice index, integer overflow
check, and `Debug`/`Display` for the panic payload pulls in
`core::fmt`. On wasm this means a sizeable chunk of code that runs
exactly once (during a panic, immediately before abort) and is
otherwise dead weight.

`core::fmt` typically accounts for **30 to 50 %** of small Rust wasm
binaries. For our gadget workspace this is the largest single
size lever still available after `wasm-opt`, profile tuning, and
dependency dieting, but it requires nightly Rust and a workspace
discipline around toolchain pinning.

## Goal

Build the gadget workspace with:

```
RUSTFLAGS="-Zunstable-options -Cpanic=immediate-abort" \
  cargo +nightly build --release -Z build-std
```

This rebuilds `std` for `wasm32-wasip2` with a panic strategy that
replaces every panic-formatting path with a direct abort (a bare wasm
`unreachable`). The strings, the formatter, the panic handler: all
gone.

`immediate-abort` used to be a feature of `std`
(`-Z build-std-features=panic_immediate_abort`). Current Rust refuses
that feature with a compile error that names the strategy instead: set
`panic = "immediate-abort"` in `Cargo.toml` or pass the flags above, and
build `core` too (`library/core/src/panicking.rs` on Rust's `main`
branch, read on 2026-12-26). Neither form was tried here.

## Implementation

### Toolchain pinning

Today one `rust-toolchain.toml` at the repository root pins `channel = "1.100.0"` for the host, the gadget workspace and the test fixtures, and there is none in `gadgets/`. The host has no toolchain of its own. A nightly for the gadgets means the first nested file, `gadgets/rust-toolchain.toml`:

```toml
[toolchain]
channel = "nightly-YYYY-MM-DD"  # pinned, not floating
components = ["rust-src", "rustfmt", "clippy"]
targets = ["wasm32-wasip2"]
```

`rust-src` is required for `build-std`. Pin a date so CI is reproducible, and bump it on purpose instead of floating on `channel = "nightly"`.

rustup uses the nearest `rust-toolchain.toml` walking up from the working directory. A `cd gadgets` in a recipe therefore picks the nightly, and the host keeps 1.100.0 from the root file. That isolation has to be verified, and it has consequences to decide on:

- Every recipe that runs in `gadgets/` changes toolchain: `build-gadgets`, `check-gadgets`, `test-gadgets` and `lint-gadgets` (`just/gadgets.just`, `just/quality.just`). Clippy with `-D warnings` then runs on the nightly, which lints differently from the pinned release (the root file's comment names exactly that risk).
- The test fixtures under `crates/torchsnap-gadget-runtime/tests/fixtures/` are built by `just build-test-fixtures` with the root toolchain. They would differ from the gadgets unless they get the same treatment.
- The gadget tests run on the host target with the nightly (`cargo test --target <host>`), so `build-std` must not apply to them.

### Cargo configuration

Extend `gadgets/.cargo/config.toml`, which sets only `[build] target = "wasm32-wasip2"` today:

```toml
[unstable]
build-std = ["std"]
```

and set `panic = "immediate-abort"` in the release profile of
`gadgets/Cargo.toml` in place of `"abort"`. Check which unstable cargo
feature the profile setting needs on the pinned nightly.

This makes a plain `cargo build --release` inside `gadgets/` apply the flags (the project rule is to build gadgets with plain `cargo build --release` there). A host-target run, as the gadget tests and lint do, would also see `[unstable]`, so check that `--target <host>` runs still work.

### Justfile and CI

- `just doctor` (`just/doctor.just`) checks `rustup` and the `wasm32-wasip2` target today. It should also detect the pinned nightly and its `rust-src` component.
- CI (`.github/workflows/ci.yml`) lets rustup install the toolchain from the root file on first use. The nested file makes it install the nightly as well, with `rust-src`.

## Verification

- Build all gadgets, record before/after `.wasm` sizes.
- Trigger a deliberate panic in a test fixture (e.g. an integer
  overflow in debug, a slice-out-of-bounds) and confirm wasmtime
  surfaces it as a generic trap (not a formatted panic message).
  This is the *expected* behaviour, since `immediate-abort`
  removes the message.
- Check that error paths in production gadget code don't rely on
  panic-message inspection. Any host log scraping for panic strings
  needs to handle the trap-only case.

## Acceptance criteria

- `gadgets/rust-toolchain.toml` pins a specific nightly date.
- `gadgets/.cargo/config.toml` enables `build-std`, and the release
  profile sets `panic = "immediate-abort"`.
- All gadgets build with `just build-gadgets` without explicit
  flags.
- The host crates are unaffected and keep building with the toolchain of the root `rust-toolchain.toml`.
- CI installs the right toolchain and runs cleanly.
- Size delta documented in the commit (expect 30 to 50 % shrink on
  smaller gadgets, less on large dep-dominated ones since their
  size is in the deps, not panic infrastructure).
- An ADR records the nightly dependency and the upgrade cadence.

## Trade-offs

- **Nightly dependency.** Every contributor and CI runner now needs
  nightly Rust available for gadget builds. The host crates stay on
  the pinned release, so day-to-day app development is unaffected.
- **Lossy panic info.** Aborts in gadgets become opaque: no message,
  no file/line, only a wasmtime trap. This is acceptable in
  production but can hurt debugging. Mitigation: provide a
  documented command that builds one gadget with `panic = "abort"` for
  local debugging.
- **Toolchain churn.** Nightly bumps occasionally break
  `build-std`; pin a date and bump deliberately every few months
  rather than tracking `nightly`.
- Do this last among the size todos: it's the most invasive (new
  toolchain dependency), so verify the cheaper options first
  (`wasm-opt`, profile, deps) and reach for this only if the
  remaining gap is worth the operational cost. The decision can be
  re-evaluated when the strategy and `build-std` are stable.

## Relations

- Relates to: [Integrate wasm-opt into the gadget build pipeline](01KPKBVDHEXAEJA64E3X7PM3BN-integrate-wasm-opt-into-the-gadget-build-pipeline.md), the cheaper option to verify first.
- Relates to: [Tune the gadget Cargo release profile for size](01KQZJDCAK7WZ8CPZSDSZN6C64-tune-the-gadget-cargo-release-profile-for-size.md), the cheaper option to verify first.
- Relates to: [Audit and slim heavy gadget dependencies](01KQZJDCAK7WZ8CPZSDSZN6C65-audit-and-slim-heavy-gadget-dependencies.md), the cheaper option to verify first.
- Relates to: [Replace `dlmalloc` with a smaller wasm allocator](01KQZJDCAK7WZ8CPZSDSZN6C66-replace-dlmalloc-with-a-smaller-wasm-allocator.md), another size todo this one comes after.
