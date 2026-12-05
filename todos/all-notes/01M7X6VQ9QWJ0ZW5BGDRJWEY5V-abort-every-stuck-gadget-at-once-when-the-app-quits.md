---
title: "Abort every stuck gadget at once when the app quits"
kind: improvement
component: gadget-host
impact: low
horizon: next
origin: review
tags: [gpui-rewrite, concurrency, performance]
---
# Abort every stuck gadget at once when the app quits

Found in the R3 diff review of 2026-11-20 (finding A5). At quit, `disable_slots` in `crates/torchsnap-core/src/gadget_host.rs` calls `disable_by(deadline)` for one slot after another. Once the shared 3 s deadline has passed, each stuck gadget is aborted and then waited for up to its abort window (about 1 s, up to 2 s when the call ignores the cut) before the next one is aborted. With three gadgets stuck in host code, quit takes about 3 s plus 3 x 2 s instead of 3 s plus one abort window.

## Goal

After the shared deadline, every still-busy gadget is aborted at once, then the quit waits one abort window for all of them.

## Proposal

A `Gadget` method that requests the abort without waiting, called by `disable_slots` on every busy slot when the shared deadline passes, followed by one shared wait and the bounded `clear_caps`. A cheap variant, a shared abort deadline inside `disable_by`, was tried in the R3 fix batch and rejected: it left a second stuck gadget no abort window at all.

## Done when

A test with several fake gadgets that do not stop shows the quit ends within the deadline plus one abort window.

## Decisions

- 2026-11-20, Jakob: file it and implement it in the running GPUI rewrite round.
