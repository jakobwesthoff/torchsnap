---
title: "Derive `Default` for `ProvisionedCaps` and write only the granted capabilities"
kind: refactor
component: gadget-host
origin: review
tags: [cleanup, testing, capabilities]
---
# Derive `Default` for `ProvisionedCaps` and write only the granted capabilities

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code at `24206be76`, not tried. `ProvisionedCaps` in `crates/torchsnap-gadget-services/src/caps/mod.rs` has eleven fields, all `Option<Arc<...Cap>>`, and no `Default`. Every struct literal spells each absent capability.

Counted with `rg`: 41 literals in 20 files, two of them in production (`build_provisioned_caps` in `crates/torchsnap-gadget-host/src/lib.rs` and `crates/torchsnap-gadget-runtime/src/runtime/state.rs`), the rest in tests and test support; 201 lines of the form `<capability>: None,`. A twelfth capability breaks every literal. Helpers named `no_caps()` exist three times (`caps/tests.rs`, `torchsnap-gadget-host/src/tests.rs`, `torchsnap-app/src/test_support/wasm_gadgets_tests.rs`).

## Target

`#[derive(Default)]` on the struct. Literals become `ProvisionedCaps { opener: Some(..), ..Default::default() }`, the empty ones `ProvisionedCaps::default()`, and the `no_caps()` helpers go. About 200 lines removed, and a new capability touches only the code that grants it.

## Against it

An exhaustive literal makes each test decide about a new capability. No test reads such a decision, and in `build_provisioned_caps` the `match` over `CapRequest` right below the literal already forces the author to handle a new request.

Effort: small.

## Relations

- Relates to: [Give the test helpers that are copied between test files one definition each](01M8MKBGB428W16GTGBCCA9V0A-give-the-test-helpers-that-are-copied-between-test-files-one-definition.md), whose `test_caps()` copies are mostly not needed after this
