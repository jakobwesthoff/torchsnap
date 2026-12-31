---
title: "Turning a gadget on in Settings holds up its own switch-off and every other settings change"
kind: bug
component: gadget-host
impact: low
origin: review
tags: [concurrency]
---
# Turning a gadget on in Settings holds up its own switch-off and every other settings change

Found in the review of the vacuum without a time limit on 2026-12-30. When
you turn a gadget on in Settings, its start runs on the one thread that
applies settings changes. While the start runs, nothing else on that thread
happens: you cannot turn the gadget off again, and changes to other settings
wait too.

## Problem

`crates/torchsnap-gadget-host/src/settings_dispatch.rs`, `run_dispatch`, takes
the announced changes one after the other. For a gadget's switch it calls
`GadgetHost::handle_setting_changed`, which ends in `GadgetSlot::submit`
(`crates/torchsnap-gadget-host/src/lib.rs`). `submit` runs the gadget's
`enable()` on the thread that called it, together with the first `update` and
the tasks its `start` spawned.

`submit` cuts a running start when the switch goes off
(`cut_start_for_pending_off`, `abort_start`). That call comes from the same
thread, so it cannot run before the start has ended. Read in the code, not
reproduced (2026-12-30).

A start at launch, the restart after a crash and Retry run on other threads.
There the switch-off cuts the start.

## Impact

Each call of a gadget ends at its time limit, so the thread was busy for two
minutes per call at most. A `db.vacuum()` has no time limit. A gadget that
vacuums a large database while it starts therefore holds the thread until the
vacuum has ended, and one that vacuums in a loop holds it until the app quits.

No bundled gadget vacuums in its start.

## Suggested fix

Let `submit` queue the change on the dispatch thread and drain the queue on a
blocking thread. The `CoalescingDispatcher` of the slot already keeps the
order of one gadget's changes. Check what else relies on the change being
applied when `submit` returns, such as the shortcut reactor that runs right
after it.

A test turns a gadget on whose start waits at a gate, turns it off, and
expects `abort_start` while the gate is still closed.
