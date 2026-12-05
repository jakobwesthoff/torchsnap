---
title: "Decide the release binary's strip setting and the committed dev profile"
kind: investigation
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, rewrite-review, tooling]
---
# Decide the release binary's strip setting and the committed dev profile

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (findings S3-2 and S3-11 item 4, at `542da996`). Two build-profile settings changed in the rewrite without a recorded decision; both are Jakob's call.

## Context

- Release strip (S3-2). main's `src-tauri/Cargo.toml` (around lines 133-134) had `[profile.release] strip = true`. At `542da996` no release profile exists (root `Cargo.toml`, the crates, `.cargo/config.toml` holds only `[profile.dev]`), and `just bundle` builds `cargo build --release`. Since Rust 1.77 a release profile with `debug = 0` already strips debuginfo, so the binary keeps its symbol names. `plans/status.md` (around line 163) in the rewrite logbook measured 58.95 MB for the binary and 43.66 MB fully stripped: about 15 MB more in every DMG and update archive (symbols compress badly), and internal names exposed. But the rewrite added `crates/torchsnap-app/src/crash.rs`, which writes a `std::backtrace::Backtrace` into the crash report (around lines 14-54); a full strip makes those frames address-only.
- Committed dev profile (S3-11 item 4). `.cargo/config.toml` `[profile.dev]` sets `debug = "line-tables-only"`, `opt-level = 1` and `incremental = false`, with the comment "Many worktrees build in parallel during the rewrite". It applies to every contributor and CI: no incremental builds (every edit recompiles the whole crate), no variable info in lldb sessions (README and ADR 0047 want lldb attach; `CARGO_PROFILE_DEV_DEBUG=true` is the workaround), opt-level 1 slows each debug compile. It suits the parallel worktrees of the rewrite, not the default of a published repository.

## Options

- Strip: (a) `strip = true` as the Tauri build did, plus an unstripped copy or dSYM kept per release for symbolicating crash reports; (b) keep symbols (today's state) for readable crash reports. Measure the exact sizes of both before deciding.
- Dev profile: (a) move the block to the maintainer's `~/.cargo/config.toml` or a documented opt-in; (b) keep it committed and say why in the comment and `docs/development.md`.

## Done when

Both decisions are recorded (ADR or `docs/development.md`) and applied; for the strip, a check in tools/tests or `verify-bundle` keeps the choice (for example `nm` or a size budget).
