---
title: "Protect the control socket by the peer check alone and drop the private-directory bind, the leftover sweep and the rebind loop"
kind: refactor
component: backend
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, security]
---
# Protect the control socket by the peer check alone and drop the private-directory bind, the leftover sweep and the rebind loop

The control server lets only the user's own processes talk to it. It reaches that with three layers: the kernel-checked uid of every connecting peer, a socket file of mode 0600 that is created in a private directory and hard-linked into place so it is never reachable with a looser mode, and a 2-second loop that binds the socket again when its file vanishes. The first layer alone gives the protection. The other two add about 200 lines and their own cleanup and identity bookkeeping.

## Finding

`crates/torchsnap-control/src/lib.rs` (811 lines):

- `check_peer` (lines 325-340) refuses every connection whose effective uid is not the server's, "before anything is read from it" (`serve`, lines 255-260). Its doc says why it exists beside the file mode: "an inheritable ACL entry on a parent directory survives the chmod on macOS. The peer's uid is checked by the kernel, so it holds then too."
- `bind_restricted`, `bind_restricted_with`, `bind_and_move`, `private_dir` (lines 509-581): bind inside `.control-<pid>.tmp` (mode 0700), chmod the socket to 0600, read its device and inode, hard-link it to the final path (a link and not a rename, so an existing file is not replaced), remove the private directory.
- `sweep_stale_private_dirs` and `process_runs` (lines 583-640): remove the private directories of crashed runs, judged by name pattern, owner, file type and whether a process with that pid exists (`kill(pid, 0)`).
- `SocketId`, `remove_socket_if`, `bind_over`, `bind_over_with`, `rebind` (lines 66-160) and the tick arm of `serve` (lines 272-303): remember which file the server bound, remove only that one at stop, and every `RECHECK_INTERVAL` (2 s) look whether the path still exists and bind again when it does not, after preparing the directory again. The doc gives the case: "a predecessor that quits late can unlink the path after this process bound it".
- Tests: `takeover_tests.rs` has about 530 lines; one of them had a race with the rebind, fixed on 2026-11-30 by holding the rebind's tick in the mock host's `prepare_hook` while the test deletes the directory. Removing the rebind removes that test and its gate.

The socket lives in the app data directory (`<app data dir>/control.sock`), and on macOS the host prepares that directory through `single_instance::prepare_socket_dir`.

## Why it is worth less than it costs

Who may connect is decided by `check_peer` for every connection. The mode and the private-directory dance close a window in which another user could connect to a socket that `check_peer` would refuse anyway. They protect nothing the peer check leaves open, and the code itself says the peer check is the one that holds on macOS.

The rebind loop serves a predecessor that deletes the path after its successor bound it. A predecessor built from this code cannot do that: `remove_socket_if` removes only its own file. So the case is the one restart from a 0.16.x Tauri build to the first GPUI build, with the control channel on (a developer setting), or somebody deleting the file by hand. The price is a timer in every running server, a lock protocol between the tick and `stop` ("the lock is held from the check to the new entry, so a `stop` that comes meanwhile waits for the rebind"), and the takeover tests.

## Proposal

Bind the socket directly at its path, set mode 0600 as a courtesy, keep `check_peer` as the rule. Delete `bind_restricted*`, `bind_and_move`, `private_dir`, `sweep_stale_private_dirs`, `process_runs`. At start, remove a leftover socket file and bind (the single-instance guard has already decided this process is the primary). At stop, remove the file. Delete the recheck tick and `rebind`; keep `SocketId` only if the stop of a late predecessor must not remove a successor's file, which the single-instance order may already rule out.

What would be lost: after the one update from 0.16.x, a control socket that the old process unlinks late stays missing until the setting is toggled or the app restarts. A socket file deleted by hand stays deleted the same way. Between `bind` and `chmod` the file exists with the umask's mode; a peer of another user that connects in that window is refused by `check_peer`.

## Effort and risk

Small to medium, mostly removal. `lib.rs`, `takeover_tests.rs`, the control tests of the app that restart instances, `docs/control-api.md` if it describes the takeover. The open todo about the Linux socket location and authentication (`01KWH4J9BPTRAYF451YZD2145V-decide-the-control-sockets-linux-location-and-the-control-apis.md`) should be decided with this in mind: the peer check works on Linux as well.

## To assess

- Is there a reason for the 0600-from-the-first-moment rule beyond who may connect (for example a scanner or an audit rule)? If not, the peer check is the whole protection.
- Does the test harness depend on the rebind (instances started in quick succession on one profile)?
- Was the rebind added for a failure that was seen, and if so, which one?

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small to medium, mostly removal.
- Holds as written. The rebind serves only the one upgrade from 0.16.x with the control channel on; a predecessor built from this code removes only its own file.
- Gain beyond lines: it removes the rebind code and the test gate that the takeover race needed (the race itself was fixed in the test on 2026-11-30, since this todo waits with round 97). Decide 01KWH4J9BPTRAYF451YZD2145V (Linux socket) with the peer check as the rule.
