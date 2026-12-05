---
title: "Migrate gadget IDs to the reverse-domain format"
kind: refactor
component: gadget-host
tags: [api-design, migration]
---
# Migrate gadget IDs to the reverse-domain format

All bundled gadgets currently use short IDs (`calculator`, `bangs`, `emoji-picker` and so on). They should move to the canonical `app.torchsnap.*` reverse-domain format now, to establish the convention before third-party gadgets exist.

## New IDs

- `calculator` becomes `app.torchsnap.calculator`
- `bangs` becomes `app.torchsnap.bangs`
- `emoji-picker` becomes `app.torchsnap.emoji-picker`
- `open-url` becomes `app.torchsnap.open-url`
- `hello-world` becomes `app.torchsnap.hello-world`
- `template` becomes `app.torchsnap.template`
- `awake` and `zerotier`, added since this list was written, the same way

`gadgets/bundled.toml` lists `calculator`, `emoji-picker`, `bangs`, `open-url` and `awake` on R3's branch `rw-r3async` (2026-11-20); nothing has moved to the new format yet.

## Affected locations per gadget

- `manifest.toml` `[gadget] id`
- `bundled.toml` entries
- Settings store keys (`enabled.<id>`, `gadgets.<id>.*`)
- Storage directory (`gadget-home/<id>/`)
- Compile cache paths
- Any hardcoded ID references in native gadgets (clipboard `clipboard-manager`, app-launcher, system-preferences, system-commands) and in the app (`crates/torchsnap-app`)
- Test fixtures under `crates/torchsnap-core/tests/fixtures/`

## Migration

A migration path for existing user settings and data directories is needed. `validate_gadget_id` in `crates/torchsnap-core/src/wasm/manifest/mod.rs` (today `[a-z0-9-]`) must be updated to allow dots. Since the id names directories (`gadget-home/<id>/`, `gadgets/<id>.torchsnap`) and the uninstall path removes `gadget-home/<id>/`, the new rule must refuse empty labels and `..` (a dot only between two non-empty labels), and the tests of the uninstall and loader paths need an id with dots.

The cheap moment is before step U7 of the GPUI rewrite gives the gadget packages their 1.0.0 promise and third-party gadgets exist; the architecture of the gadget rebuild does not mention the reverse-domain format.
