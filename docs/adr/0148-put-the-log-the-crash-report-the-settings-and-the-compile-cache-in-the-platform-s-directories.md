# 148. Put the log, the crash report, the settings and the compile cache in the platform's directories

Date: 2026-12-10

## Status

Accepted

## Context

Each system has its own places for the files of a program. macOS keeps them
below `~/Library`. On Linux the XDG specification names a folder each for
settings, for data, for caches and for state such as logs.

Torchsnap has files of each kind. The settings are in `settings.json`. The
data is above all that of the gadgets, such as their databases. There is a
log file, and after a crash a report, `crash.log`. For each gadget there is
also compiled code: a gadget ships as WebAssembly, which Torchsnap
translates into machine code and keeps, so that the gadget starts faster the
next time.

## Decision

Each file goes where the system wants files of its kind. On Linux the folder
below each XDG directory is `app.torchsnap`, the name that macOS uses as
well.

- **Settings:** `~/Library/Application Support/app.torchsnap` on macOS and
  `~/.config/app.torchsnap` on Linux.
- **Data:** the folder of the settings on macOS, and
  `~/.local/share/app.torchsnap` on Linux.
- **Log and crash report:** `~/Library/Logs/Torchsnap` on macOS and
  `~/.local/state/app.torchsnap` on Linux.
- **Compiled gadgets:** `~/Library/Caches/app.torchsnap` on macOS and
  `~/.cache/app.torchsnap` on Linux.

The Linux paths are the defaults. A user can move the XDG directories.

The compiled code is in the cache folder because Torchsnap can make it again
from the gadget at any time. It has a folder for each gadget. When the
gadget is uninstalled, its compiled code goes with its data.

A throw-away profile, which tests use in place of the user's files, has the
same kinds of folders below the directory in `TORCHSNAP_PROFILE_DIR`.

**No code moves files from an old place to a new one.** The changelog names
the old files that a user may delete.

## Consequences

- `AppDirs` in `torchsnap-base` knows these directories. Code that needs one
  takes it from there. The only exception is the run directory with the lock
  and the sockets (ADR 153). Its code is in `torchsnap-platform`, which
  can't use `torchsnap-base` (ADR 77), so `unix/single_instance.rs` works
  out the data directory and the profile itself. Whoever changes one of the
  two changes both places.
- On macOS, releases up to 0.18.0-beta.1 kept the crash report in the folder
  of the settings, and the compiled code with the data of each gadget. What
  they wrote there stays until the user deletes it.
- A system without a folder for state, such as Windows, makes the start
  fail. Windows is not supported.
