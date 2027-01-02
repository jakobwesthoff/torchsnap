# 185. Keep Torchsnap's own files out of the filesystem permission

Date: 2026-12-30

## Status

Accepted

## Context

A gadget that reads the user's files names them in its manifest, as patterns
under `[permissions.filesystem]`. The pattern `${home}/**`, for example,
stands for everything in the home folder.

Such a wide pattern also covers the folders in which Torchsnap keeps its own
files: the settings, the log and the data of every gadget. Among that data
can be a clipboard history with everything the user has copied. The install
review shows the pattern as access to the user's files. It does not say that
the data of other gadgets is included.

The rules for the programs that a gadget starts already guard these folders.
A rule can't name one of them as a working directory, for example (ADR 49).

## Decision

The filesystem permission does not reach Torchsnap's own folders, whatever
its patterns say. The host, the part of Torchsnap that runs the gadgets,
refuses to read, open or describe a file there. When a gadget asks whether
such a file exists, the answer is no.

The host follows symbolic links before it checks, so a link doesn't lead
around the rule. When it can't tell whether a path lies in one of these
folders, it refuses the path.

Two places inside these folders belong to the gadget itself. It can read its
own data folder and its own package when a pattern covers them.

A file that the user picks in the file panel can lie anywhere, also in
Torchsnap's folders. There the user's choice is the grant (ADR 140).

## Consequences

- A gadget that shows Torchsnap's log or settings has to ask the user for
  the file.
- A program that the gadget may start can still read these files, as it runs
  with the user's rights (ADR 44).
- A pattern that names only Torchsnap's own files loads without an error,
  and the gadget can read nothing through it.
- The gadget SDK has a fake of the host for a gadget's own tests. It keeps
  its files in memory and doesn't know these folders. So a test can read a
  path there that the app refuses.
