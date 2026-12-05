---
title: "A control handle stop can leave the server or its socket behind"
kind: bug
component: backend
tags: [gpui-rewrite, testing]
---
# A control handle stop can leave the server or its socket behind

Found on 2026-11-17 while fixing the flaky `control::server_tests::the_handle_stops_the_server_and_removes_its_socket`. That flake had two causes, both fixed on 2026-11-17: the initial start took the server mutex only after the socket was bound, and the accept loop could rebind the socket after `stop` removed it. Two narrower windows remain.

## Problem

Both are in `crates/torchsnap-core/src/control/mod.rs`, read in the code and not reproduced (2026-11-17).

1. **Stop before the reactor task runs.** `start_control_server_reactor` spawns a task that starts the server when the setting is enabled. `ControlHandle::stop` locks the mutex and stops whatever it finds. When `stop` runs before that task has taken the lock for the first time, it finds `None`, returns, and the task then starts a server with its socket. The window is the time between `crate::runtime::spawn` and the task's first poll, which a quit right after startup can hit.
2. **Stop during a rebind.** `serve` checks on every recheck tick that its socket file exists and binds it again when it is missing. `stop` sends the shutdown and then removes the file. When `stop` runs while `serve` is already inside the tick arm, rebinding, the shutdown is seen only on the next loop turn, and the freshly bound socket file can outlive the stop. The `biased` select only decides which arm wins when both are ready; it cannot help once the tick arm runs.

## Impact

A quit during startup, or one that coincides with a rebind, leaves a control server or a socket file behind until the process exits. A stale socket file stays after the exit.

## Suggested fix

1. Give the handle a stopped flag that `stop` sets under the mutex and the reactor checks under the same lock before every start, in the initial branch and in the settings-change loop. Test it with a gate that holds the spawned task before its first lock, calls `stop`, releases the task and asserts that no socket appears.
2. In the tick arm, check the shutdown receiver (`*shutdown_rx.borrow()`) after the rebind and remove the socket just bound when shutdown was signalled meanwhile. Test it with a hook that holds the rebind, calls `stop`, releases it and asserts that no socket remains.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
