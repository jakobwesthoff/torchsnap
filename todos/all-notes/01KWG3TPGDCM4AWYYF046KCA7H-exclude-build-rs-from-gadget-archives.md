---
title: "Exclude build.rs from gadget archives"
kind: bug
component: project
impact: low
---
# Exclude build.rs from gadget archives

`cargo torchsnap bundle` packs a `build.rs` at a gadget's root into the `.torchsnap` archive, although its exclusion list is meant to keep build inputs out. No gadget of this repository has one today, so the gap is latent here; it also applies to gadgets built outside the repository.

## Problem

The exclusion list is the constant `BUILD_INPUTS` in `tools/cargo-torchsnap/src/pack.rs`: `target`, `Cargo.toml`, `Cargo.lock`, `.cargo`, `src`, `.gitignore` and `.git`, applied only at the gadget root. `build.rs` and `rust-toolchain.toml` are missing. `just bundle-gadget` packs through the same code.

## Impact

Harmless at run time, as the loader ignores unknown files. A packed `build.rs` can carry local path conventions of the build machine and makes the archive slightly larger.

## Suggested fix

Add `build.rs` and `rust-toolchain.toml` to `BUILD_INPUTS` and extend the test `build_inputs_at_the_root_are_excluded` in `tools/cargo-torchsnap/src/pack_tests.rs`. The comment above `bundle-gadget` in `just/gadgets.just` lists the excluded files and changes with it.
