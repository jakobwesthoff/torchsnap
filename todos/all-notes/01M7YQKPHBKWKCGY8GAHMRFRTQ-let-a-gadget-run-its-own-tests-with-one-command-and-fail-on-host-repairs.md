---
title: "Let a gadget run its own tests with one command and fail on host repairs"
kind: improvement
component: gadget-sdk
origin: review
tags: [gpui-rewrite, rewrite-review, testing, tooling]
---
# Let a gadget run its own tests with one command and fail on host repairs

Found in the API review of 2026-11-21 (developer experience, logbook `plans/api-review-ledger.md`, SA1 and SA8), verified at gpui-rewrite ca345752.

## Problems and agreed fixes

1. **(SA1) Plain `cargo test` does not run a gadget's tests.** `gadgets/.cargo/config.toml` sets `[build] target = "wasm32-wasip2"` with no runner, so `cargo test` under `gadgets/` builds a wasm test binary and never reaches the SDK's `testing` harness. Only `just test-gadgets` (just/quality.just ~41) passes the host triple, and it runs the whole workspace. The template (`gadgets/template/src/lib.rs` ~42, "Tests on the host target") names no command. Fix: a recipe `just test-gadget <name>` that runs `cargo test` for one gadget on the host triple (`--target "$(rustc -vV | sed -n 's|host: ||p')"`), reading the crate name with `tools/toml-get` as build-gadget does or using `--manifest-path <name>/Cargo.toml` (the template's directory is `template`, its crate `template-gadget`); the template's header comment names it. In `docs/api/gadget-development.md`, "Testing a gadget" names the cargo command with `--target` under a `docs-rewrite` marker that names this todo: replace the command with `just test-gadget <name>` there and remove the marker.
2. **(SA8) A gadget's search test stays green while the host cuts or repairs its answer.** `testing::search` turns a refusal into a panic, but the validator's repairs (cut text, dropped highlight, dropped unknown node) only go to `eprintln!` (`gadgets/gadget-sdk/src/testing/driver.rs` ~211-224), which `cargo test` hides for a passing test. The docs promise "its repairs are named in the test's output". Fix: repairs fail `testing::search` by default; `testing::allow_repairs()` opts out for a test that expects them; the diagnostics are readable from the test; the docs sentence is corrected. Check every bundled gadget's tests under the new default and fix or opt out each one that relies on a repair.

3. **A search test accepts an inline answer the host drops.** `testing::search` does not check the manifest's `inline-view` permission, so a test of an inline answer passes while the host drops it with the `gadget.ui` warning "dropped the inline view: the gadget has no `inline-view` permission" (found by the docs agent on 2026-11-21). Fix: the harness applies the same rule and fails the test with the host's text; test with a gadget that answers an inline view without the permission.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
