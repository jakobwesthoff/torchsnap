---
title: "Refuse a backslash and a colon in a gadget asset path"
kind: bug
component: gadget-host
impact: low
origin: review
tags: [security, gpui-rewrite]
---
# Refuse a backslash and a colon in a gadget asset path

`classify_gadget_asset_path` (`crates/torchsnap-core/src/wasm/bindings.rs`)
refuses a `..` segment, a leading slash, a drive letter and `://`, but
returns `assets\icon.svg` and a path with a `:` before the first `/`
(other than a drive letter) as `Relative`. Only the containment check at
read time stops such a path from leaving the gadget's root. Found by the
trust part of the gadget UI design round 2 (2026-11-19), confirmed in the
code the same day and again on 2026-11-21.

## Impact

Low today: the containment check holds. The rule rests on that one check
instead of two once third-party gadgets name their own asset paths.

## Suggested fix

`classify_gadget_asset_path` also refuses a backslash anywhere and a `:`
before the first `/`, each with a test that fails first.

## Relations

- Relates to: ADR 0114, the decision for gadget UI
