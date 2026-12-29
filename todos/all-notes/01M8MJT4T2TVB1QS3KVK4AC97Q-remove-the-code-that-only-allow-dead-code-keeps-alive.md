---
title: "Remove the code that only `#[allow(dead_code)]` keeps alive"
kind: refactor
component: backend
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification]
---
# Remove the code that only `#[allow(dead_code)]` keeps alive

33 items in production code carried `#[allow(dead_code)]` on 2026-11-29; `rg 'allow\(dead_code'` over `crates/`, `gadgets/` and `tools/` without test files finds 35 attributes on 2026-12-05 (the five `cap_accessor!` lines count one each). Most were written for a caller that never came or exist so that a test can read them back. Since the core split made them `pub` items of library crates, the compiler no longer warns about them either way, so the attribute is the only trace that nobody uses them.

## Finding

Counted on 2026-11-29 with `rg 'allow\(dead_code'` over `crates/` and `gadgets/`, test files left out. Use counts are rough `rg` counts of call sites outside tests.

No caller outside tests, or none at all:

- `crates/torchsnap-gadget-services/src/network/http.rs`: `post`, `put`, `patch`, `delete` and four more attributes in the file. The comment says "Verb-complete surface ... not every verb has an in-repo caller". `request(method, url)` already covers every verb.
- `crates/torchsnap-gadget-services/src/host_api/frecency/mod.rs`: `FrecencyStore::score`, which only tests read.
- `crates/torchsnap-base/src/settings/mod.rs`: `SettingsInit::remove`, "the documented primitive for settings-key migrations". No migration uses it.
- `crates/torchsnap-gadget-runtime/src/runtime/cached_component.rs:122`: `acquire`, public "so the tests check the compile and cache flow in isolation"; production goes through `instantiate`.
- `crates/torchsnap-gadget-runtime/src/bridge/mod.rs` `sql_config` and `runtime/host/sql.rs:41-44` `SqlConfig::Configured { db_path, migrations }`: a copy of the manifest's SQL section kept "so tests can assert on it without reaching into `caps`". The existing todo `01KWFZ4KKAQ7SPWNM2NCKET1GJ-fix-the-always-empty-migrations-list-in-the-bridges-sqlconfig.md` is about a bug in this copy.
- `crates/torchsnap-gadget-services/src/caps/filesystem.rs`: `canonical_patterns` (existing todo `01KWG168A5SPVS73HJ63RFY3TY-build-or-delete-the-unused-canonical-patterns-diagnostics-in-the.md`).
- Fields nobody reads: `crates/torchsnap-storage/src/file_storage.rs:83` (`size`), `crates/torchsnap-gadget-services/src/network/website_metadata/metadata.rs` (`url`), `favicon_store.rs` (`path`).

Removing `sql_config` from the bridge also removes the only use of the parameter `app_data_dir` of `WasmGadgetBridge::new`.

The attribute on `Icon::DataUrl` (`crates/torchsnap-gadget-services/src/host_api/commands/types.rs`), which was in use, is gone.

Line numbers of the list above shifted since 2026-11-29 (for example `SettingsInit::remove` is at `crates/torchsnap-base/src/settings/mod.rs`, `canonical_patterns` at `crates/torchsnap-gadget-services/src/caps/filesystem.rs`); find each by its symbol.

Intended: `gadgets/gadget-ui/src/cmd.rs:294` (`TaskBounds`, a holder for compile-fail doctests).

## Why it is worth less than it costs

Each item is small. Together they are an API that looks larger than it is: a reader of `HttpClient` sees methods and has to find out that nothing calls them. Two of the items already have bug or decision todos of their own (`SqlConfig`'s migrations list, `canonical_patterns`), which is the price of keeping code that nothing runs: it still has to be correct.

## Proposal

Remove every attribute, lower `pub` to `pub(crate)` where the item has no user in another crate, and let the compiler list what is dead. Delete what it lists. Where only a test reads an item (`acquire`, `sql_config_for_tests`), either the test checks the same thing through the production entry point or the item moves behind `#[cfg(test)]`. The two existing todos close with this if their code goes.

What would be lost: the "verb-complete" HTTP client and the migration primitive, both for callers that do not exist. They are a few lines to write when a caller appears.

## Effort and risk

Small to medium, mechanical, the compiler leads. Tests that used the removed items need another way in; that is the part to weigh per item.

## To assess

- For `SqlConfig` and `CachedComponent::acquire`: are the tests that need them worth keeping in that form? (The tests pair may have a view.)
- `docs/development.md`, "Lints", already says "an `#[expect(lint, reason = "...")]`, never an `#[allow]`", and nothing checks it. No architecture test is needed: clippy has the lints `allow_attributes` and `allow_attributes_without_reason`. Turn on the first in the workspace table once the dead code is gone. On 2026-12-26 there were 40 `allow` attributes in `crates/`, `gadgets/` and `tools/`, 35 of them for `dead_code`; the other five need a look.

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small to medium, compiler-led.
- Holds (exactly 33). Closes or shrinks `01KWFZ4KKAQ7SPWNM2NCKET1GJ` (the `SqlConfig` copy) and `01KWG168A5SPVS73HJ63RFY3TY` (`canonical_patterns`). Add the `reason` rule for the attribute (as `expect` already has) in the same step.
