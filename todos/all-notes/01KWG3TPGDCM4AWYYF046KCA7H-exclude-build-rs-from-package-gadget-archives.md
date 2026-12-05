---
title: "Exclude build.rs from package-gadget archives"
kind: bug
component: project
impact: low
---
# Exclude build.rs from package-gadget archives

`package-gadget` does not exclude `build.rs`, although its exclusion list is meant to keep build inputs out. No gadget ships one today, so the gap is latent: a gadget that adds a `build.rs` would put it into its `.torchsnap` archive.

## Problem

`package-gadget` documents its blacklist as excluding "build inputs and developer-only artifacts" (the comment above `package-gadget` in `just/gadgets.just`) and excludes `Cargo.toml`, `Cargo.lock`, and `src/*`, but not `build.rs`, which is equally a Rust build input living at the gadget root. No gadget directory under `gadgets/` has a `build.rs` now (the former `gadgets/emoji-picker/build.rs` is gone; only `gadgets/gadget-sdk/build.rs` exists, and that crate is not packaged), so no archive contains one today.

## Impact

None today. If a gadget added a `build.rs`, it would ship in the archive. That is harmless at runtime (the loader ignores unknown files), but it would contradict the recipe's own contract ("only the compiled binary ships"), leak build-machine details (the script embeds local path conventions), and slightly bloat archives. Any future gadget adding `.cargo/` or `rust-toolchain.toml` at its root would ship those too.

## Suggested fix

Add to the `zip` exclusion list in `package-gadget` (the `zip -r` call in `just/gadgets.just`):

```
-x 'build.rs' \
-x '.cargo/*' \
-x 'rust-toolchain.toml' \
```

Re-run `just build-gadgets` and spot-check a built archive with `unzip -l` afterwards.
