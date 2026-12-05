---
title: "Judge a gadget manifest's API and level before every other manifest rule"
kind: bug
component: gadget-host
origin: review
tags: [gpui-rewrite, rewrite-review, api-design]
---
# Judge a gadget manifest's API and level before every other manifest rule

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (finding F6, step U1). A gadget built for a newer API that uses a manifest addition of that API fails to load with a TOML or permission error instead of the version refusal that tells the user to update Torchsnap.

## Problem

Design 10.2, "Manifest parse order" (`plans/gadget-ui2/architecture.md` in the rewrite logbook, around line 2856): `[gadget]` with `api` and `level` first, so a version mismatch is reported before another error. `crates/torchsnap-core/src/wasm/manifest/mod.rs`, `Manifest::parse` (around 324-405), exempts only the prefix shape (around 348-352) and the settings page (around 388-396) when `check_gadget_api()` fails (`f044714d`, `b6b1e46a`). The typed `toml::from_str` of the whole manifest (around 325-326), `validate_task_definitions` (332), `validate_permissions` (359-365), `validate_manifest_paths` (372) and the two SQL pairing rules (379-385) still run first. Read in the code, 2026-11-20.

## Impact

A gadget with `api = "0.5"` that uses, for example, a new argv matcher kind (`ArgvMatcherDef` is `#[serde(tag = "kind")]`, `permissions/command.rs` around 221, so an unknown kind fails deserialisation), a new schedule form or a relaxed SQL pairing never reaches `enable`, where "<name> needs a newer version of Torchsnap. Update Torchsnap." is produced (`wasm/bridge.rs` around 808-810).

## Suggested fix

Parse a header view (`{ gadget: { id, name, api, level } }`) first. On an api or level mismatch, return a manifest that carries only what the refusal needs (or a dedicated error that is handled like the refusal) before the typed parse and the other validators run. The two special cases go. Whatever shape the early return takes, it must still reach both places that show the refusal: the enable and the install review.

## Test

In `level_tests.rs`: a newer-API manifest with an unknown argv kind, one with an unknown schedule form and one with an unknown permission each reach the version refusal (red today: `Manifest::parse` returns `NotToml`, `InvalidSchedule` or a permission error).
