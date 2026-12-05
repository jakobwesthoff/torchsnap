---
title: "Fix silent gaps in the gadget response conversion"
kind: bug
component: gadget-host
impact: low
---
# Fix silent gaps in the gadget response conversion

The WIT-to-native response conversion loses information in three places, and each loss is silent. Malformed custom-UI data disappears, a guest's `nothing` answer is treated as an empty result list, and relative asset icon paths reach URLs unencoded.

## Problem
Read in the code, not reproduced.

Three small semantics gaps in the WIT→native response
conversion:

1. **Malformed `data` JSON is silently dropped.**
   `parse_optional_json`
   (`crates/torchsnap-core/src/wasm/bindings.rs`) maps a gadget's
   unparseable `view-response.data` string to `None` with no
   diagnostic. Contrast the asset-icon resolver in the same
   file, which returns warnings that the bridge logs. A gadget
   author whose custom UI mysteriously receives no data gets
   zero feedback.
2. **`SearchResponse::Nothing` is conflated with
   `Results([])`** (the `SearchResponse` conversion in `bindings.rs`). The WIT gives guests two
   distinct variants; the host converts both to
   `GadgetResponse::Results(vec![])`. Per the bridge comment
   (in `search` in `bridge.rs`), empty results actively evict stale
   frontend entries, so a guest returning `Nothing`
   ("not participating") behaves identically to "participating
   with zero hits". If that equivalence is intended, the WIT
   `nothing` variant is redundant and should say so in its doc;
   if not, `Nothing` should map to the bridge returning `None`.
3. **Relative `AssetIcon` paths are spliced into URLs without
   validation or encoding** (the asset icon resolver in `bindings.rs`):
   `format!("torchsnap-gadget://localhost/{gadget_id}/{path}")`.
   A path containing spaces, `#`, or `?` produces a URL whose
   fetch will fail or truncate. Nothing runs
   `validate_gadget_path` here (rejection currently relies on
   the source layer at serve time). Percent-encode the path
   segments when building the URL. The asset protocol decodes the
   file path exactly once (`serve_gadget_asset` in
   `src-tauri/src/wasm/protocol.rs`), so encode each segment once
   with the same percent-encoding.

## Impact
All three degrade silently: missing custom-UI data, stale-entry
eviction differences, and broken icons, each without a log line
pointing at the cause.

## Suggested fix
Return a warning from `parse_optional_json` failures like the
icon resolver does. Decide and document the `Nothing` semantics.
Validate and percent-encode asset icon paths at rewrite time.
