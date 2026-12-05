---
title: "Report malformed gadget data and decide what a nothing answer means"
kind: bug
component: gadget-host
impact: low
origin: review
---
# Report malformed gadget data and decide what a nothing answer means

The conversion of a WASM gadget's search answer into the host's types loses information in two places, both silently. Read in the code on 2026-11-16, not reproduced. A third gap of the same review (relative asset icon paths spliced into URLs without encoding) is handled with the icon parity work.

## Problem

1. **Malformed `data` JSON disappears without a trace.** `parse_optional_json` in `crates/torchsnap-core/src/wasm/bindings.rs` maps an unparseable `view-response.data` string to `None` and logs nothing. The asset icon resolver in the same file returns warnings the bridge logs; this path does not. The host ignores view data today (ADR 0078), but `data` is part of the WIT, and a gadget author gets no feedback that it was malformed.
2. **`SearchResponse::Nothing` is treated like an empty result list.** The `From<wit::SearchResponse>` conversion in `bindings.rs` maps `Nothing` to `GadgetResponse::Results(vec![])`. Empty results evict the gadget's earlier entries for the query, so a gadget answering "not participating" behaves exactly like "participating with zero hits". If that is intended, the WIT doc of `nothing` should say so; if not, `Nothing` should leave the gadget's entries untouched (the bridge returning no response).

## Impact

A gadget author debugging a gadget gets no log line for bad data, and the two answers the WIT distinguishes act the same.

## Suggested fix

Log a warning (with the gadget id) when `data` fails to parse, the way icon warnings are logged. Decide the `Nothing` semantics, test both variants against the launcher's eviction behaviour, and document the decision in the WIT doc comment.
