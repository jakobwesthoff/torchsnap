# 57. Protect the control socket by the peer check and bind it directly at its path

Date: 2026-12-03

## Status

Accepted

Amended by [79. Decide the single instance by a lifetime lock and keep its sockets in one run directory](0079-decide-the-single-instance-by-a-lifetime-lock-and-keep-its-sockets-in-one-run-directory.md)

Relates to [32. Drive the GPUI app over the control channel in an isolated test instance](0032-drive-the-gpui-app-over-the-control-channel-in-an-isolated-test-instance.md)

## Context

The control server let only the user's own processes talk to it through three layers. The kernel-reported uid of each peer was checked in `check_peer`. The socket was bound in a private 0700 directory next to its path, set to 0600 and hard-linked into place, with a sweep of the private directories of crashed runs. A 2-second tick bound the socket again when its file vanished. The first layer alone decides who may connect. The other two were about 200 lines of code and tests with their own cleanup, identity and locking rules.

The rebind served one case: a predecessor from the Tauri 0.16 build that unlinks the path after its successor bound it. A predecessor built from the GPUI code removes only the file it bound.

## Decision

`check_peer` is the protection of the control socket. The server removes a leftover file at its path (the single instance guard has decided that this process is the primary), binds directly at the path and sets mode 0600 as a courtesy. Stopping the server removes the file it bound.

The server keeps `SocketId`, the device and inode of the file it bound, and removes the path at stop only while it is still that file. An update restarts the app while the predecessor quits late, and a plain remove would delete the successor's socket.

Removed: the private directory and its hard link, the sweep, the process check, the recheck tick and the rebind.

## Consequences

- A control socket file that something deletes while the app runs stays gone until the app restarts or the control channel setting is switched off and on. This includes the one update from 0.16 to the first GPUI build when the 0.16 process unlinks the path late.
- Between the bind and the chmod the file has the mode of the umask. `check_peer` refuses other users in that window.
- `torchsnap-platform` decides whether a control socket path is short enough by the path of the socket alone, with no room for a private directory. The control socket moves to the short directory for a user name over 41 bytes, the endpoint for one over 33 bytes.
