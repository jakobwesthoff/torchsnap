---
title: "Replace the FrecencyCap type alias with a full cap struct"
kind: refactor
component: gadget-host
---
# Replace the FrecencyCap type alias with a full cap struct

`FrecencyCap` is a type alias for `GadgetFrecency`, not a cap struct. `crates/torchsnap-gadget-services/src/caps/frecency.rs` still reads `pub type FrecencyCap = crate::host_api::frecency::GadgetFrecency;` (read in the code on 2026-12-09). The other caps (`OpenerCap`, `HttpCap`, `FilesystemCap`) own their implementation and define their own public interface.

## Why this matters

If the cap gains fine-grained permissions, the alias has no place to put the checks. Today it exposes nothing beyond the contract below.

## Cap contract

`FrecencyCap` exposes `top_items()` and `is_enabled()`. The host records uses itself, through `FrecencyStore::record`.

## Suggested step

Add a `FrecencyCap` struct that wraps `GadgetFrecency` and exposes only the contract methods, with unit tests for each method. `OpenerCap` in `crates/torchsnap-gadget-services/src/caps/opener.rs` is an example of the pattern.

## Same pattern elsewhere

`SettingsCap` (`crates/torchsnap-gadget-services/src/caps/settings.rs`) and `IconCacheCap` (`crates/torchsnap-gadget-services/src/caps/icon_cache.rs`) are type aliases of the same kind (checked 2026-11-17 and again on 2026-11-20). Convert them in the same change so the caps follow one shape.
