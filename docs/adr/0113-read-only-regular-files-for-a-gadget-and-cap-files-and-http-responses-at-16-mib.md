# 113. Read only regular files for a gadget and cap files and HTTP responses at 16 MiB

Date: 2026-11-20

## Status

Accepted

## Context

A gadget can't read files or reach the network by itself. It asks the host,
the part of Torchsnap that runs the gadgets, and the host checks whether the
gadget's manifest allows the file or the address (ADR 39, ADR 42). Then the
host reads the content and hands it over.

The permission says nothing about the content. An allowed file can be many
gigabytes long, and so can the answer of a server. The host would load all
of it into memory. An allowed path may also lead to something that is no
ordinary file, such as a named pipe. Opening a pipe waits until another
program writes to it, and the call of the gadget would hang for as long.

## Decision

**A gadget gets at most 16 MiB at once.** The host refuses to read a longer
file whole, and a request with a longer answer fails. For a request the
gadget can ask for a lower limit, but not for a higher one. A file of any
length can be read in parts (ADR 142).

**The host reads only regular files.** It refuses a folder, a pipe or a
device. It checks this before it opens the path, as opening a pipe would
already wake a program that waits at its other end. It checks again on the
opened file, in case somebody has replaced it in between. Opening does not
wait either, so a pipe can't hold up the call.

**A view's call does not wait for a download.** A file in iCloud can be
listed on the Mac while its content is not there yet, and reading it starts
the download. The launcher waits for the call of a view, so the host refuses
such a file there. Any other call reads it and waits until it has arrived.

**When the host opens the file, it follows no symbolic link.** A gadget may
well name a path with links in it. The host first follows them and checks
the file it ends up at against the manifest. A link that is there when the
file is then opened was put there after the check. It could lead to a file
the gadget may not read.

## Consequences

- On a Linux system without the function `openat2`, the host notices a
  swapped link only at the end of the path, not in the folders above it.
- New code in the host that opens a file for a gadget has to use the
  functions in `crates/torchsnap-base/src/fs_read.rs`, which hold these
  checks.
- The limits are in `gadgets/gadget-ui/src/limits.rs`. The fakes of the
  gadget SDK, which the tests of a gadget use, have the same values.
