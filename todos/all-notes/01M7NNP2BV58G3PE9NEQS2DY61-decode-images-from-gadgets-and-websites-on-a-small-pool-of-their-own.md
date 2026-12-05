---
title: "Decode images from gadgets and websites on a small pool of their own"
kind: improvement
component: ui
origin: review
tags: [gpui-rewrite, security, concurrency]
---
# Decode images from gadgets and websites on a small pool of their own

Found on 2026-11-17 by an opus security review of the gadget SVG icon work (finding H3, rewrite logbook `plans/rw-svgicon-opus-review.md`). Untrusted images, gadget icons and website favicons, are decoded on core's blocking pool, the same pool that runs gadget `execute` calls, and a decode that hangs is never cancelled. A hostile picture can therefore tie up threads that gadget actions need.

## Problem

`crates/torchsnap-app/src/models/launcher_jobs.rs` (around lines 61 and 81) runs both the gadget action and the icon load on `BlockingPool::Core`; the gadgets page does the same (`windows/settings/pages/gadgets.rs`, around lines 134-136). The SVG budgets of ADR 0110 bound the known hang and memory paths, but any decoder bug that hangs would still hold a core pool thread for good. Read in the code by the reviewer (2026-11-17).

## Suggested fix

A small dedicated pool (about two threads) for decoding untrusted images, so a stuck decode costs only icons. The decode keeps its view-owned task and fallback icon.

## Test

With a decoder fake that never returns, a gadget action still runs on the core pool while two icon decodes hang.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
