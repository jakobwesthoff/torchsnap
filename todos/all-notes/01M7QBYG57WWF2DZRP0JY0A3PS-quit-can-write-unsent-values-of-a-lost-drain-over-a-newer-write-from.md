---
title: "Quit can write unsent values of a lost drain over a newer write from elsewhere"
kind: bug
component: backend
impact: low
origin: review
tags: [gpui-rewrite, concurrency, config]
---
# Quit can write unsent values of a lost drain over a newer write from elsewhere

Found by the opus diff review of the quit-write fix (rw-quitrace, 2026-11-18). The settings model keeps the values of a drain whose job was lost in `unsent`, and quit always writes them. If a writer that bypasses the model (the update machine, the gadget host's crash disable, settings seeding) stored a newer value for such a key and its announcement has not reached the model yet, quit writes the older unsent value over it.

## Problem

`crates/torchsnap-app/src/models/settings.rs`, `flush_blocking`: the quit batch always carries `unsent` (around line 323). A key leaves `unsent` only when the pump delivers a foreign announcement for it (around line 546). A drain is lost only when its job panics inside `port.write`, so the window needs a panic first. Reasoned from the code, not reproduced (2026-11-18).

## Impact

After a rare panic in a settings write, a setting changed from elsewhere just before quit can revert to the value the user set earlier.

## Suggested fix

Have quit compare each unsent value against the store's current value and skip keys the store changed since the drain was lost, or record a per-key order with each write so quit only writes values newer than the store's.
