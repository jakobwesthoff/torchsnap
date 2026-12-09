---
title: "Two near-identical lexical path normalizers in wasm module"
kind: refactor
component: gadget-host
impact: low
---
# Two near-identical lexical path normalizers in wasm module

`gadgets/gadget-manifest/src/gadget_path.rs` and `crates/torchsnap-gadget-services/src/gadget_source/path_safety.rs` each define a lexical normalizer that walks `Path::components()` and resolves `.` and `..`. They differ in exactly one branch: when `pop()` fails on a leading `..`, `gadget_path.rs` drops the component while `path_safety.rs` keeps it. That divergence is silent, and a fix to one will not reach the other.

## Problem
`normalize_path` (`gadgets/gadget-manifest/src/gadget_path.rs`, the manifest rules crate that core depends on) and `lexically_normalize` (`crates/torchsnap-gadget-services/src/gadget_source/path_safety.rs`) implement the same algorithm. The module comment in `path_safety.rs` (near the top) accepts the coexistence of the two validators (`validate_gadget_path` and `canonical_under_root`) as solving different problems, which is fine. The duplicated normalizer helper is a separate matter. Each copy has its own test suite (`gadget_path.rs`, and the tests in `path_safety.rs`). Both still exist on R3's branch `rw-r3async` (2026-11-20).

## Impact
Maintenance drift risk: a fix to one normalizer (for example around `..` retention or prefix handling) will not reach the other. Today both call sites guard their inputs so the divergent branch is unreachable, but that invariant lives only in comments.

## Proposal
Extract one normalizer into a shared location and use it from both. Take the conservative `path_safety.rs` variant, which preserves unresolvable `..`. Keep both validators as they are.
