---
title: "Replace the FrecencyCap type alias with a full cap struct"
kind: refactor
component: gadget-host
---
# Replace the FrecencyCap type alias with a full cap struct

`FrecencyCap` is a type alias for `GadgetFrecency`, not a cap struct. `crates/torchsnap-core/src/caps/frecency.rs` line 16 still reads `pub type FrecencyCap = crate::frecency::GadgetFrecency;`. The other caps (`OpenerCap`, `HttpCap`, `FilesystemCap`) own their implementation and define their own public interface.

## Why this matters

1. **Inconsistent API.** The alias exposes the full API of `GadgetFrecency`. A cap struct would expose only the methods of the capability contract.

2. **No room for permission logic.** If the cap gains fine-grained permissions, the alias has no place to put the checks.

## Cap contract

`FrecencyCap` exposes `score()`, `scores()`, `apply_scores()`, `top_items()` and `is_enabled()`. `record()` is host-managed (called by `GadgetHost::execute`) and not gadget-facing.

## Suggested step

Add a `FrecencyCap` struct that wraps `GadgetFrecency` and exposes only the contract methods, with unit tests for each method. `crates/torchsnap-core/src/caps/opener.rs` line 72 is an example of the pattern.

## Same pattern elsewhere

`SettingsCap` (`crates/torchsnap-core/src/caps/settings.rs`, around line 13) and `IconCacheCap` (`caps/icon_cache.rs`, around line 5) are type aliases of the same kind (checked 2026-11-17). Convert them in the same change so the caps follow one shape.
