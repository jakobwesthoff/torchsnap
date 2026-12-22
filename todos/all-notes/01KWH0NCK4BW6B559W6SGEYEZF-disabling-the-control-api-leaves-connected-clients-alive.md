---
title: "Disabling the Control API leaves connected clients alive"
kind: bug
component: backend
---
# Disabling the Control API leaves connected clients alive

Turning the Control API off in Settings closes the listening socket, but clients that are already connected keep a working session. The docs site (https://docs.torchsnap.app/control-api/#enabling-the-control-api) promises that turning the toggle off "closes the socket and disconnects all clients", so the documented contract is not met today.

## Problem

Read in the code (checked again 2026-12-05). `ControlServer::stop` in `crates/torchsnap-control/src/lib.rs` sends `true` on the shutdown watch channel and removes the socket file, if it is still the one this server bound (`remove_socket_if`):

```rust
fn stop(&mut self) {
    if let Some(tx) = self.shutdown_tx.take() {
        torchsnap_base::best_effort::discard(tx.send(true), "the receiver may be gone");
    }
    if let Some((path, id)) = self.bound.take() {
        remove_socket_if(&path, id);
    }
}
```

The shutdown signal is only observed by the accept loop in `serve` (`tokio::select!` over `shutdown_rx.changed()`, `listener.accept()` and the socket recheck tick). Per-connection tasks are spawned detached with `tokio::spawn` around `handle_connection(...)`, and `handle_connection` loops on `read_request_line` until client EOF, an over-long request or a write error. No shutdown signal reaches it.

Unlinking the socket path does not close Unix stream file descriptors that were already accepted. Every client connected before the toggle-off keeps a fully working JSON-RPC session (show, hide, query, dismiss and status all keep working) for as long as it holds the connection open.

## Impact

- Turning the Control API off in Settings does not revoke access for clients that are already connected. Only new connections are prevented. A long-lived automation client keeps driving the launcher after the user disabled the feature.
- The behavior contradicts the documented contract on the docs site (https://docs.torchsnap.app/control-api/).
- This is a same-user local socket, so it is a correctness and lifecycle bug rather than a privilege issue. Still, "disable" silently not disabling is surprising.

## Suggested fix

Propagate the shutdown signal into connection tasks: pass a clone of `shutdown_rx` to `handle_connection` and `tokio::select!` it against `read_line`. Breaking the loop drops the stream and closes the connection. Alternatively, track the spawned connection task handles and abort them in `stop()`. Either way, add a test that a connected client's next request fails after the setting is toggled off.
