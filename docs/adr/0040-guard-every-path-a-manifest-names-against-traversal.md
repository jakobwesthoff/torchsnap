# 40. Guard every path a manifest names against traversal

Date: 2026-04-17

## Status

Accepted

## Context

A gadget comes as a `.torchsnap` archive, and the manifest in it names
further files of the gadget: its WebAssembly component, its icon and the SQL
files that set up its database. The host, the part of Torchsnap that runs
the gadgets, reads these files itself.

The sandbox of a gadget bounds what the gadget's own code can reach
(ADR 39). It doesn't help here, as the host reads before any code of the
gadget runs. A gadget from the internet could name a file such as
`../../.ssh/id_rsa`. The host must not follow such a path out of the gadget
and read a private file of the user.

## Decision

The host accepts only paths that stay inside the gadget. One function checks
them all, `validate_gadget_path` in `gadgets/gadget-manifest/`. It looks
only at the text of the path, as the files in an archive do not lie on the
disk. It refuses:

- an empty path and a path with a NUL byte;
- an absolute path, also one in the form of Windows such as `C:\...`, on
  every system;
- a backslash, on every system. Paths in a gadget are written with forward
  slashes, as in a zip file;
- a path whose `..` segments lead out of the gadget at any point, even when
  a later part leads back in.

A gadget in development is a folder instead of an archive, and there a
symbolic link could still lead out. So in a folder the host also follows the
links and refuses a file that lies outside.

The check of the text runs when the manifest is parsed. A manifest with a
bad path does not parse, so the gadget can't be installed and never loads.

The same check runs again each time the host reads a file of the gadget, in
case a fault in the host ever passes on a path that was not checked.

## Consequences

- A new manifest field that holds a path has to be added to the check in
  `validate_manifest_paths`.
- A gadget can also ask the host for files of its own package while it runs,
  and that goes through the same function (ADR 42). Its tests have to cover
  each rule.
