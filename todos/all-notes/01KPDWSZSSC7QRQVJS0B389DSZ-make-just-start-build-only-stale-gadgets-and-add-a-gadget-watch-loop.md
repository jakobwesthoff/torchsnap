---
title: "Make just start build only stale gadgets and add a gadget watch loop"
kind: chore
component: project
status: needs-discussion
---
# Make just start build only stale gadgets and add a gadget watch loop

The day-to-day developer loop still carries too much manual ceremony. Starting the app for development frequently requires remembering which artifacts need rebuilding in which order before `just start` launches something that works end-to-end. The gadget-related additions from ADR 0018 make this worse: bundled gadgets, dev gadgets, and user gadgets all have different build triggers that should "just work" from a single high-level command.

## Pain points

- `just start` (`just/start.just`) builds the app and its helper executables in one `cargo build` and starts the binary it built; it does not (re)build gadgets. In a debug build the app loads the gadget directories of `gadgets/` as its Dev root. If a gadget's source changed but `just build-gadget <name>` was not run, the app picks up the old `.wasm` silently.
- `just build-gadgets` is all-or-nothing. Iterating on one gadget still rebuilds every other gadget's crate, even ones that didn't change.
- No watch mode for gadgets.
- Test fixtures (`crates/torchsnap-gadget-runtime/tests/fixtures/*/`) have their own manual rebuild recipe that is easy to forget when the shared WIT world changes.
- `just doctor` (`just/doctor.just`) checks tools (`rustup`, `cargo`, `wasm-tools`, `zip`, the `wasm32-wasip2` target) but not the gadget pipeline: a missing `.wasm`, a stale `.torchsnap` in `target/bundled-gadgets/`, or WIT formatting (`just fmt-check-wit` exists).

## Proposed directions

- `just start` becomes a single entry point that detects what's stale, builds only what's needed, and launches the app. The "stale" detection can rely on cargo for Rust crates and file mtimes for assets; no fancy build system required.
- Per-gadget watch recipe (`just watch-gadget <name>`) that rebuilds the gadget's WASM on change and triggers the app to reload, coordinating with the gadget hot lifecycle work.
- Global `just watch` that covers the host app *and* every gadget checked into `gadgets/`. Two separate watch loops running in parallel; one hotkey or signal to terminate both.
- Extend `just doctor` with gadget build state and WIT formatting checks, pointing at the fix command for each problem it finds. The toolchain checks are there already.
- Hook gadget build into cargo's workspace invalidation if practical (so `cargo run` rebuilds gadget `.wasm` when their source changed, without a separate Just invocation).

## Related work

- The Justfile-extraction work (already done: TOML parsing moved to `tools/list-bundled-gadgets` and `tools/toml-get`) argues that any non-trivial build logic should move out of the Justfile anyway. Any implementation of this todo should respect that direction.
- The test-fixture build recipe (`just build-test-fixtures`) should be folded into the same "build what's stale" machinery.

## Open questions

- How much incrementality is worth chasing? For small repos a stupid-simple "always rebuild everything" is fine; beyond a handful of gadgets the cost hurts. Pick a threshold.
- Is it worth a new workspace crate (none exists yet) that owns the watcher + builder logic, and a thin Just recipe that calls into it?

## Relations

- Relates to: [Install, uninstall and reload gadgets without an app restart](01KPDSVJ5AT6AGXST1JVA5EEVA-install-uninstall-and-reload-gadgets-without-an-app-restart.md), hot reload removes the need for manual app restarts after gadget changes.
