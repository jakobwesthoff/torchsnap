# 47. Refuse openers and resolve a command's program at each call

Date: 2026-04-27

## Status

Accepted

## Context

A rule in a gadget's manifest names the program that the gadget may start
(ADR 44). It does so with an absolute path, such as `/usr/bin/git`, or with
a bare name, such as `git`. Neither says for sure which file runs, as a path
can be a symbolic link and a name has to be looked up. Two questions follow
from that.

The first is about openers. These are programs such as `open` on macOS and
`xdg-open` on Linux, which hand a file or a URL to the application
registered for it. A gadget that may run one can open anything with any
application. There is a permission of its own for opening (ADR 42), and a
command rule must not lead around it, not even through a link with another
name.

The second is when to look up a bare name. On a Mac, the folder in which
Homebrew installs programs belongs to the user. Any process of the user can
put a program there, under a name that a rule grants.

## Decision

**Openers are refused.** A manifest whose rule names one does not load,
whether by its bare name or by a path. `OPENER_BINARIES` in
`gadgets/gadget-manifest/` lists them. A program with many uses that can
also open things, such as `osascript`, stays allowed.

**The host looks the program up at each call.** The host is the part of
Torchsnap that runs the gadgets. For a bare name, it takes the first program
of that name in the folders of the fixed `PATH` (ADR 46). Then it follows
all links to the file itself. If that file has the name of an opener, the
host refuses the call. Otherwise it starts exactly this file, so a link that
is changed after the check changes nothing.

**It does not look the name up once when the gadget loads.** That would not
stop a program that was placed there before. And a process that can write
into that folder already runs code as the user. So a bare name stands for
whatever program has that name at the moment of the call. The install review
shows the name and not the file.

**A relative path is refused.** The system would look for `bin/tool` in the
working directory, which the gadget may choose. So the gadget would choose
the program.

## Consequences

- An author who needs one specific program names it by its absolute path.
  The same goes for a program outside the fixed `PATH`.
- The host recognizes an opener only by its name. A copy under another name
  passes, and so does a script that calls `open`. macOS itself stops a plain
  copy of `/usr/bin/open` when it starts, but not a copy that was signed
  again. On Linux nothing stops a copy.
- When the file itself, or a folder on its path, is replaced between the
  check and the start, the new file runs. macOS starts a program only by its
  path, so the host can't close this gap.
- A script that is started through a link gets its resolved path as `$0`,
  not the name from the rule.
