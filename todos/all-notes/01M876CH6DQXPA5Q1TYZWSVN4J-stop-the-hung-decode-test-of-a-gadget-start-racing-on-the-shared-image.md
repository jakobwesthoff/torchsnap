---
title: "Stop the hung-decode test of a gadget start racing on the shared image pool"
kind: bug
component: gadget-host
origin: implementation
tags: [concurrency, testing, gpui-rewrite]
---
# Stop the hung-decode test of a gadget start racing on the shared image pool

`gadget_status::tests::turning_a_gadget_on_gives_it_the_picture_places_its_hung_decodes_held`
(`crates/torchsnap-core/src/gadget_status.rs`, added in eb3a0476) failed
once on 2026-11-24 in the GPUI rewrite's merge gate, inside
`just fullcycle`, with
`assertion failed: matches!(pool.spawn_for(source.clone(), || ()), Err(PoolRefused))`.
The same test passed earlier in the same gate run under
`cargo test --workspace` (log in the GPUI rewrite logbook,
`plans/lead-merge4-merge-check.log`). A test that fails at random hides
real failures and costs a gate run each time it hits.

## Problem

The cause was read in the code, not reproduced. The test works on the
process-wide `ImagePool::shared()`. It fills both decode places of the
source `DecodeSource::Gadget("broken")` with jobs held at a gate, marks
them hung, and then expects the pool to refuse a third job. Every
`TestGadget` in the module has the fixed id `"broken"`, and
`apply_enabled_setting` with `new_enabled == true` calls
`ImagePool::shared().gadget_started(gadget.id())`, which frees the hung
places of that gadget. Any other test in the module that turns its
`TestGadget` on while this test sits between marking its jobs and the
assertion frees the places, and the refused spawn succeeds. The window
is short, so it hits only now and then, more often on a loaded machine.

## Suggested fix

Take the test off shared state, in this order of preference:

- Hand the pool to the code under test (a parameter or a field of the
  gadget's status holder) instead of reaching for `ImagePool::shared()`
  inside `apply_enabled_setting`, so the test owns its own pool. This is
  a small production change and removes the global from every test of
  the start path.
- Or give `TestGadget` a configurable id and use an id only this test
  owns. Test-only, but the global stays and the next test on it can race
  again.

Either way, the test must hold under parallel runs: run the module's
tests a few times in a row with several test threads to check.

## Relations

- Relates to: [Keep a quick command complete when the machine is busy](01M85WDB7PMCZ9MFJ85XG1SVX0-keep-a-quick-command-complete-when-the-machine-is-busy.md)
