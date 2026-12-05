---
title: "Remove squirly and nutty references from the codebase"
kind: chore
component: project
impact: low
---
# Remove squirly and nutty references from the codebase

Comments and documentation used to name squirly and nutty as the origin of ported patterns. Once torchsnap has diverged enough that these references are no longer useful context, they go, so the codebase stands on its own. The GPUI rewrite removed nearly all of them; two remain.

## Scope (checked 2026-11-20 with `rg -i 'squirly|nutty|acornkit'` outside `todos/`)

- `crates/torchsnap-network/src/website_metadata/html_fields.rs`, module comment: "Adapted from the squirly project's `html_fields.rs`." Decide whether the provenance line stays (an attribution of the project's own earlier code) or goes.
- `docs/adr/0002-open-windows-through-a-registry-that-presents-fades-and-closes-them-by-kind.md`, Context: "A reference implementation (nutty/squirly) used `compile_error!` ...". An ADR records the context of its decision, so this one most likely stays.

The `nutty` match in `gadgets/emoji-picker/src/emojibase/data.json` is emoji data, not a reference.

## Done when

The code comment is settled and no other reference outside ADR context sections is left.
