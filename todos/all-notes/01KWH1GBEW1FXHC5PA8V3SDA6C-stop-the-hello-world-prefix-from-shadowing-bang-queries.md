---
title: "Stop the hello-world prefix from shadowing bang queries"
kind: bug
component: gadgets
impact: low
---
# Stop the hello-world prefix from shadowing bang queries

The hello-world demo gadget claims `!` as an exclusive prefix, so any query starting with `!` skips the bangs gadget. That breaks leading-bang syntax such as `!g rust wasm`, which the bangs gadget supports, while mid-query bangs still work. Read in the code, not reproduced; still so on the R3 branch (`rw-r3async`) on 2026-11-20.

## Problem

Two in-tree gadgets claim the same trigger character with incompatible mechanisms:

- hello-world declares `!` twice: `const PREFIXES: &'static [&'static str] = &["!"]` on its `Gadget` impl (`gadgets/hello-world/src/lib.rs`), which the host reads through `gadget-events.describe` since R3, and `prefixes = ["!"]` in `gadgets/hello-world/manifest.toml`, which stays until step R6 drops the manifest field. Prefix routing is exclusive (ADR 0012): when a gadget's prefix matches the start of the query, only that gadget's `search` runs (`find_prefix_match` in `crates/torchsnap-core/src/gadget_host.rs`).
- The bangs gadget declares no prefix and detects `!bang` tokens anywhere in the query (`find_bang_token` in `gadgets/bangs/src/lib.rs`). Leading-bang syntax is supported and tested: `find_bang_token_leading` asserts that `"!g rust wasm"` resolves the `g` trigger.

With both gadgets enabled, any query beginning with `!` routes exclusively to hello-world, so `!g rust wasm` shows hello-world's petname rows instead of a bang search. The mid-query form (`rust !g wasm`) still works, which makes the breakage look intermittent.

The prefix rules (`prefix_owners` in `gadget_host.rs`) only settle collisions between declared prefixes (a bundled gadget wins, then the earlier start); a prefix against another gadget's in-query trigger is not checked.

## Impact

- Release bundles are unaffected: `gadgets/bundled.toml` ships calculator, emoji-picker, bangs, open-url and awake, not hello-world.
- Every debug build is affected: the dev discovery root loads every directory under `gadgets/` (ADR 0035), so hello-world is present, and if enabled it starves bangs of its primary syntax.
- A user who installs hello-world as a `.torchsnap` archive gets the conflict in a release build.

## Suggested fix

Change hello-world's demo prefix to something unclaimed, for example `hello:` (the template gadget uses `tpl:`), in `PREFIXES` and, until R6, in the manifest. Its tests call `testing::search_with_prefix` with the prefix, so they change with it. Optionally document in the gadget author docs that `!` belongs to the bangs gadget's in-query syntax.

## Relations

- Relates to: [Add a `!` prefix mode with a bang browser to the bangs gadget](01KN82BMJ3Y706TME2PRSA7D2B-add-a-prefix-mode-with-a-bang-browser-to-the-bangs-gadget.md), which would give bangs the `!` prefix itself
