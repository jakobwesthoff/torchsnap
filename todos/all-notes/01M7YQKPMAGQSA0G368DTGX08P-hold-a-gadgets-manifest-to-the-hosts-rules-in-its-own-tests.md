---
title: "Hold a gadget's manifest to the host's rules in its own tests"
kind: feature
component: gadget-sdk
origin: review
tags: [gpui-rewrite, rewrite-review, testing, api-design]
---
# Hold a gadget's manifest to the host's rules in its own tests

Found in the API review of 2026-11-21 (developer experience, logbook `plans/api-review-ledger.md`, SA3), verified at gpui-rewrite ca345752. `testing::start` reads only `[settings]`, `[shortcuts]` defaults, `[permissions]` and `[storage.sql]` migrations from the manifest, with raw `toml::Table` lookups (`gadgets/gadget-sdk/src/testing/manifest.rs` ~1-105). Everything else the host's `Manifest::parse` refuses goes unchecked in `cargo test`: invalid cron and duplicate task ids, settings-page validation (an item key not in `[settings]`, unknown item types), the path safety of `wasm`, icon and migrations, a bad `api` or `level`, unknown permission keys (a typo like `sql_storage = true` reads as false, and the fake then refuses the call with a permission error far from the cause). `seed_permissions` uses `unwrap_or(false)`, so a wrong-typed value passes. The author learns of each only when the app refuses the gadget at load. Host checks: `crates/torchsnap-core/src/wasm/manifest/{mod.rs, tasks.rs, settings_page.rs, paths.rs, permissions/}`.

## Agreed direction

Move the manifest schema and its validation (parse, paths, settings page, tasks, permissions) into a native-only crate shared by core and the SDK's testing harness, the way `gadgets/gadget-sql` shares the SQL rules (its lib.rs says why); `testing::start` calls the shared parse and fails with the host's text. Plan first (what moves, the crate direction rules of ADR 0073 and the architecture test, the licence of any dependency), then test first: one red test per refusal class through `testing::start`.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
