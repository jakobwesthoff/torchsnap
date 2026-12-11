---
title: "Decide whether the control API needs more than the same-uid check"
kind: investigation
component: backend
status: needs-discussion
horizon: someday
tags: [security]
---
# Decide whether the control API needs more than the same-uid check

The control server in `crates/torchsnap-control/src/lib.rs` accepts every peer with the server's effective uid and refuses all others (ADR 0057). The channel is off by default and has to be turned on in the settings, so whoever turns it on accepts that every process of the same user can steer the app. Linux changes nothing about this: the peer check reads the uid there too (`SO_PEERCRED` in place of `getpeereid`), and the socket moves to a private 0700 directory on both systems (todo "Guard the single instance on Linux and forward the launch"). The question is whether the uid check stays enough once the API can do more than read and show.

## Already in place

- Mode 0600, set right after the bind; between the bind and the chmod the file has the umask's mode, and the peer check refuses other users either way.
- A peer credential check (`check_peer` in core's control server and in `torchsnap-platform`'s single-instance endpoint): a peer whose effective uid differs from the server's is logged and closed before a request is read. It also covers the macOS case where an inheritable ACL entry on a parent directory survives the chmod.

## Decisions

- 2026-12-10, Jakob: the same-uid check stays, no token. The channel is opt-in, and same-user access is the accepted consequence of turning it on. He sees no reason for more today.

## Revisit when

The control API gets execute-class methods (run a result, open a path), or the channel becomes on by default.
