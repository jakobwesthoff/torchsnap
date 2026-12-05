---
title: "Take over a stale test-control lock atomically"
kind: bug
component: project
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, testing, tooling]
---
# Take over a stale test-control lock atomically

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S4-4, at `542da996`). The machine-wide lock of `just test-control` can be held by two runs at once after a stale lock, so two app instances fight over the menu bar and screen that the lock protects.

## Problem

`just/rewrite.just` (around lines 97-116): `until mkdir "$lock"; do owner=$(cat "$lock/pid"); if the owner is dead: rm -rf "$lock"; continue; ...`. Two waiters that both see the same dead owner: the first removes and recreates the lock and writes its pid; the second then removes that fresh lock, and its own `mkdir` succeeds. The comment above the recipe expects parallel worktrees to wait for each other, so several waiters are the designed case. The trap `rm -rf "$lock"` removes the lock regardless of who holds it. Read in the code (2026-11-17).

## Impact

After an agent run is killed, two waiting worktrees both start real launcher panels; shown-count and visibility assertions flake without a code change.

## Suggested fix

Move the lock logic into a script under `tools/`. Take over a stale lock atomically (`mv "$lock" "$lock.stale.$$"` succeeds for one waiter only, then remove that; or `shlock`), and let the trap remove the lock only when its pid file holds `$$`.

## Test

A tools/tests case that starts two waiters on a lock whose pid is dead and checks that only one proceeds.
