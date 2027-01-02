---
title: "Remove the code that only an expected lint keeps alive"
kind: refactor
component: backend
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, simplification]
---
# Remove the code that only an expected lint keeps alive

Some items in production code have no user, or only tests use them: they were written for a caller that never came, or exist so that a test can read them back. Most are `pub` items of library crates, so the compiler doesn't warn about them. Two carry `expect(dead_code)`, which `rg 'dead_code' crates gadgets tools` finds.

## Finding

No caller outside tests, or none at all (read in the code on 2027-01-02):

- `crates/torchsnap-gadget-runtime/src/runtime/cached_component.rs`: `acquire`, public so that the tests can check the compile and cache flow in isolation. Production goes through `instantiate`.
- `crates/torchsnap-gadget-services/src/caps/filesystem.rs`: `canonical_patterns` (todo `01KWG168A5SPVS73HJ63RFY3TY-build-or-delete-the-unused-canonical-patterns-diagnostics-in-the.md`).
- `crates/torchsnap-gadget-services/src/network/website_metadata/metadata.rs`: the field `url` of `FaviconImageData`.

## Why it is worth less than it costs

Each item is small. Together they are code that looks used and isn't. One of them already has a todo of its own (`canonical_patterns`), which is the price of keeping code that nothing runs: it still has to be correct.

## Proposal

Remove both attributes, lower `pub` to `pub(crate)` where the item has no user in another crate, and let the compiler list what is dead. Delete what it lists. Where only a test reads an item (`acquire`), either the test checks the same thing through the production entry point or the item moves behind `#[cfg(test)]`. The todo on `canonical_patterns` closes with this if its code goes.

## Effort and risk

Small to medium, mechanical, the compiler leads. Tests that used the removed items need another way in; that is the part to weigh per item.

## To assess

- For `CachedComponent::acquire`: are the tests that need it worth keeping in that form?
- `docs/development.md`, "Lints", already says "an `#[expect(lint, reason = "...")]`, never an `#[allow]`", and nothing checks it. No architecture test is needed: clippy has the lints `allow_attributes` and `allow_attributes_without_reason`. Turn on the first in the workspace table once the dead code is gone. The remaining `allow` attributes, in test helpers, fixtures and a macro of the SDK, need a look then.

## Assessment (2026-11-30)

- Verdict: do. Effort: small to medium, compiler-led.
- Closes or shrinks `01KWG168A5SPVS73HJ63RFY3TY` (`canonical_patterns`).
