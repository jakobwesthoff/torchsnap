---
title: "Run the real 0.16.0 update archive tests before every release"
kind: chore
component: project
origin: review
tags: [gpui-rewrite, rewrite-review, testing]
---
# Run the real 0.16.0 update archive tests before every release

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S4-3, at `542da996`). The only tests that verify and unpack a real Tauri-era release archive with the rewrite's own updater code are `#[ignore]`d and need the 57 MiB archive in `TORCHSNAP_REAL_UPDATE_ARCHIVE`. No recipe, rehearsal or release step runs them.

## Scope

- `crates/torchsnap-core/src/updates/verify.rs`, `real_0_16_0_archive_verifies_with_the_embedded_key` (around lines 341-355), and `updates/extract.rs`, `real_0_16_0_archive_unpacks_under_the_allowlist` (around lines 967-980).
- The non-ignored `real_0_16_0_signature_decodes_and_matches_the_release_key` (verify.rs, around line 304) verifies empty data; it proves the signature decodes and names the release key, not that the signature verifies over real bytes.
- Only `docs/development.md` (around line 130) mentions the variable.

## Why it matters

The new verifier and extractor replace Tauri's. If the signed-bytes convention (prehash, trusted comment) or the tar layout differs from what the real releases use, updates fail for every user and no gate shows it before the release is public.

## Done when

`release-build` (or a rehearse recipe it depends on) downloads the published 0.16.0 `Torchsnap.app.tar.gz` into a cache directory, sets `TORCHSNAP_REAL_UPDATE_ARCHIVE` and runs `cargo test -p torchsnap-core real_0_16_0_archive -- --ignored`, and fails when the tests fail or the archive cannot be fetched.

## Relations

- Relates to: [Run the end-to-end control tests and visual tests in a required gate](01M7MPMVC996MQC4XAK63K65WZ-run-the-end-to-end-control-tests-and-visual-tests-in-a-required-gate.md), another test suite no gate runs
