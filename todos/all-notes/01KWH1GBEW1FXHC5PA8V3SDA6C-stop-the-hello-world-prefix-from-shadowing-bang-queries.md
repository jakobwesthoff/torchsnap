---
title: "Stop the hello-world prefix from shadowing bang queries"
kind: bug
component: gadgets
impact: low
---
# Stop the hello-world prefix from shadowing bang queries

The hello-world demo gadget claims `!` as the prefix of its echo view, so any query starting with `!` opens that view and skips the bangs gadget. That breaks leading-bang syntax such as `!g rust wasm`, which the bangs gadget supports, while mid-query bangs still work. Read in the code, not reproduced; first checked on 2026-11-20, rechecked at HEAD on 2026-12-05, when the claim had moved from the gadget to its view (below).

## Problem

Two in-tree gadgets claim the same trigger character with incompatible mechanisms:

- hello-world has no search prefix (`Gadget::PREFIXES` is empty), but its `EchoView` declares `const PREFIX: Option<&'static str> = Some("!")` (`gadgets/app-torchsnap-hello-world/src/lib.rs`, around line 134), which the host reads from the view list. Prefix routing is exclusive (ADR 0008) and covers view prefixes as well: the longest matching prefix of the query decides, and a view prefix routes the query to the view (`best_prefix` and `route_of` in `crates/torchsnap-gadget-host/src/lib.rs`).
- The bangs gadget declares no prefix and detects `!bang` tokens anywhere in the query (`find_bang_token` in `gadgets/app-torchsnap-bangs/src/lib.rs`). Leading-bang syntax is supported and tested: `find_bang_token_leading` asserts that `"!g rust wasm"` resolves the `g` trigger.

With both gadgets enabled, any query beginning with `!` routes exclusively to hello-world, so `!g rust wasm` opens hello-world's echo view instead of a bang search. The mid-query form (`rust !g wasm`) still works, which makes the breakage look intermittent.

The prefix rules (`prefix_owners` in `crates/torchsnap-gadget-host/src/lib.rs`) only settle collisions between declared prefixes (a bundled gadget wins, then the earlier start); a prefix against another gadget's in-query trigger is not checked.

## Impact

- Release bundles are unaffected: `gadgets/bundled.toml` ships calculator, emoji-picker, bangs, open-url and awake, not hello-world.
- Every debug build is affected: the dev discovery root loads every directory under `gadgets/` (ADR 0018), so hello-world is present, and if enabled it starves bangs of its primary syntax.
- A user who installs hello-world as a `.torchsnap` archive gets the conflict in a release build.

## Suggested fix

Change the echo view's demo prefix to something unclaimed, for example `hello:` (the template gadget uses `tpl:`), in `EchoView::PREFIX`. Its tests in `gadgets/app-torchsnap-hello-world/src/tests.rs` (the view list assertion and `testing::query_with_prefix`) name the prefix, so they change with it. Optionally document in the gadget author docs that `!` belongs to the bangs gadget's in-query syntax.

## Relations

- Relates to: [Add a `!` prefix mode with a bang browser to the bangs gadget](01KN82BMJ3Y706TME2PRSA7D2B-add-a-prefix-mode-with-a-bang-browser-to-the-bangs-gadget.md), which would give bangs the `!` prefix itself
