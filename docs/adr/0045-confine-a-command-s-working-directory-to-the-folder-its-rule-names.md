# 45. Confine a command's working directory to the folder its rule names

Date: 2026-04-27

## Status

Accepted

## Context

A gadget can start a program when a rule in its manifest grants the program
and its arguments (ADR 44). Every program runs in a folder, its working
directory. Many programs look there for a configuration file, and in the
folders above it too.

That makes the working directory as important as the arguments. A gadget
that chooses it freely, or that has put files there before, can make the
program load a configuration. Such a file can name further code to run, and
the rule that the user saw says nothing about it.

## Decision

A call may choose a working directory only at or below the folder that the
rule names as its `cwd`. The user sees this folder in the install review.

```toml
[[permissions.command]]
binary = "git"
argv = [{ kind = "literal", value = "log" }]
cwd = "${home}/projects"
```

- When the call names a folder, it must lie in the rule's folder.
- When it names none, the program runs in the rule's folder. The host, the
  part of Torchsnap that runs the gadgets, creates it if it is missing.

When the rule has no `cwd`, a call can't name a folder. The host then makes
an empty one for this call alone and removes it afterwards. So nothing that
an earlier call left behind is there.

These empty folders lie where no other user can write. On macOS that is the
temporary directory of the user. On Linux the temporary directory is shared
by all users, so the host takes its run directory there (ADR 153).

**The program runs where the check looked.** The host follows all symbolic
links in the path, checks the result and starts the program in exactly that
folder. It refuses a path with `..`. Read as text, `link/..` is the folder
that holds the link, but the system goes to the parent of the folder that
the link points to.

**Folders that a gadget can write to are refused.** These are Torchsnap's
own folders and the gadget's package (ADR 49). A folder that contains one
of them is refused as well, as some programs also look for configuration
below the folder they start in.

## Consequences

- The home folder can't be a working directory, as Torchsnap's own folders
  lie in it. The same holds for `/`. A rule may still name one of them, but
  then each call has to name a folder below it that holds none of
  Torchsnap's folders.
- Between the check and the start of the program, another process could
  replace a folder in the path by a link. To close this gap, the host would
  have to open the folder and hand the open folder to the program. It does
  not do that.
