---
title: "Fail the WASM gadget tests at once when the staged archives are stale"
kind: improvement
component: project
origin: implementation
tags: [testing, tooling]
---
# Fail the WASM gadget tests at once when the staged archives are stale

Tests that load the bundled WASM gadgets read the archives under `target/bundled-gadgets/`. When those archives were built for an older gadget API, the tests do not fail with a reason: they wait and time out. Found on 2026-12-11, after the gadget API went from 0.15 to 0.16.

## Goal

A test that finds a staged archive it cannot use fails at once and says what to run: `just stage-bundled-gadgets`.

## Context

After the rebase onto the API 0.16 work, two `builtin_launcher` tests in `torchsnap-app` timed out after 60 s. `target/bundled-gadgets` still held the 0.15 archives, and `just build-gadgets` does not stage them again. `just stage-bundled-gadgets` fixed it, and 3180 tests passed.

Where the tests load the archives: `crates/torchsnap-app/src/test_support/wasm_gadgets.rs` and `crates/torchsnap-gadget-runtime/tests/bundled_gadget_wasm.rs`.

## Open questions

- Where the check belongs: in the shared loader of the tests, comparing each archive's API version with the host's, or in the recipe that runs the tests.

Jakob, 2026-12-11: file it and fix it at once.
