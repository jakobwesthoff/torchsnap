---
title: "Remove the code that only `#[allow(dead_code)]` keeps alive"
kind: refactor
component: backend
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification]
---
# Remove the code that only `#[allow(dead_code)]` keeps alive

Some items in production code carry `#[allow(dead_code)]`: they were written for a caller that never came, or exist so that a test can read them back. They are `pub` items of library crates, so the compiler doesn't warn about them either way, and the attribute is the only trace that nobody uses them. `rg 'allow\(dead_code' crates gadgets tools` lists them.

## Finding

No caller outside tests, or none at all (read in the code on 2026-12-31):

- `crates/torchsnap-gadget-runtime/src/runtime/cached_component.rs`: `acquire`, public "so the tests check the compile and cache flow in isolation". Production goes through `instantiate`.
- `crates/torchsnap-gadget-runtime/src/bridge/mod.rs`, `sql_config`, and `runtime/host/sql.rs`, `SqlConfig::Configured { db_path, migrations }`: a copy of the manifest's SQL section kept "so tests can assert on it without reaching into `caps`". The todo `01KWFZ4KKAQ7SPWNM2NCKET1GJ-fix-the-always-empty-migrations-list-in-the-bridges-sqlconfig.md` is about a bug in this copy.
- `crates/torchsnap-gadget-services/src/caps/filesystem.rs`: `canonical_patterns` (todo `01KWG168A5SPVS73HJ63RFY3TY-build-or-delete-the-unused-canonical-patterns-diagnostics-in-the.md`).
- Fields nobody reads: `crates/torchsnap-gadget-services/src/network/website_metadata/metadata.rs` (`url`) and `favicon_store.rs` (`path`).

Removing `sql_config` from the bridge also removes the only use of the parameter `app_data_dir` of `WasmGadgetBridge::new`.

## Why it is worth less than it costs

Each item is small. Together they are code that looks used and isn't. Two of them already have bug or decision todos of their own (`SqlConfig`'s migrations list, `canonical_patterns`), which is the price of keeping code that nothing runs: it still has to be correct.

## Proposal

Remove every attribute, lower `pub` to `pub(crate)` where the item has no user in another crate, and let the compiler list what is dead. Delete what it lists. Where only a test reads an item (`acquire`, `sql_config_for_tests`), either the test checks the same thing through the production entry point or the item moves behind `#[cfg(test)]`. The two existing todos close with this if their code goes.

## Effort and risk

Small to medium, mechanical, the compiler leads. Tests that used the removed items need another way in; that is the part to weigh per item.

## To assess

- For `SqlConfig` and `CachedComponent::acquire`: are the tests that need them worth keeping in that form? (The tests pair may have a view.)
- `docs/development.md`, "Lints", already says "an `#[expect(lint, reason = "...")]`, never an `#[allow]`", and nothing checks it. No architecture test is needed: clippy has the lints `allow_attributes` and `allow_attributes_without_reason`. Turn on the first in the workspace table once the dead code is gone. The `allow` attributes for other lints need a look then.

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small to medium, compiler-led.
- Closes or shrinks `01KWFZ4KKAQ7SPWNM2NCKET1GJ` (the `SqlConfig` copy) and `01KWG168A5SPVS73HJ63RFY3TY` (`canonical_patterns`). Add the `reason` rule for the attribute (as `expect` already has) in the same step.
