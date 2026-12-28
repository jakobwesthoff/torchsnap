---
title: "Make the SDK test harness refuse a filesystem pattern and a code prefix the host refuses"
kind: bug
component: gadget-sdk
impact: low
origin: implementation
tags: [gpui-rewrite, testing]
---
# Make the SDK test harness refuse a filesystem pattern and a code prefix the host refuses

Side finding of the manifest plan (2026-11-21, shared rules of ADR 0009). The SDK test harness (`start` in `gadgets/gadget-sdk/src/testing/driver.rs`) loads the manifest through the shared `torchsnap-gadget-manifest` parse and compares a bundled gadget's prefixes with `gadgets/bundled.toml`. Two checks that the host runs at load are missing there, so a gadget's tests pass and the host refuses the gadget.

## Problem

Read in the code, 2026-11-23, not reproduced with a gadget yet.

- Filesystem patterns: the manifest parse (`validate_fs_pattern` in `gadgets/gadget-manifest/src/permissions/filesystem.rs`) checks that a pattern is absolute, has no `..` and uses known variables. The host compiles the patterns again at load in `compile_fs_patterns` (`crates/torchsnap-gadget-services/src/caps/filesystem.rs`, called through `FilesystemCap::new` from `crates/torchsnap-gadget-host/src/lib.rs`), and refuses `?`, `[`, `]`, `{` and `}` after variable substitution (`UnsupportedGlobCharacter`) and a text globset cannot build (`PatternNotAGlob`). So `/a/?.txt` passes the parse and the host refuses it at load.
- Code prefixes: the host checks the shape of the prefixes a gadget describes at start with `prefix_rules::check_shape` (`crates/torchsnap-gadget-runtime/src/manifest/prefix_rules.rs`: empty, changed by cleaning, blank, too long, duplicate) in `check_described_prefixes` (`crates/torchsnap-gadget-runtime/src/bridge/start.rs`). The harness's `check_prefixes` only compares `Gadget::PREFIXES` and the view prefixes with the list in `bundled.toml`, and does so only for a bundled gadget. A gadget with a duplicate or blank prefix passes its tests.

## Impact

A gadget author learns of the refusal from the app instead of from `cargo test`. Low: the host's message names the problem.

## Suggested fix

Move both checks into the shared manifest crate or a crate the SDK already links (the pattern compile needs `globset`, which the SDK's `testing` feature already has as an optional dependency, `gadgets/gadget-sdk/Cargo.toml` line 27, checked 2026-12-05), and call them from `start_from_with`. The prefix check also covers the prefixes of the views (`G::views()`) and `G::PREFIXES`. Red test first: a fixture manifest with `/a/?.txt`, and a gadget with a duplicate prefix, both fail `start`.
