---
title: "Decide the control socket's Linux location and the control API's authentication"
kind: improvement
component: backend
status: needs-discussion
tags: [security]
---
# Decide the control socket's Linux location and the control API's authentication

The control server in `crates/torchsnap-control/src/lib.rs` binds its socket directly at `control.sock` and sets mode 0600 (ADR 0057). Two decisions stay open: whether the socket moves to `$XDG_RUNTIME_DIR` on Linux, and whether the uid check stays enough once the control API gets execute-class methods. The first one belongs to the first Linux release: the Linux single-instance endpoint needs a location too, and both sockets are decided together.

## Linux socket location

On Linux `~/.local/share/app.torchsnap` is 0755 (`create_dir_all` under umask 022), and whether `~` is 0700, 0750 or 0755 depends on the distro. `$XDG_RUNTIME_DIR` (0700 tmpfs, per session, cleaned at logout) is the usual place for such a socket. Moving it changes the documented client contract (`docs/control-api.md`, which names the macOS path, the user docs, the `info` method's `socket_path`). The same location serves the single-instance endpoint of the todo "Guard the single instance on Linux and forward the launch".

## Already in place

- Mode 0600, set right after the bind; between the bind and the chmod the file has the umask's mode, and the peer check refuses other users either way.
- A peer credential check (`check_peer` in core's control server and in `torchsnap-platform`'s single-instance endpoint): a peer whose effective uid differs from the server's is logged and closed before a request is read. It also covers the macOS case where an inheritable ACL entry on a parent directory survives the chmod.
- Takeover: the single-instance guard decides the primary, the server removes a leftover file and binds over it, and unlinks only a socket file it bound itself (`SocketId`). A deleted socket file stays gone until the next start.

## When the control API grows

Execute-class methods (run a result, open a path) are added to the control API: decide then whether the uid check is enough or the API needs authentication.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
