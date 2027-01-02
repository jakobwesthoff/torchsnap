# 49. Keep files that a gadget can write out of reach of the commands it starts

Date: 2026-04-27

## Status

Accepted

## Context

A gadget can start a program when a rule in its manifest grants the program
and its arguments (ADR 44). Many programs read configuration files, and some
of these files can name further code to run. The user sees the rule before
the gadget is installed, but not such a file.

Gadgets can write files, or decide what is in them. Each gadget has a folder
for its data. The icons that it hands over land in Torchsnap's cache, and
its log records in the log file. So a gadget could write a configuration
file first and then have a program read it.

## Decision

Nothing that a gadget can write may reach a program as configuration. This
holds for every program. A list of programs known to read configuration
would always miss some.

Two places count as written by a gadget:

- **Torchsnap's own folders**, which hold its data, settings, cache and log.
  `AppDirs::own_dirs` in `torchsnap-base` lists them.
- **The gadget's own package**, the files that it was installed with.

The host, the part of Torchsnap that runs the gadgets, keeps these places
out of everything that leads a program to files: the working directory
(ADR 45), the paths in environment variables (ADR 46) and the paths in
arguments. There is one exception. An argument may name a file of the
gadget's package, as an interpreter needs the script that it is to run. The
user sees such an argument in the install review.

The host checks this twice:

- **Before a call.** Folders and fixed paths in a rule must not lie in one
  of these places. Otherwise the gadget can't be installed, and one that is
  already installed does not load.
- **At each call.** The working directory must neither lie in one of these
  places nor contain one. The same holds for a path that the call chooses
  below a folder of the rule. Programs also look for configuration below the
  folder that they are given.

The host follows symbolic links before it compares. When it can't tell where
a path leads, it refuses the call. A fixed path is checked only before a
call, so for such a path it refuses the gadget.

## Consequences

- The home folder contains Torchsnap's own folders. So it can't be a working
  directory, and a call can't choose it as a path.
- A new folder of Torchsnap's own has to be added to `AppDirs::own_dirs`.
  All checks then cover it.
- The comparison ignores upper and lower case. On a file system that tells
  them apart, the host can refuse a path that is in fact allowed.
- An argument that is only checked by a pattern can still name a file in
  these places. Only the install review shows that.
- A program whose arguments let it write files can leave a configuration for
  the next call.
- A program still reads the configuration that the user keeps in their own
  folders.
