# 114. Keep Torchsnap's own files out of the filesystem permission

Date: 2026-12-30

## Status

Accepted

Amends [19. Bound a gadget by its component imports and manifest permissions, guard its paths and defer signing](0019-bound-a-gadget-by-its-component-imports-and-manifest-permissions-guard-its-paths-and-defer-signing.md)

## Context

A gadget names the files it wants to read as patterns in its manifest, under
`[permissions.filesystem]`. A wide pattern such as `${home}/**` also covers the
folders in which Torchsnap keeps its own files. They hold the settings, the log
and the data of every gadget, such as a clipboard history with what the user
copied. The install review shows the pattern as access to the user's files and
says nothing about the data of other gadgets.

The command capability already guards these folders. `AppDirs::own_dirs` lists
them, and a command rule may not use them as a working directory, below a
`path-under` root or in a fixed value (ADR 21).

## Decision

The filesystem permission doesn't reach Torchsnap's own directories, whatever
its patterns say. The host refuses such a path with `denied` when a gadget reads
it, opens it or asks for its metadata, and `exists` answers `false`. The check
runs on the resolved path, so a symlink doesn't lead around it. When the host
can't tell whether a path lies in one of the directories, it refuses the path.

Two parts of these directories belong to the gadget and stay readable when a
pattern covers them: its state directory (`${gadget-data}`) and its package
(`${gadget-archive}`).

A file the user picks in the file panel opens wherever it lies, because the
user's choice is the grant (ADR 58).

## Consequences

- A gadget with wide read access can't read what another gadget stored.
- A gadget that shows Torchsnap's log or settings has to ask the user for the
  file.
- A program the gadget may run can still read these files with the user's
  rights (ADR 21).
- The SDK's test harness keeps its files in memory and doesn't know these
  directories, so a gadget's test can read a path there that the app refuses.
- A pattern that names only Torchsnap's own files still loads and matches
  nothing the gadget may read.
