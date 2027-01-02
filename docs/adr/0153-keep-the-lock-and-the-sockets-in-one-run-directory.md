# 153. Keep the lock and the sockets in one run directory

Date: 2026-12-10

## Status

Accepted

## Context

A running Torchsnap has three files that other processes look for: the lock
that makes it the one instance, the socket through which a second start
reaches it (ADR 152), and the socket of the control channel (ADR 74).

Every start has to find them at the same place, or it would take itself for
the first. The place must also last. macOS, for example, removes files older
than three days from the user's temporary directory. And it must be short:
the system accepts a path of at most 103 bytes for a socket on macOS, and of
107 bytes on Linux.

## Decision

The lock and both sockets lie together in one directory, the run directory:

- On Linux it is `app.torchsnap` in the directory that `XDG_RUNTIME_DIR`
  names, the place for files that belong to a running session. When the
  variable is not set, it is `run` in Torchsnap's data directory,
  `~/.local/share/app.torchsnap`.
- On macOS it is `run` in Torchsnap's data directory,
  `~/Library/Application Support/app.torchsnap`.
- With `TORCHSNAP_PROFILE_DIR`, which gives a test instance directories of
  its own (ADR 75), it is `run` in that profile. A relative or empty path
  stops the start.

Torchsnap creates the run directory so that only the user can open it.

**There is no second place.** When a socket path is too long, Torchsnap does
not start. It names the path and the limit on stderr. It does not go to the
temporary directory or to `/tmp` instead. Other users can write to `/tmp`,
so Torchsnap would have to check who owns a directory it finds there.

## Consequences

- On macOS, a user name of more than 36 bytes makes the path too long, and
  Torchsnap does not start.
- Two apps can run side by side when they see different run directories:
  when a second start has no `XDG_RUNTIME_DIR` and the running app had one,
  or when the directory was deleted while the app runs, as at a logout that
  the app survives.
- A profile for a test needs a short path.
