---
title: "A gadget can inflate an oversized archive asset on every read"
kind: improvement
component: gadget-host
impact: low
origin: review
tags: [security, memory, performance, gpui-rewrite]
---
# A gadget can inflate an oversized archive asset on every read

Found in the opus diff review of the WASM size caps (2026-11-18). The install
check refuses an archive only for an oversized component; assets are checked
only when read. A gadget whose archive holds a deflate bomb as an asset can
read that asset in a loop, and each read pays up to the 32 MiB asset cap of
inflate work plus a buffer of that size before the cap refuses it.

## Problem

`crates/torchsnap-core/src/wasm/source.rs`, the `ArchiveSource` file read:
every call looks the entry up with `by_name` and decompresses it again up to
the cap. The archive mutex serialises the reads, so memory peaks at about one
cap per gadget; the cost is repeated CPU work and allocation churn. Reasoned
from the code, not measured (2026-11-18).

## Impact

A malicious or broken gadget burns CPU and memory in a loop without failing
for good. It cannot exceed the cap per read.

## Suggested fix

Check every asset entry against the asset cap at install, the same way the
component is checked, so such an archive never gets installed. Alternatively
remember entries that failed the cap and refuse them without inflating again.
