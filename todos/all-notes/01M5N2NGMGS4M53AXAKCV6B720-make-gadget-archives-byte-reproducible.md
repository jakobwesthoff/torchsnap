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

The cause found on 2026-10-23 is fixed in the packer. `package-gadget` (`just/gadgets.just`, lines 59-63) now runs `cargo torchsnap pack`, and `tools/gadget-tool/src/pack.rs` (lines 48-49) sorts the members and writes fixed timestamps, so the same files pack to the same bytes. The test `the_same_files_pack_to_the_same_bytes` in `tools/gadget-tool/tests/pack.rs` (line 89) covers this for the packer.

What remains is to make sure every bundled gadget goes through this tool and to check the result per gadget.

Staging works around it: `tools/stage-bundled-archives` compares entry names and decompressed bytes and keeps an unchanged staged archive (ADR 0068).

## Impact

Archive hashes cannot identify a gadget build, a release cannot be rebuilt bit for bit, and every tool that compares archives must open them.

## Suggested fix

Check that every gadget in `gadgets/bundled.toml` is packed through `cargo torchsnap pack` and through no other path. Then add a two-build byte check for each of them: build the gadget twice and compare the bytes of the two `.torchsnap` archives.
