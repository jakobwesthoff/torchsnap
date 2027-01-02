# 44. Run a command only when a manifest rule grants its program and arguments

Date: 2026-04-27

## Status

Accepted

## Context

Many useful gadgets wrap a program of the command line, such as git or a
package manager. The code of a gadget can't start a program by itself. It
needs the host for that, the part of Torchsnap that runs the gadgets
(ADR 39).

A started program is not bound by the gadget's sandbox. It runs with the
rights of the user and can do what the user can. Other launchers give their
extensions this access without limits, and rely on a central store that
reviews each extension. Torchsnap has no such store, and its users install
gadgets from anywhere. So the gadget itself has to declare what it runs, and
the user has to see it.

## Decision

A gadget starts a program only through the interface `command`, and only
when a rule in its manifest grants the program and the arguments. Without a
rule, nothing runs. A rule looks like this:

```toml
[[permissions.command]]
binary = "git"
argv = [
    { kind = "literal", value = "log" },
    { kind = "regex", pattern = "-n[0-9]+" },
]
```

It names the program and gives a constraint for each argument. This one
allows `git log -n5` and refuses `git push`. Other kinds of constraint
allow, for example, one of several texts or a path below a given folder.
`any-string` allows any text, so that an author has to say openly when an
argument is free. The docs site describes all kinds under [the
manifest](https://docs.torchsnap.app/development/manifest/).

**What the review shows is binding.** The user sees each rule before the
gadget is installed (ADR 36), and the gadget can do no more than it shows.
A grant that reads as "may run `git log`" must not mean more. The rules
therefore hold against a malicious author as well, and not only against a
mistake. They also protect a gadget that takes arguments from a web
response, as the response can't choose others than the rule allows.

**A constraint bounds the call, not the program.** What git does with its
arguments is up to git. It can read a configuration file that names a
further program to start. So Torchsnap also bounds what a program finds
around it: its working directory (ADR 45), its environment (ADR 46) and
the files that a gadget has written (ADR 49).

**One rule for each call.** When two rules of a manifest could accept the
same call, the manifest does not load. Otherwise the order of the rules
would decide which one counts.

**The checked path is the path the program gets.** For an argument that must
lie below a folder, the host follows all symbolic links first and then
compares. The program receives the resolved path. The file may not exist
yet.

**No shell.** The arguments go to the program as they are, so no shell can
read a command into them. The gadget gets the output when the program has
ended. It can't talk to a running program.

The install review describes all programs in the same way and does not
single out dangerous ones. It says once that each program runs outside the
gadget's sandbox with the user's rights, and it marks a rule that allows any
arguments.

## Consequences

- An author has to write the rules narrowly. When two patterns can't be
  compared, the manifest check assumes that they overlap.
- When a rule lets an interpreter run a script, the rule bounds the path of
  the script and not what the script does.
- No sandbox of the operating system confines the program.
