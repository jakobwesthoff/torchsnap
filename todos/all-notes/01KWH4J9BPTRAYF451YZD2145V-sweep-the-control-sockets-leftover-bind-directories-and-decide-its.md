---
title: "Sweep the control socket's leftover bind directories and decide its Linux location"
kind: bug
component: backend
status: needs-discussion
impact: low
tags: [security]
---
# Sweep the control socket's leftover bind directories and decide its Linux location

The control server in `crates/torchsnap-core/src/control/mod.rs` binds its socket in a private `.control-<pid>.tmp/` directory next to `control.sock` and renames it into place. A crash between creating that directory and removing it leaves it behind. The next start under the same pid removes it; a start under another pid does not, so such leftovers pile up in the data directory. Whether the socket moves to `$XDG_RUNTIME_DIR` on Linux is an open decision.

## Problem

Read in the code (`bind_restricted`, `private_dir`). Nothing sweeps `.control-*.tmp` directories whose pid no longer runs.

## Impact

Clutter in the data directory after crashes; no security effect, since each leftover is a 0700 directory of the user.

## Open decision

On Linux `~/.local/share/app.torchsnap` is 0755 (`create_dir_all` under umask 022), and whether `~` is 0700, 0750 or 0755 depends on the distro. `$XDG_RUNTIME_DIR` (0700 tmpfs, per session, cleaned at logout) is the usual place for such a socket. Moving it changes the documented client contract (`docs/control-api.md`, the user docs, the `info` method's `socketPath`). Only relevant once the GPUI build targets Linux; `torchsnap-platform` has a macOS backend only.

## Already in place

- Mode 0600, set in the private directory before the rename, so the umask does not decide who connects.
- A peer credential check (`check_peer` in core's control server and in `torchsnap-platform`'s single-instance endpoint): a peer whose effective uid differs from the server's is logged and closed before a request is read. It also covers the macOS case where an inheritable ACL entry on a parent directory survives the chmod.
- Takeover: the single-instance guard decides the primary, the server binds over a socket that still answers, unlinks only a socket file it bound itself, and binds again when its file disappears.

## When the control API grows

Execute-class methods (run a result, open a path) are added to the control API: decide then whether the uid check is enough or the API needs authentication.

## Suggested fix

At bind, remove `.control-<pid>.tmp` directories next to the socket whose pid does not run (`kill(pid, 0)` fails with `ESRCH`).
