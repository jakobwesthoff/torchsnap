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

Read in the code again on 2026-11-20. `package-gadget` in `just/gadgets.just` packs with `zip -r`, which stores each entry's mtime and extra fields (uid/gid, extended timestamps). `build-gadget` copies the freshly built `.wasm` into the gadget directory, so that entry gets a new mtime on every build; the other files keep the mtime of the checkout. The entry order follows the directory walk. The gadget frontends that were rebuilt with Vite in 2026-10 are gone with Tauri, so the `.wasm` is now the main source of the difference.

Staging works around it: `tools/stage-bundled-archives` compares entry names and decompressed bytes and keeps an unchanged staged archive (ADR 0068).

## Impact

Archive hashes cannot identify a gadget build, a release cannot be rebuilt bit for bit, and every tool that compares archives must open them.

## Suggested fix

The mascot pack already does this (ADR 0092): `tools/build-mascot-pack` writes its zip with Python's `zipfile`, sorted entries, the zip epoch as every entry's date and one fixed set of attributes, and `tools/tests/test_build_mascot_pack.py` builds it twice from sources with different file times and compares the bytes. Pack gadget archives the same way (a small tool in place of `zip -r`, or `zip -X` with a fixed mtime on a staging copy and a sorted file list), and add the same two-build test for each bundled gadget.
