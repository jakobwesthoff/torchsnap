---
title: "Replace the FrecencyCap type alias with a full cap struct"
kind: refactor
component: gadget-host
---
# Replace the FrecencyCap type alias with a full cap struct

`FrecencyCap` is a type alias for `GadgetFrecency`, not a cap struct. `crates/torchsnap-gadget-services/src/caps/frecency.rs` still reads `pub type FrecencyCap = crate::host_api::frecency::GadgetFrecency;` (read in the code on 2026-12-09). The other caps (`OpenerCap`, `HttpCap`, `FilesystemCap`) own their implementation and define their own public interface.

## Why this matters

1. **Inconsistent API.** The alias exposes the full API of `GadgetFrecency`. A cap struct would expose only the methods of the capability contract.

2. **No room for permission logic.** If the cap gains fine-grained permissions, the alias has no place to put the checks.

## Cap contract

`FrecencyCap` exposes `score()`, `scores()`, `apply_scores()`, `top_items()` and `is_enabled()`. `record()` is host-managed (called by `GadgetHost::execute`) and not gadget-facing.

## Suggested step

Add a `FrecencyCap` struct that wraps `GadgetFrecency` and exposes only the contract methods, with unit tests for each method. `OpenerCap` in `crates/torchsnap-gadget-services/src/caps/opener.rs` is an example of the pattern.

## Same pattern elsewhere

`SettingsCap` (`crates/torchsnap-gadget-services/src/caps/settings.rs`) and `IconCacheCap` (`crates/torchsnap-gadget-services/src/caps/icon_cache.rs`) are type aliases of the same kind (checked 2026-11-17 and again on R3's branch, 2026-11-20). Convert them in the same change so the caps follow one shape.
