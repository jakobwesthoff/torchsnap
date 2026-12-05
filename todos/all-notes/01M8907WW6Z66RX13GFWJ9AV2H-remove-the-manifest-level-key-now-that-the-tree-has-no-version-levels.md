---
title: "Remove the manifest level key now that the tree has no version levels"
kind: refactor
component: gadget-sdk
origin: review
tags: [gpui-rewrite]
---
# Remove the manifest level key now that the tree has no version levels

The strict JSON wire (ADR 0136) removed the UI tree's version-skew layer
(`requires-ui`, fallbacks, classes). The gadget manifest still carries
its own `level` key (`HOST_GADGET_LEVEL` in
`gadgets/gadget-manifest/src/api.rs`, "Level 1 is the only level").
A gadget newer than its host is already refused at load by the
manifest's `api` check.

## Goal

Check what reads `level` besides its own check; then remove the key, its
check and its docs, with the gadgets and fixtures rebuilt and the
released-API contract handled as ADR 0126 says.

Jakob, 2026-11-25 (asqr 01M88ZFENNXC4FTJ1MHG5MH9XY): remove it as soon as
that is sensibly possible, which is once the strict JSON wire is merged.
