---
title: "Give the Open URL row a key per domain again"
kind: bug
component: gadgets
origin: review
tags: [gpui-rewrite, rewrite-review]
---
# Give the Open URL row a key per domain again

Found in the adversarial review of 2026-11-21 (logbook `plans/night-review-ledger.md`, S5), verified at gpui-rewrite ca345752. The Open URL gadget's row key became the constant "url" (`gadgets/open-url/src/lib.rs:210-212`, `URL_ROW_KEY`, chosen because a domain can exceed the 128-byte key limit). The host's frecency keys usage by (gadget, row key) (`crates/torchsnap-core/src/gadget_host.rs` ~2421 `frecency.record`, frecency/mod.rs ~270-282 `apply_scores`), so every URL opened counts as one item: opening github.com boosts the row for any later domain. The `DetectedUrl` doc (lib.rs ~66-68) still says the domain feeds frecency through the entry id.

## Fix

One key per domain: the domain when it fits 128 bytes, else a prefix cut at a char boundary plus a short stable hash, at most 128 bytes after the validator's cleaning. Fix the doc. Tests: two domains give two keys; a 200-byte domain gives one valid key; two long domains sharing a prefix get different keys.
