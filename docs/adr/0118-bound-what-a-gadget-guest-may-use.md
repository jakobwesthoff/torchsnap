# 118. Bound what a gadget guest may use

Date: 2026-11-20

## Status

Accepted

Amended by [119. Run a gadget's calls on a lane and cut a call when the user
turns the gadget off](0119-run-a-gadgets-calls-on-a-lane-and-cut-a-call-when-the-user-turns-the-gadget-off.md)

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
for `search`, `entries` and `disable`, and 10 seconds for `enable`,
`describe`, `update`, `stats` and `handle-message`.
Instantiating a component also gets 10 seconds. A call that has had its limit
stops, and the gadget is turned off like one that crashed.

**Time in the host.** The limit counts the guest's own compute. The WASI
`poll` and `pollable.block` calls, and the `opener` calls `open-url`,
`open-path` and `reveal-path`, which wait for `/usr/bin/open` to exit, wait
without charging their time to the limit, since the guest is not computing.
Every other host call counts as
guest compute: a copy of a large argument, and a SQL statement, which runs on
the host's CPU for the guest. The waiting time is charged to a ceiling of the
limit plus 30 seconds, and a call that reaches the ceiling stops. The WASI
`poll` and `pollable.block` calls are replaced by versions that end at the
ceiling. An `opener` call waits for `/usr/bin/open` at most until the ceiling:
there the host kills `/usr/bin/open` and its process group, and the call stops.
Killing it does not take back a request it has already handed to
LaunchServices. A request, a command or a lookup a gadget starts runs outside the
call, over the `requests` imports, and costs the call nothing.

**Commands.** Writing a command's stdin, waiting for it and draining its
stdout and stderr share the command's timeout. When the timeout passes, the
process group gets a terminate signal and, after up to 250 ms, a kill signal,
and the pipe readers and the stdin writer are abandoned, so a process that
left the group and keeps the pipes open cannot hold the call. That kill
sequence adds up to 500 ms beyond the timeout. After the command exits, the
stdin write and the pipe drain each get 500 ms more, inside the timeout. A
command that exits while another process still holds its pipes open ends the
call with a timeout, since its output is incomplete. A command does not
outlive its call: the process group is killed whenever the call ends, so a
background process that stays in the command's process group ends with it.

**SQL.** A gadget's SQL statement is interrupted when the guest time the call
has left or the ceiling is used up, whichever comes first, and the statement
fails with an error that names the time limit. A query refuses a result that
would take more than 16 MiB in memory, counting each cell at the room of a
value plus the length of its text or blob, and refuses a row before copying
it. A statement has at most 256 columns. `SQLITE_LIMIT_LENGTH` is 16 MiB for
a gadget's statements, so a gadget can neither write nor read a single value
over 16 MiB: a value the host stored above that cannot be read back by the
gadget. A gadget's migrations run under the same limits with the time of the
longest call, 10 seconds, as their deadline, so a database with a table of
more than 256 columns no longer opens for the gadget. The database opens, and
the migrations run, when the gadget starts: on the thread that runs its
start, before the guest's `enable`, and not while the app loads its gadgets.
A gadget that is off opens no database, and a migration that reaches its
deadline fails the gadget's start. Each instance opens a connection of its
own and closes it when the instance ends. Time a statement spends waiting
for a lock or in `busy_timeout` counts as guest time. The host's own stores
are not under these limits.

**Memory.** All linear memories and tables of one store share 256 MiB. A
store may declare at most 128 instances, 16 memories and 16 tables.

**Lifted data.** wasmtime charges every string and list it copies out of the
guest to a hostcall fuel that starts afresh for each lift, that is for the
arguments of one host call and for the result of one export. The host sets it
to 48 MiB.

**Files.** `filesystem.read_file` reads regular files only. It checks the type
before opening, opens without blocking and, on Unix, without following a
symlink in any component (`O_NOFOLLOW_ANY` on macOS, `openat2` with
`RESOLVE_NO_SYMLINKS` on Linux, falling back to `O_NOFOLLOW` where `openat2`
is unavailable), checks the type of the handle again, and refuses a file over
16 MiB. A directory swapped for a symlink after the path was resolved is
refused. A refusal reaches the guest as an `io` error that names no path.

**HTTP.** A response to a gadget request is capped at 16 MiB. The guest's
`max_body_size` can lower the cap and never raises it.

**Asset paths.** An icon path with a `..` segment is dropped with a warning.

A call that a bound stops reports which bound it hit: the time limit, the
ceiling or the memory limit.

## Consequences

The values are not measured against real gadgets. The lateness of the epoch
ticker on a resident app is not measured.

A disable or quit that meets a stuck call cuts it, as [119. Run a gadget's
calls on a lane and cut a call when the user turns the gadget off](0119-run-a-gadgets-calls-on-a-lane-and-cut-a-call-when-the-user-turns-the-gadget-off.md)
says. A call blocked where no abort reaches it waits at most until its
ceiling: 32 seconds for a call with the 2 second limit and 40 seconds for one
with the 10 second limit. Two things this decision does not shorten to the
ceiling:

- a write to a full stdout or stderr pipe;
- one call of a built-in SQLite function (`instr`, `replace`, `like`, `glob`)
  over values up to 16 MiB, which is a single instruction of SQLite's virtual
  machine, so neither the progress handler nor an interrupt stops it, and it
  can hold the store's thread past the ceiling.

A result row of up to 256 values of 16 MiB each can be built inside SQLite
before the host sees the row and refuses it.
