---
title: "Revisit stripping the release binary before v1.0.0"
kind: chore
component: project
horizon: someday
origin: review
tags: [gpui-rewrite, rewrite-review, tooling]
---
# Revisit stripping the release binary before v1.0.0

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S3-2, at `542da996`). main's `src-tauri/Cargo.toml` had `[profile.release] strip = true`; the rewrite has no release profile, so `just bundle` builds a binary that keeps its symbol names (Rust strips only debuginfo when `debug = 0`). Jakob decided on 2026-11-17 (asqr 01M7MQ56X70H2BPZ45TT9ZN1ED) to keep the symbol names for now and to look at it again for v1.0.0.

## Trade-off

- For a full strip: a smaller DMG and update archive, as 0.16 shipped. On an experiment build of 2026-11-15 (logbook `benchmarks/kit-trial/comparison.md`) the binary was 47.4 MB with symbols and 35.4 MB fully stripped; the current app was not measured.
- Against: `crates/torchsnap-app/src/crash.rs` writes a `std::backtrace::Backtrace` into `crash.log`, and error records of the console and the log file carry the stack of the code that logged them (ADR 0040). With a full strip those frames are bare addresses, readable only with an unstripped copy or a dSYM kept per release.

## When it is picked up

Measure both sizes of the current app, decide, and if it strips, keep an unstripped copy or dSYM with each release and document how to symbolicate a crash report. A check in `tools/verify-bundle` or a size budget keeps the choice.

The committed `[profile.dev]` block of `.cargo/config.toml` (S3-11 item 4) stays, as Jakob decided on 2026-11-16 and again on 2026-11-17; its comment now says why.

## Revisit when

Preparing v1.0.0.
