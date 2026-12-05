---
title: "Quit can write an older settings value over a write landing just before it"
kind: bug
component: backend
impact: low
origin: review
tags: [concurrency, gpui-rewrite, rewrite-review]
---
# Quit can write an older settings value over a write landing just before it

Found in the opus verification of the failed-save work (branch
rw-savefail, 2026-11-17). When the app quits right after a settings drain
job wrote its batch but before that drain's completion ran on the main
thread, quit writes the drain's in-flight values again. If another part
of the app wrote the same key in between, quit puts the older value back.
Read in the code, not reproduced.

## Problem

`SettingsModel::flush_blocking` (crates/torchsnap-app/src/models/settings.rs)
merges `in_flight`, the unsent values and the queue and writes them under
`write_order`. `in_flight` is cleared only in `drain_finished`, which runs
on the foreground after the job. The window runs from the job's
`store.set` to quit's `store.set` while `drain_finished` has not run:
about one main-thread turn, longer if quit is already running.

"Another part of the app" means an in-process writer of the shared store:
the update state machine (`updates.skippedVersion`, core
`updates/state.rs`), the welcome flow (`windows/welcome.rs`), the gadget
host (`gadgets.<id>.*`, `enabled.<id>`). Not another window, as all
windows share one `SettingsModel`, and not an edit of the file outside the
app.

## Impact

Needs a same-key write within milliseconds of quit. The user's own value,
saved just before, wins over the other writer's newer one.

## Suggested fix

Keep the job's outcome next to the number, for example
`Mutex<{ generation, written: Option<u64> }>`, with the job recording a
successful write. `flush_blocking` takes the lock first, builds its batch
afterwards and leaves out `in_flight` when that drain has already written.
The test needs a pool that runs the closure but holds back the drain's
completion.
