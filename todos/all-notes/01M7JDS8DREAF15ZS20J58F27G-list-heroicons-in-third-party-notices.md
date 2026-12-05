---
title: "List Heroicons in THIRD-PARTY-NOTICES"
kind: bug
component: project
impact: high
horizon: next
origin: review
tags: [gpui-rewrite, dependencies]
---
# List Heroicons in THIRD-PARTY-NOTICES

Found on 2026-11-16 in the analysis of the ui crate's scope: the GPUI build embeds 325 Heroicons v2.2.0 SVGs (`crates/torchsnap-ui/assets/heroicons/`, loaded by `assets.rs` as `HeroIconAssets`), which are MIT-licensed by Tailwind Labs (`assets/heroicons/LICENSE`: "Copyright (c) Tailwind Labs, Inc."), but `THIRD-PARTY-NOTICES`, which ships in the bundle, has no entry for them (`rg -i 'hero|tailwind' THIRD-PARTY-NOTICES` finds nothing, verified by the lead the same day). MIT requires the copyright and permission notice in copies.

## Suggested fix

Add a Heroicons section with version, source URL, the files it covers and the full MIT text, next to the Inter (OFL) and Zed (Apache-2.0) entries. Check whether the bundle stage copies `THIRD-PARTY-NOTICES` into `Contents/Resources` and whether a test pins its sections; if a test lists the expected entries, add Heroicons there. Jakob decided (asqr 01M7JD518MEET36WB7XAWT7467) to fix it at once in a running package.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
