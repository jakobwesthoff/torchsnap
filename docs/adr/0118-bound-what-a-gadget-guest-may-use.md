# 118. Bound what a gadget guest may use

Date: 2026-11-20

## Status

Accepted

## Context

A gadget guest ran with no limit on time, memory or the data the host copies
out of it. A `filesystem` read took any path the allowlist passed, so a FIFO
blocked the calling thread, and an HTTP response had no size cap.

Under Winch at wasmtime 49.0.5 an epoch deadline stops a guest that loops,
and it cost nothing measurable. Wasm fuel costs a factor of 1.8 to 2.5 on
allocation-heavy guest code and does not count a bulk memory instruction by
the bytes it moves.

A gadget needs no permission to wait. `thread::sleep` in a guest is a WASI
clock subscription followed by a blocking `poll`, a host call that the epoch
deadline does not reach.

A failed call into a component poisons its store, so a call that a bound
stops ends the instance, which [112. Turn a gadget off when its component
crashes](0112-turn-a-gadget-off-when-its-component-crashes.md) turns off.

## Decision

All values are first values.

**Time.** The time bound is the epoch deadline only, not fuel. One thread
increments the engine's epoch every 50 ms while a guest call runs and sleeps
while none does. Before instantiating and before every export call, on
whichever thread makes it, the host sets the deadline. A call gets 2 seconds
for `search`, `execute`, `entries`, `shortcut-pressed`, `on-setting-changed`
and `disable`, and 10 seconds for `enable`, `run-task` and `handle-message`.
Instantiating a component also gets 10 seconds. A call that has had its limit
stops, and the gadget is turned off like one that crashed.

**Time in the host.** The limit counts the guest's own compute. An import
that waits does not charge its time to the limit, since the guest is not
computing: `http.fetch`, `command.run`, the WASI `poll` and `pollable.block`
calls, a `website-metadata` lookup and a SQL statement. Every other host
call, a copy of a large argument included, counts as guest compute. The
waiting time is charged to a ceiling of the limit plus 30 seconds, and a call
that reaches the ceiling stops. A request or command timeout the guest asks
for is lowered to what is left of the ceiling. The WASI `poll` and
`pollable.block` calls are replaced by versions that end at the ceiling.

**Commands.** Writing a command's stdin, waiting for it and draining its
stdout and stderr share the command's timeout. When the timeout passes, the
process group is killed and the pipe readers and the stdin writer are
abandoned, so a process that left the group and keeps the pipes open cannot
hold the call. A command that exits while another process still holds its
pipes open ends the call with a timeout 500 ms after the exit, and the group
is killed.

**SQL.** A gadget's SQL statement is interrupted at what is left of the
ceiling. A query collects at most 16 MiB of rows, and a statement cannot
build a value longer than 16 MiB. The host's own stores are not under these
limits.

**Memory.** All linear memories and tables of one store share 256 MiB. A
store may declare at most 128 instances, 16 memories and 16 tables.

**Lifted data.** wasmtime charges every string and list it copies out of the
guest to a hostcall fuel that starts afresh for each lift, that is for the
arguments of one host call and for the result of one export. The host sets it
to 48 MiB.

**Files.** `filesystem.read_file` reads regular files only. It checks the type
before opening, opens without blocking and, on Unix, without following a
symlink at the last component, checks the type of the handle again, and refuses a file over
16 MiB. On macOS and Linux it also compares the handle's own path with the
resolved path, which refuses a file whose directory was swapped for a symlink
after the path was resolved. A refusal reaches the guest as an `io` error that names no path.

**HTTP.** A response to a gadget request is capped at 16 MiB. The guest's
`max_body_size` can lower the cap and never raises it.

**Asset paths.** An icon path with a `..` segment is dropped with a warning.

A call that a bound stops reports which bound it hit: the time limit, the
ceiling or the memory limit.

## Consequences

The values are not measured against real gadgets. The lateness of the epoch
ticker on a resident app is not measured.

A disable or quit that meets a stuck call waits at most until that call's
ceiling: 32 seconds for a call with the 2 second limit and 40 seconds for one
with the 10 second limit. Two host calls are the exception, since this
decision does not shorten them to the ceiling: a blocking `website-metadata`
lookup and a write to a full stdout or stderr pipe.
