---
title: "Installed ZeroTier gadget built against WIT 0.1.0 no longer loads"
kind: bug
component: gadgets
origin: implementation
tags: [error-handling]
---
# Installed ZeroTier gadget built against WIT 0.1.0 no longer loads

Found on 2026-11-15 while checking which gadgets load in the Tauri and
GPUI builds. The ZeroTier gadget installed on the maintainer's machine
(`~/Library/Application Support/app.torchsnap/gadgets/zerotier.torchsnap`,
dated 2026-09-24) fails to enable in 0.16.0, because it imports the
0.1.0 interfaces while the host links `torchsnap:gadget@0.2.0`
(`gadgets/gadget-sdk/wit/torchsnap-gadget.wit`, ADR 0056).

## Problem

Observed on 2026-11-15 in both builds' logs:

    gadget zerotier: enable failed: instantiate WASM gadget `zerotier`:
    instantiate WASM gadget: component imports instance
    `torchsnap:gadget/clipboard@0.1.0`, but a matching implementation was
    not found in the linker

`zerotier` is not in `gadgets/bundled.toml`, so it only reaches users as
an installed archive.

## Impact

The gadget silently stops working after the WIT bump. The message names
a missing linker instance, not that the archive was built for an older
gadget interface.

## Suggested fix

Rebuild and reinstall `gadgets/zerotier` against the current SDK. Check
whether installation and enable reject an archive built for another WIT
major or minor version with a message that says so, and whether the
settings window shows it (ADR 0063).
