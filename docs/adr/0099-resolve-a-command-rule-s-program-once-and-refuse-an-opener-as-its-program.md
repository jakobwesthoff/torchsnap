# 99. Resolve a command rule's program once and refuse an opener as its program

Date: 2026-11-21

## Status

Accepted

Amends [40. WASM plugin command API](0040-wasm-plugin-command-api.md) (a bare binary name is looked up when a call starts; opener-class binaries in command rules)

Amends [66. Bind command grants to what the install review shows](0066-bind-command-grants-to-what-the-install-review-shows.md) (what the fixed `PATH` lets a same-user writer do)

## Context

A command rule names its binary as a bare name or an absolute path
(ADR 40). A call is matched against the rule by the exact string. For a
bare name the host searches the child's `PATH`, which ADR 66 fixes to
`/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin`. A
gadget cannot set `PATH`, and the host's own `PATH` is not passed on.

The search runs for every call. On a Mac with Homebrew, the Homebrew
prefix is writable by the user who installed it (on Apple silicon
`/opt/homebrew/bin`). A process running as that user can place a
program there under a granted name that the system directories do not
provide, such as `rg` or `jq`, and every later call of a gadget with
that grant runs it.

Resolving the name to an absolute path once, when the gadget loads,
would fix the path for the gadget's lifetime. It would not stop a
program placed there before the gadget loads, and a process that can
write into the Homebrew prefix already runs code as the user.

ADR 40 lets a `[[permissions.command]]` rule name an opener such as
`open`, `xdg-open` or `start`. An opener hands its argument to the
application registered for it, so a rule that grants one lets the gadget
open any file or URL with any application, past `[permissions.opener]`.
Either kind of program name can be a symbolic link, so the name in the
rule does not say which file runs. The command capability checks a call
when the gadget starts it and spawns the child later, when the request
runs.

Measured on macOS 27.0.1 (2026-11-20): a hard link of `/usr/bin/open`
into a user directory fails with "Operation not permitted". A
byte-for-byte copy of it is killed when it starts, with the termination
reason "Launch Constraint Violation". A copy re-signed ad hoc
(`codesign -f -s -`) runs as `open`.

## Decision

A manifest whose command rule names an opener (`open`, `xdg-open` or
`start`, compared without case, bare or as the last component of a path)
is refused.

When a gadget starts a command, the host resolves the rule's program to a
file, following every link: the rule's name itself when it is a path,
otherwise the first executable file of that name in a directory of the
fixed `PATH`, in the order `execvp` tries them. The host refuses the call
when that file's name is an opener's. The child runs that resolved file;
on Unix it gets the name the rule gives as its argv[0]. A program that
does not resolve fails the call when the request runs, even if a program
of that name has appeared in between: a bare name the fixed `PATH` does
not hold fails as a spawn that found no program, and a path fails with
the error the system gave when it was resolved.

The lookup of a bare name runs at every call. The host does not resolve
it at load, and it does not limit the lookup to directories the user
cannot write. This is a known limit of the command API: a grant of a bare
name trusts whatever program carries that name in the fixed `PATH` at the
moment of the call. A gadget author who needs one specific program names
it by its absolute path.

The host does not look for openers by inode, content or code signature. A
copy of an opener re-signed ad hoc and a script that runs `/usr/bin/open`
pass the check under another name; the install review shows the program
the rule names.

## Consequences

- Homebrew tools work from both Homebrew prefixes without absolute
  paths in the manifest, so one manifest covers Intel and Apple silicon
  Macs.
- The install review shows the name the rule grants, not the program a
  later call will run.
- A same-user process that writes into a directory of the fixed `PATH`
  can change what a granted bare name runs. The command API does not
  defend against it.
- A link changed between the check and the spawn does not change the
  program that runs. The resolved file, or a directory on its path,
  replaced in that window still can, since macOS starts a program only by
  its path.
- A `#!` script started through a symbolic link gets its resolved path as
  `$0`, since the kernel hands the interpreter the path it executed.
- A bare name whose only matches on the fixed `PATH` lack an execute bit
  fails with "No such file or directory" instead of "Permission denied".
