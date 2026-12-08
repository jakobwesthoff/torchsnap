---
title: "Launcher test helper panics when the views gadget starts late"
kind: bug
component: platform
origin: implementation
tags: [testing, concurrency]
---
# Launcher test helper panics when the views gadget starts late

Found on 2026-12-08 during the root nextest run for the `clean_line`
fix (`e4ac47ece`, `a98cf71b8`): `torchsnap-app`
`launcher_window_tests::a_click_on_a_link_opens_it_through_the_host_and_a_link_the_tree_lacks_is_refused`
panicked with "there is no reactor running". The test passed 5 of 5
runs on its own, so it fails only under load.

## Problem

`crates/torchsnap-app/src/adapters/launcher_tests.rs`,
`wait_until_the_view_routes`, polls with
`runtime::block_on(tokio::time::sleep(...))`. The argument is evaluated
before `torchsnap_base::runtime::block_on` enters the runtime, and
`tokio::time::sleep` needs a current runtime when it is created. So the
helper panics whenever the views gadget has not started by the first
check, which happens only under load. Read in the code on 2026-12-08,
matching the observed panic; not reproduced deterministically yet. It is
the only place in the repository with this pattern.

## Impact

Every test that waits for a view through this helper can fail at random
under a loaded `just test`, which makes the gates unreliable.

## Suggested fix

Create the timer inside the runtime, for example
`runtime::block_on(async { tokio::time::sleep(...).await })`. First add
a regression test that makes the gadget start late, or that runs the
helper's sleep path, and see it fail.
