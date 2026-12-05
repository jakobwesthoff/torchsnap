---
title: "Bring the author docs up to the landed steps U3, R4 and R6"
kind: docs
component: gadget-sdk
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, api-design]
---
# Bring the author docs up to the landed steps U3, R4 and R6

The adversarial review of 2026-11-21 (night range 8e8a00a7..ca345752 and the API round) found the in-repo author docs wrong for an author who follows them today: the skeleton teaches a manifest key the host refuses, examples use types that do not exist, and limits and log targets are stale. The steps so far only marked their passages (`<!-- docs-rewrite: changes with <step> -->`); since U3, R4 and R6 have landed, their marked passages are rewritten now instead of at the final docs pass. Ledgers: logbook `plans/night-review-ledger.md` and `plans/api-review-ledger.md` (ids below).

## What to change (all verified at ca345752)

docs/api/gadget-development.md:
- (SA2, HA2) `[gadget] prefixes` is taught as optional (skeleton text ~:187-190 "The manifest of this gadget lists the same prefix", manifest example ~:1223, paragraph ~:1226-1229, Testing ~:1111-1118). The host refuses the key (`crates/torchsnap-core/src/wasm/manifest/mod.rs:366-372`, `ManifestError::PrefixesMoved`), and so does the SDK harness (`gadgets/gadget-sdk/src/testing/driver.rs:121-145`). Prefixes live only in `Gadget::PREFIXES`; a bundled gadget's also stand in `gadgets/bundled.toml` `[prefixes]`. testing::start checks PREFIXES against bundled.toml and refuses a manifest prefixes key (HA5a).
- (H3, HA3) ~:258-271 says the SDK still has the legacy traits and macros (Lifecycle, Search, Messaging, define_legacy_gadget!, impl_noop_*, ScoredEntry, PostAction, handle_message); none exist (ADR 0122). The catalog signature is `fn catalog(&self) -> Vec<ui::Item<Self::Msg>>` (gadget.rs:145), not `CatalogEntry`; the example ~:457-472 builds with `ui::item(key, title).subtitle(..).icon(Icon::..).primary(..)`; "the host calls it on every keystroke" is wrong: the SDK publishes the list after start and after each call that ran update.
- (HA4) "a gadget cannot clear it itself" (~:843) is false: `Cmd::clear_problem()` (gadget-ui/src/cmd.rs:227), WIT effect `clear-problem`; add it to the start and entry-point effect tables (~:305-306, ~:705-712) and the list of Cmd constructors (~:720, which also lacks task/run/cancel).
- (HA5b) Limits (~:1180-1197) name `entries` and `handle-message` as gadget calls; the classes are Quick (search, disable: 2 s) and Long (enable, describe, update, stats: 10 s) per `crates/torchsnap-core/src/wasm/runtime/limits.rs:196-203`; check the 250 ms busy-gadget rule against the code before keeping it.
- (HA8) "Shipping with the app" (~:2096-2098) lacks the step to add the gadget's PREFIXES to `gadgets/bundled.toml` `[prefixes]`.
- (HA9) ~:1457-1459 names a `types` interface that does not exist; the world imports `tree`, `ui-types` (type-only) and `catalog` (the publish call).
- (HA10) the calculator manifest excerpt (~:2149-2160) is regenerated from `gadgets/calculator/manifest.toml` (no prefixes, `api = "0.8"`, `inline-view = true`).
- (SA1, SA6 part 1) "Testing a gadget" names the real command: `just test-gadget <name>` (new recipe, see the SDK testing todo) and the plain cargo form with `--target` of the host triple, since `gadgets/.cargo/config.toml` defaults to wasm32-wasip2. Add the template-to-running-gadget loop as numbered steps (rename ids and crate, add to members, `just build-gadget x`, restart the debug app; plain `cargo build` does not copy the wasm the manifest names, and there is no reload).
- (HA1) the API version passage (~:16-19, ~:1222, ~:2159) says 0.5; it is 0.8.0 (WIT, SDK, manifests).

docs/api/logging-system.md:
- (HA6) name the package `torchsnap:host` without a version.
- (HA7) drop the `gadget.message` and `gadget.entries` rows (~:299-300; no production emitter, only tests in console/log.rs) and fix the sentence ~:310 to name the last target that exists.

docs/Gadget-Architecture/:
- (H2) 01-overview.md describes WIT 0.5.0 and the removed exports (execute, shortcuts, messaging, tasks, setting-events): bring it to 0.8.0 and the current export list. 05-gadget-messaging.md:169 "The WIT still has messaging.handle-message" is false.
- (HA11) 03-search-pipeline.md:51 cites `gadgets/mod.rs`; the file is `crates/torchsnap-core/src/gadgets/mod.rs`.

CHANGELOG.md [Unreleased]:
- (H4) the Removed bullet "Gadgets have no views of their own (ADR 78)" contradicts the inline view: reword (a gadget's own views are gone except the inline view, ADR 0120); ADR 0078 (branch-only) gains "Amended by [120]", ADR 0120 "Amends [78]".
- (HA5 note) ~:43 says a command, a shortcut or a settings change gets about 2 seconds; those run through update, which gets 10 s.
- (H4 note) ~:90 "memory and tables limited to 256 MiB together" is the WASM store limit, not SQL: move it out of the SQL paragraph.

## Done when

Every passage above matches the code at the commit that lands it; the markers of the rewritten passages are removed, markers of passages that later steps (U4-U7) will change again name those steps; `just lint-gadgets-docs` passes.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
