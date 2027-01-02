# 142. Let a gadget read a file of any length in parts

Date: 2026-12-07

## Status

Accepted

## Context

The manifest of a gadget can name files on the user's computer that the
gadget may read (ADR 39). With `read`, the gadget gets the whole content of
such a file at once. The host, the part of Torchsnap that runs the gadgets,
refuses this for a file of more than 16 MiB (ADR 113).

Some files are larger, and not every gadget needs the whole content at once.
The dictionary gadget, for example, imports a word list that the user picks
(ADR 140) piece by piece.

## Decision

**A gadget can open a file and read it in parts.** `open-read` returns a
file reader, and its `read-at` returns the bytes from a given position on.
One such read returns at most 16 MiB, the same as `read`. The file itself
may have any length.

**Opening a file has the same checks as reading it whole.** The host follows
the symbolic links in the path and checks that the manifest allows the file
it ends up at. It must be a regular file, so a folder or a device is
refused. The host doesn't follow links any more when it then opens the file.
So nobody can put a link in place between the check and the opening.

**The reader stays with the file it has opened.** When another program saves
a new version under the same name by replacing the file, the gadget goes on
reading the old one. So it never gets one half of each.

**A gadget can have at most 8 readers open.** When it tries to open a ninth,
the call fails. A reader is closed when the gadget drops it or ends.

## Consequences

- A program can also write into the opened file instead of replacing it. The
  gadget then reads the new bytes, while the length and the modification
  time that the reader gives stay those from the opening.
- The 8 readers include files that the user picked for the gadget in a file
  dialog, as the gadget gets those as readers too (ADR 140).
