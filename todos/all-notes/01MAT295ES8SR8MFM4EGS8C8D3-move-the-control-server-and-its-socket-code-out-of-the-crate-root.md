---
title: "Move the control server and its socket code out of the crate root"
kind: refactor
component: backend
impact: low
origin: review
tags: [cleanup, windows]
---
# Move the control server and its socket code out of the crate root

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code, not tried.

`crates/torchsnap-control/src/lib.rs` (about 610 lines) holds the socket setup, the peer check, the accept loop, the connection handling, the JSON-RPC dispatch and the settings reactor. About twenty items each repeat `#[cfg(unix)]`, beside `unsupported.rs` for the other side.

## Proposal

`server.rs` (socket, `ControlServer`, peer check, connections, dispatch) behind one `#[cfg(unix)] mod server;`, and `reactor.rs` (`ControlHandle`, `start_control_server_reactor`, `run_reactor`). The reactor compiles on every system and uses either `ControlServer`, so it stays outside the `cfg`. `lib.rs` keeps the module list and the re-exports. The six test modules move with what they test and only their imports change.

One `cfg` then says what the Windows port has to replace.

Against it: 600 lines in one file are still readable. Worth doing before the Windows work rather than for its own sake.

Effort: small.

## Relations

- Relates to: [Run the single instance and the control socket on Windows](01M9H3WMTRD0E4VT3EJ7SAKHQ9-run-the-single-instance-and-the-control-socket-on-windows.md)
