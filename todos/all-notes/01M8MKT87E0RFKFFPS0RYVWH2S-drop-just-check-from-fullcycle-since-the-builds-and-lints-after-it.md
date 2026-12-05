---
title: "Drop just check from fullcycle, since the builds and lints after it compile the same"
kind: chore
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, tooling]
---
# Drop just check from fullcycle, since the builds and lints after it compile the same

`just fullcycle` runs `just check` between `lint` and `test`. `check` is `check-wit` (`wasm-tools component wit gadgets/gadget-sdk/wit/`) and `check-gadgets` (`cargo check --workspace` in `gadgets/`, which defaults to `wasm32-wasip2`). Both checks are repeated by steps that `fullcycle` runs anyway: the WIT is parsed by `wit_bindgen::generate!` in the SDK and by `wasmtime::component::bindgen!` in the runtime on every build, and every gadget and the crates it uses are compiled for `wasm32-wasip2` by `build-gadgets` in `just test`. What `check-gadgets` adds is a wasm check of `gadget-ui-host`, `gadget-sql` and `gadget-manifest`, host-side crates that no product build compiles for wasm.

## Finding

- `just/quality.just` line 97: `check: check-wit check-gadgets`; line 236: `just check` in `fullcycle`. The root workspace's compile check was already folded into clippy for the same reason (the comment above `check:`: "clippy compiles everything `cargo check` does").
- `just/gadgets.just` line 129: `check-gadgets: cd gadgets && cargo check --workspace`; `gadgets/.cargo/config.toml` sets `[build] target = "wasm32-wasip2"`. The members (`gadgets/Cargo.toml`): `ui-kit`, `gadget-ui`, `gadget-ui-host`, `gadget-sdk`, `gadget-sql`, `gadget-manifest` and the eight gadgets.
- `just/gadgets.just` line 16, `build-gadgets`, run first by `test-workspace`: `cargo build --release --target wasm32-wasip2` for each of the eight gadgets, which compiles `gadget-sdk`, `gadget-ui` and `ui-kit` for wasm with them.
- `lint-gadgets-clippy` compiles every member, tests included, for the host target.
- `just/gadgets.just` line 189, `check-wit`: `wasm-tools component wit gadgets/gadget-sdk/wit/ > /dev/null`. `gadgets/gadget-sdk/src/lib.rs` (line 45, `path: "wit"`) and `crates/torchsnap-gadget-runtime/src/bindings.rs` (line 22) parse the same directory at compile time and fail on a WIT error with the parser's message.
- Cost: `cargo check --workspace` in `gadgets/` took 3.23 s warm in the Mac fullcycle of 2026-11-27 (`logs/mac-20261127/torchsnap-fullcycle.log` in the Linux logbook, line 168); cold it compiles the gadget workspace for wasm in the dev profile, a set of artifacts no other step uses. The lead's Linux gates already leave `just check` out.

## Why it is worth less than it costs

The case it serves: a gadget-workspace crate that no longer compiles for wasm. For the gadgets and the SDK the wasm build in `just test` finds that, with the real profile. For the host-side crates, compiling for wasm guards nothing a user meets. `check-wit` finds a WIT error a few seconds earlier than the first compile would.

## Proposal

Remove `just check` from `fullcycle` and `check-gadgets` and `check` from the gates. Keep `check-wit` and `check-gadget <name>` as recipes for quick manual use if they are wanted, outside `fullcycle`.

What would be lost: a WIT error shows in the first `cargo` step that parses the WIT instead of a dedicated step; `wasm-tools`' message is the same parser's. A wasm-only compile error in a host-side gadget-workspace crate would go unnoticed, which matters only if one of them is ever meant to run in a gadget.

## Effort and risk

Small: two recipe lines and the `fullcycle` line. `tools/tests/test_cutover_recipes.py` pins the five lines of `fullcycle` (`test_fullcycle_ends_in_the_bundle_smoke_test`; todo `01M8MJVCWRFEPEMEW0D6A00WVQ` proposes dropping that kind of test). `docs/development.md` and the README may name `just check`.

## To assess

- Is a wasm compile of `gadget-manifest` or `gadget-sql` wanted on purpose, for gadgets that might use them one day?
- Keep `check-wit` in `fullcycle` for its earlier, dedicated message, at a fraction of a second?

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds. CLAUDE.md lists `just check` among the gates and the README names both recipes; the lead edits CLAUDE.md with it. Keep `check-wit` as a manual recipe.
