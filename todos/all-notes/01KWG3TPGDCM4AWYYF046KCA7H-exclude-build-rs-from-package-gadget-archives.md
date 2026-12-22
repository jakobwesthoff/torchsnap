---
title: "Exclude build.rs from package-gadget archives"
kind: bug
component: project
impact: low
---
# Exclude build.rs from package-gadget archives

`package-gadget` does not exclude `build.rs`, although its exclusion list is meant to keep build inputs out. No gadget ships one today, so the gap is latent: a gadget that adds a `build.rs` would put it into its `.torchsnap` archive.

## Problem

The recipe `package-gadget` in `just/gadgets.just` (line 59) runs `cargo run ... -p cargo-torchsnap --bin cargo-torchsnap -- pack "gadgets/{{ name }}"`. There is no `zip -r` call any more. The exclusion list is the constant `BUILD_INPUTS` in `tools/cargo-torchsnap/src/pack.rs` (lines 24-31): "target", "Cargo.toml", "Cargo.lock", "src", ".gitignore" and ".git", applied only at the gadget root.

`build.rs` is not in `BUILD_INPUTS`, so a `build.rs` at a gadget root would be packed. No gadget under `gadgets/` has one today.

## Impact

None today. If a gadget added a `build.rs`, it would ship in the archive. That is harmless at runtime, as the loader ignores unknown files, but it would leak build-machine details (the script can embed local path conventions) and slightly bloat archives. A gadget adding `.cargo/` or `rust-toolchain.toml` at its root would ship those too.

## Suggested fix

Add "build.rs" to `BUILD_INPUTS` in `tools/cargo-torchsnap/src/pack.rs`, and if wanted ".cargo" and "rust-toolchain.toml" as well. Add a test next to `build_inputs_at_the_root_are_excluded` in the same file. Spot-check a packed archive with `unzip -l`.
