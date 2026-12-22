---
title: "Make gadget archives byte-reproducible"
kind: chore
component: project
origin: implementation
tags: [tooling]
---
# Make gadget archives byte-reproducible

Two builds of an unchanged gadget give `.torchsnap` archives with different bytes. Found on 2026-10-23: `zipinfo -T target/bundled-gadgets/calculator.torchsnap` showed entries stamped with the build time, and two builds had different SHA-256 sums (99be0c2a… and 95fda913…) with the same content.

## Problem

The cause found on 2026-10-23 is fixed in the packer. `package-gadget` (`just/gadgets.just`, lines 59-63) now runs `cargo torchsnap pack`, and `pack` in `tools/cargo-torchsnap/src/pack.rs` sorts the members and writes fixed timestamps, so the same files pack to the same bytes. The test `the_same_files_pack_to_the_same_bytes` in `tools/cargo-torchsnap/tests/pack.rs` (line 89) covers this for the packer.

Every bundled gadget goes through this tool: `stage-bundled-gadgets` (`just/gadgets.just`) runs `just build-gadget <id>` for each id of `gadgets/bundled.toml`, and `build-gadget` runs `cargo torchsnap build`, which packs through `pack_directory` (`tools/cargo-torchsnap/src/lib.rs`, around line 109). Checked 2026-12-05. What remains is the check per gadget: the packer is deterministic for the same files, but whether two builds of the same gadget produce the same component (`.wasm`) bytes is not verified.

Staging works around it: `tools/stage-bundled-archives` compares entry names and decompressed bytes and keeps an unchanged staged archive (ADR 0031).

## Impact

Archive hashes cannot identify a gadget build, a release cannot be rebuilt bit for bit, and every tool that compares archives must open them.

## Suggested fix

Add a two-build byte check for each gadget in `gadgets/bundled.toml`: build the gadget twice and compare the bytes of the two `.torchsnap` archives. If the component bytes differ, find what the compiler embeds (paths, timestamps) and pin it. Once archives are reproducible, the header of `tools/stage-bundled-archives` ("The archives are not byte-reproducible: `zip` stores every entry's mtime") is outdated and gets corrected; the content comparison there may stay as the cheap check ADR 0031 relies on.
