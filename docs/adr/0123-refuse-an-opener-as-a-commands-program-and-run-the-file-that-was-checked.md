# 123. Refuse an opener as a command's program and run the file that was checked

Date: 2026-11-21

## Status

Accepted

Amends [40. WASM plugin command API](0040-wasm-plugin-command-api.md) (opener-class binaries in command rules)

## Context

ADR 40 lets a `[[permissions.command]]` rule name an opener such as `open`,
`xdg-open` or `start`. An opener hands its argument to the application
registered for it, so a rule that grants one lets the gadget open any file or
URL with any application, past `[permissions.opener]`.

A rule names its program by a bare name, which the host looks up on the fixed
`PATH` at each call ([113. Look up a bare command binary on the fixed PATH at
each spawn](0113-look-up-a-bare-command-binary-on-the-fixed-path-at-each-spawn.md)),
or by an absolute path. Either can be a symbolic link, so the name in the rule
does not say which file runs. The command capability checks a call when the
gadget starts it and spawns the child later, when the request runs.

Measured on macOS 27.0.1 (2026-11-20): a hard link of `/usr/bin/open` into a
user directory fails with "Operation not permitted". A byte-for-byte copy of
it is killed when it starts, with the termination reason "Launch Constraint
Violation". A copy re-signed ad hoc (`codesign -f -s -`) runs as `open`.

## Decision

A manifest whose command rule names an opener (`open`, `xdg-open` or `start`,
compared without case, bare or as the last component of a path) is refused.

When a gadget starts a command, the host resolves the rule's program to a
file, following every link, and refuses the call when that file's name is an
opener's. The child runs that resolved file; on Unix it gets the name the
rule gives as its argv[0]. A program that does not resolve fails the call when
the request runs, even if a program of that name has appeared in between: a
bare name the fixed `PATH` does not hold fails as a spawn that found no
program, and a path fails with the error the system gave when it was resolved.

The host does not look for openers by inode, content or code signature. A copy
of an opener re-signed ad hoc and a script that runs `/usr/bin/open` pass the
check under another name; the install review shows the program the rule
names.

## Consequences

- A link changed between the check and the spawn does not change the program
  that runs. The resolved file, or a directory on its path, replaced in that
  window still can, since macOS starts a program only by its path.
- A `#!` script started through a symbolic link gets its resolved path as
  `$0`, since the kernel hands the interpreter the path it executed.
- A bare name whose only matches on the fixed `PATH` lack an execute bit fails
  with "No such file or directory" instead of "Permission denied".
