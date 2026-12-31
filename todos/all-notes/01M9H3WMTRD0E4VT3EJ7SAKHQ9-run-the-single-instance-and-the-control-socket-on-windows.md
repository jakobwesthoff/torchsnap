---
title: "Run the single instance and the control socket on Windows"
kind: feature
component: platform
status: needs-discussion
horizon: someday
origin: discussion
tags: [windows]
---
# Run the single instance and the control socket on Windows

One running Torchsnap per user is decided by a lock file and a Unix socket in a run directory (ADR 0066), and the control channel is a Unix socket in the same directory (ADR 0032). Both live in code gated on `cfg(unix)`: `crates/torchsnap-platform/src/unix/single_instance.rs`, which macOS and Linux share, and `crates/torchsnap-control/src/server.rs`. Windows has neither.

## What Windows lacks

- The run directory: ADR 0066 names `$XDG_RUNTIME_DIR/app.torchsnap` on Linux and a directory below the app data directory on macOS. Windows has no rule.
- The transport. Whether Unix sockets or another mechanism such as named pipes carries the forwarded launch and the control protocol is open.
- The peer check: the control server and the single instance guard refuse a connection whose peer uid is not their own (`check_peer` in `crates/torchsnap-control/src/server.rs`, and in `crates/torchsnap-platform/src/unix/single_instance.rs` with `getpeereid` on macOS and `SO_PEERCRED` on Linux). Windows needs its own way to tell the same user.
- Tests: `crates/torchsnap-app/tests/single_instance_processes.rs`, the control crate's socket tests and `tools/test-instance-socket` are Unix only.

## Revisit when

When Windows support starts.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
