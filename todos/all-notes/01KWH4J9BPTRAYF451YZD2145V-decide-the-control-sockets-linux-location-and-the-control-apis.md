---
title: "Decide the control socket's Linux location and the control API's authentication"
kind: improvement
component: backend
status: needs-discussion
impact: low
tags: [security]
---
# Decide the control socket's Linux location and the control API's authentication

The control server in `crates/torchsnap-control/src/lib.rs` binds its socket directly at `control.sock` and sets mode 0600 (ADR 0057). Two decisions stay open: whether the socket moves to `$XDG_RUNTIME_DIR` on Linux, and whether the uid check stays enough once the control API gets execute-class methods.

## Linux socket location

On Linux `~/.local/share/app.torchsnap` is 0755 (`create_dir_all` under umask 022), and whether `~` is 0700, 0750 or 0755 depends on the distro. `$XDG_RUNTIME_DIR` (0700 tmpfs, per session, cleaned at logout) is the usual place for such a socket. Moving it changes the documented client contract (`docs/control-api.md`, the user docs, the `info` method's `socket_path`). Only relevant once the GPUI build targets Linux; `torchsnap-platform` has a macOS backend only.

## Already in place

- Mode 0600, set right after the bind; between the bind and the chmod the file has the umask's mode, and the peer check refuses other users either way.
- A peer credential check (`check_peer` in core's control server and in `torchsnap-platform`'s single-instance endpoint): a peer whose effective uid differs from the server's is logged and closed before a request is read. It also covers the macOS case where an inheritable ACL entry on a parent directory survives the chmod.
- Takeover: the single-instance guard decides the primary, the server removes a leftover file and binds over it, and unlinks only a socket file it bound itself (`SocketId`). A deleted socket file stays gone until the next start.

## When the control API grows

Execute-class methods (run a result, open a path) are added to the control API: decide then whether the uid check is enough or the API needs authentication.
