---
title: "Build the workspace gadgets in one cargo run before the tests instead of eight in a row"
kind: chore
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, tooling, performance]
---
# Build the workspace gadgets in one cargo run before the tests instead of eight in a row

`just test-workspace` first runs `just build-gadgets`, which builds each gadget under `gadgets/` with its own `cargo run -p torchsnap-gadget-tool -- build gadgets/<name>`, and the tool runs one `cargo build --release --manifest-path <gadget>/Cargo.toml` per gadget. After a change of the SDK or `gadget-ui` the eight builds run one after another, about 87 s on the four-core Linux machine, and the SDK and `gadget-ui` compile twice because two gadgets resolve their features differently. One cargo invocation over all gadget packages would compile them side by side and the shared crates once.

## Finding

- `just/gadgets.just`, `build-gadgets` (line 16): a loop over `gadgets/*/manifest.toml` calling `just build-gadget <name>`. `build-gadget` (line 34) runs `cargo run --quiet ... -p torchsnap-gadget-tool --bin cargo-torchsnap -- build gadgets/<name>`.
- `tools/gadget-tool/src/lib.rs`, `build` (line 58): `inspect::sdk_api` (a `cargo metadata` call), the manifest stamp and the host's checks, then `cargo::compile`, which runs `cargo build --release --target wasm32-wasip2 --manifest-path <gadget>/Cargo.toml` (`tools/gadget-tool/src/cargo.rs`, line 24), then the copy, the stamped manifest and the pack.
- The gate of 2026-11-29 21:42 (`logs/20261129T214206-image-key-full.log` in the Linux logbook, lines 42 to 88), after an SDK-side change: awake 10.56 s, bangs 6.38 s, calculator 17.20 s, emoji-picker 10.41 s, hello-world 8.85 s, open-url 17.89 s, template 5.22 s, zerotier 10.29 s. That is 86.8 s of serial compiling. `torchsnap-gadget-ui` and `torchsnap-gadget-sdk` compile at the start of awake and again at the start of open-url: `cargo build --manifest-path` resolves the features of one package, and open-url's dependencies (`url`, `addr`) change the feature set of a crate the SDK shares, so cargo builds a second variant.
- `stage-bundled-gadgets` then runs the tool once more for the five bundled gadgets; those calls find everything fresh (0.06 s each).

## Why it is worth less than it costs

The serial order buys nothing: cargo would run the eight gadget crates in parallel within one invocation, and the per-gadget steps of the tool (stamp, check, copy, pack) take well under a second each. The cost is paid on every full test run after a change in the gadget workspace, which is most rewrite rounds, plus whenever the root tests run fresh in a worktree.

## Proposal

Let `cargo torchsnap build` take several gadget directories. With more than one, it stamps and checks every manifest first, runs one `cargo build --release --target wasm32-wasip2 -p <crate> -p <crate> ...` from the gadget workspace's root, then copies and packs each gadget from cargo's JSON messages (it already reads the artifact path from them). `build-gadgets` passes all directories in one call.

The catch, to weigh: with several `-p`, cargo unifies the features of the selected packages, so a gadget is built with the union of what its neighbours turn on in shared dependencies. Its `.wasm` can then differ from what `cargo torchsnap build` of that gadget alone produces, which is what an author outside the repository runs. For the bundled gadgets that means the shipped component would come from a build the single-gadget path does not reproduce. Two ways around it: build the bundled gadgets for the release one by one as now and use the joint build only for the test gate, or line the dependencies' features up so the union equals each gadget's own set (the double SDK compile shows they differ today).

A smaller step that keeps the per-gadget builds: find which feature of `url` or `addr` gives open-url its own variant of the shared crates and align it, which removes one of the two SDK compiles.

## Effort and risk

Medium for the multi-directory mode (the tool's `build`, its tests in `tools/gadget-tool/tests/`, the recipe). Measure the joint build on the Linux machine first: the gain is the overlap of eight release compiles on four cores, likely more than half of the 87 s, but unmeasured. The release path must keep producing the same archives (`tools/verify-bundle`).

## To assess

- Is the feature-union difference acceptable for the test gate, with the release kept per gadget?
- Does `resolver.feature-unification = "workspace"` (todo `01M8AF42Z9NQCB0A08BPD0290C`, "To watch", not stable in cargo 1.98.1 nor 1.100.0) make this moot once it lands?

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: small for the first step, medium for the multi-directory mode.
- Do the smaller step first: find the feature of `url` or `addr` that gives open-url its own variant of the shared crates and align it, which removes one SDK compile and keeps per-gadget builds equal to what an author gets. The joint build only for the test gate, if at all, after a measurement.
