---
title: "Check gadget display names, link hosts and the rest of the asset path rule"
kind: bug
component: gadget-host
impact: low
origin: review
tags: [security, gpui-rewrite]
---
# Check gadget display names, link hosts and the rest of the asset path rule

Three checks on gadget-provided text are weaker than their surroundings
suggest. Found by the trust part of the gadget UI design round 2
(2026-11-19, rewrite logbook `plans/gadget-ui2/trust-draft.md`, section
12), each confirmed in the code by the lead the same day.

## Problem

- **Display names are unchecked.** `Manifest::name` is a plain `String`
  (`crates/torchsnap-core/src/wasm/manifest/mod.rs:131`) shown in the
  settings sidebar and section header; no length, control-character or
  look-alike check runs at parse. `validate_gadget_id` checks only the id.
- **`is_safe_link` parses no host.** Its doc comment says "`http` or
  `https` with a host part" (`crates/torchsnap-ui/src/markdown/parse.rs:75-78`),
  but it only requires that something follows the scheme, so
  `https://@evil.example/` or `https:///path` pass.
- **Backslashes and a colon in a gadget asset path count as relative.**
  `classify_gadget_asset_path` (`crates/torchsnap-core/src/wasm/bindings.rs`)
  refuses a `..` segment, a leading slash, a drive letter and `://`, but
  `assets\icon.svg` and a `:` before the first `/` (other than a drive
  letter) are returned as `Relative`; only the containment check at read
  time stops them from leaving the gadget's root.

## Impact

Low today, since gadgets are first-party: a long or misleading name, a
link with a userinfo part, and an asset path that relies on one check
instead of two. It matters once third-party gadgets get their own UI.

## Suggested fix

A manifest name rule (length, no control or bidi characters, trimmed);
`is_safe_link` parses the authority and requires a host without
userinfo, with the doc comment matching; `classify_gadget_asset_path`
also refuses a backslash and a `:` before the first `/`. Each with a test
that fails first.

## Relations

- Relates to: ADR 0114, the decision for gadget UI
