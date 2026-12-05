---
title: "Spike the open technical questions of the gadget API rebuild"
kind: investigation
component: gadget-sdk
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Spike the open technical questions of the gadget API rebuild

Step U0 of the gadget UI and API plan.

Throwaway tests and builds that settle the technical questions the architecture could not decide from reading source. Nothing in the product changes. The results decide the package split, the epoch deadline of the guest-bounds step, the `matcher` cargo feature and the content of the ADR that amends ADR 0056 and 0093 (architecture 14.2 U0, 10.6, 17).

## Scope

All items are throwaway; the results go into the ADR and into the todos of the steps that depend on them.

Evolution's nine items (architecture 10.6), in a throwaway test in the host crate (`crates/torchsnap-core`):
1. An `@0.3.0` component on a host edited to `0.3.1` with one new import interface runs.
2. A new case in `post-action` fails at `Indices::load`; record the error text.
3. A component exporting only `lifecycle` loads with the other exports absent. Fixture `test:lifecycle-only` in a package of its own, exporting `torchsnap:gadget/lifecycle`; its `generate!` is given the shipped WIT directory and its own, since `path` takes a list.
4. An `@1.0.0` guest runs on a `1.1.0` host.
5. Two bindgen worlds in one linker, old names registered through `add_to_linker_instance`.
6. A `deps/` layout builds in the SDK `generate!` and in the host `bindgen!`.
7. Two-step trap stubs for unknown imports.
8. A type change under an unchanged export name fails at `Indices::load`; record the text.
9. WASI p3 imports in the sync call path.

Items of architecture section 17 that need a build:
- Winch with epoch interruption at wasmtime 49.0.5. wasmtime's docs say it is incompatible (`config.rs:780` in wasmtime-49.0.5); winch-codegen emits the checks. Today's engine setup is `crates/torchsnap-core/src/wasm/runtime/engine.rs` (`WasmRuntime::new`, around lines 65 and 69).
- A test that both an epoch deadline and wasm fuel (`Config::consume_fuel`, `Store::set_fuel`) trap a `loop {}` under Winch at wasmtime 49.0.5, a measurement of fuel's overhead on the perf bench below, and a calibration of per-call fuel budgets against the 2 s and 10 s classes of the guest-bounds step (fuel counts instructions, not time). Winch instruments fuel at function entry and loop headers (winch-codegen-49.0.5, `src/codegen/mod.rs` around line 399, `src/visitor.rs` `visit_loop` around line 1955).
- The guest executor of architecture 7.2 compiled for `wasm32-wasip2`; `LocalPool` on `wasm32-wasip2` is read from source only so far; whether Winch compiles the async ABI.
- The WIT of architecture section 13 through `wit-parser`, the SDK's `generate!` and the host's `bindgen!`, in a `deps/` layout. Only an earlier form was parsed (wasm-tools 1.246.2); the host locks wit-parser 0.258.3, the gadgets 0.262.0.
- Whether a built component that calls `requests.start-sleep` imports the type-only `http-types` (check with `wasm-tools component wit`).
- The model crate as a path dependency across the two workspaces, for the host and for `wasm32-wasip2`.
- The size of a built gadget with and without `.filter_matcher()`, and whether the linker drops `nucleo-matcher` from a gadget that never calls it (L6, architecture 6.9).
- A performance run with string kinds and the `value` variant, with SDK action encoding and hashing, the lane's thread hop, and the model crate's matcher over 2 000 and 10 000 items in Winch (architecture 6.9, 17.3).

## Breaks

No. Nothing ships.

## Decisions

- 2026-11-19: the speed of the WASM boundary for interactive input needs evidence (maintainer's constraint, architecture 2.1).
- 2026-11-19: both packages stay at 0.x until the third-party readiness step; one package is the fallback if the spike shows the split does not work (architecture 10.2, L3).
- 2026-11-20: the matcher is reachable only through `.filter_matcher()`, its size measured here, a cargo feature if needed (L6).

## Open questions

The spike's results settle these; each lands in the ADR or in a dependent step:
- Two packages or one (architecture 10.2 "Two packages", 13: with one package `requests` moves into `torchsnap:gadget`).
- Whether an epoch deadline, wasm fuel or both stop a looping guest under Winch at 49.0.5, and what fuel costs; the guest-bounds step needs the answer.
- Whether the `matcher` feature is needed.

## Done when

- Each listed item has a recorded outcome (works, fails with this text, or measured value).
- The results are written into the ADR draft that the new-interface step finishes, or into the dependent todos, and the throwaway code is deleted.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
