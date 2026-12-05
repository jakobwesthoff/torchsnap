---
title: "The control server socket test races the server shutdown"
kind: bug
component: backend
impact: high
origin: implementation
tags: [gpui-rewrite, testing]
---
# The control server socket test races the server shutdown

Found on 2026-11-17 in the kache trial (rewrite logbook `plans/kache-trial-2026-11-17.md`). `control::server_tests::the_handle_stops_the_server_and_removes_its_socket` (`crates/torchsnap-core/src/control/mod.rs` around lines 1452-1469) calls `handle.stop()` and asserts at once that the socket file is gone. The removal evidently does not happen synchronously inside `stop()`: the test failed in two `just fullcycle` runs at gpui-rewrite 564d6e07, both in the test run right after the compile, while the kache daemon was storing the new artifacts and the machine was busy. It passes alone (3 of 3) and in repeated `cargo test --workspace` runs (2 of 2).

## Impact

Every gate (`just fullcycle`, the lead's merge gates, CI) can fail on a busy machine without any code change; with kache in use it fails reproducibly in the first test run after a compile.

## Suggested fix

Find out whether `stop()` is meant to remove the socket before it returns. If yes, make it so (join the server task or remove the file in `stop()`), with this test as the pin. If no, the test waits for the removal with the existing `wait_for(&socket, false)` helper, the same way it waits for the socket to appear. No sleeps.

## Test

The test itself, plus a load variant: run it many times under parallel CPU load (for example `--test-threads` high with a busy-loop thread) and it must not fail.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
