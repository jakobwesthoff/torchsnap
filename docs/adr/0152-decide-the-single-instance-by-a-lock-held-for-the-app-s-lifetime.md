# 152. Decide the single instance by a lock held for the app's lifetime

Date: 2026-12-10

## Status

Accepted

## Context

Torchsnap runs once per user. A second running app would start every gadget
a second time and write to the same data. Yet the user can start it again at
any time, for example from a terminal or by opening a gadget archive with
it. Such a second start has to hand over what it was asked to do to the
running app, and then end.

The running app listens on a Unix socket for this. But the socket is a poor
sign of whether an app is running. Its file stays behind when a process
dies, and an app that is just starting or hangs does not answer. Whoever
judges by the answer has to guess how long to wait, and after a wrong guess
two apps run.

## Decision

The process that holds the lock on the file `instance.lock` is the one
instance. It takes the lock before the app itself starts up, and keeps it
until it ends. When the process dies, the kernel frees the lock, so a crash
leaves nothing behind that could block the next start.

**A start that gets the lock** is the instance. A socket file that it finds
is a leftover, as only the holder of the lock may create one. It removes the
file, creates its own socket and serves it.

**A start that does not get the lock** connects to the running app, hands
over its arguments and its working directory, and ends with exit code 0. The
running app may not listen yet, so the start tries again for up to five
seconds. When it can't hand the launch over, it says why on stderr and ends
with exit code 1. What the running app does with the arguments is ADR 154.

**Both sides talk only to the same user.** The kernel tells each side which
user the other process belongs to. The running app closes the connection of
another user before it reads anything. A start that reaches another user's
app sends nothing and reports it, as its arguments and its working directory
are not for others to read.

**When the app quits,** it removes its socket first and frees the lock after
that. In the other order, it could delete the socket of the next instance.

macOS and Linux share this code, `unix/single_instance.rs` in
`crates/torchsnap-platform/src/`. Only the call that asks the kernel for the
user differs.

## Consequences

- A second start never takes over from an app that hangs. It ends with exit
  code 1, and the user has to end the hanging app.
- The start checks the lock before the log is set up. So a refused start
  reports only on stderr, and someone who did not start Torchsnap from a
  terminal does not see why nothing happened.
