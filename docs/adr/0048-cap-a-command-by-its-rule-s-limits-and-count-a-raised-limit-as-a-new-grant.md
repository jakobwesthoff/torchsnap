# 48. Cap a command by its rule's limits and count a raised limit as a new grant

Date: 2026-04-27

## Status

Accepted

## Context

A gadget can start a program when a rule in its manifest grants the program
and its arguments (ADR 44). The program can still run without end, or write
more output than fits into memory. The host, the part of Torchsnap that runs
the gadgets, collects this output and hands it to the gadget.

A gadget says with each call how long the program may run and how much
output it wants. That alone does not bind the gadget, as it chooses both
values itself. The user should also see before the install how far a grant
goes.

## Decision

A rule can limit each command that it grants, and the host has limits of its
own above that. The smallest one counts.

| | When the gadget asks for nothing | Host's limit |
|---|---|---|
| Time | 10 seconds | 30 minutes |
| Output, for each of the two streams | 4 MiB | 64 MiB |

Input has no limit of the host's own, only the one that a rule sets.

The host allows as much as 30 minutes because a command doesn't hold up the
gadget (ADR 108). So a gadget can start a long build or an upgrade. Turning
the gadget off ends the command.

**Time and output are cut, input is refused.** A gadget that asks for more
time than its rule allows gets the rule's time. An input that is longer than
the rule allows can't be cut in the same way, as the program would then read
something else than the gadget sent. So the host refuses the call.

**A command ends with everything it started.** When the time is up or the
gadget is turned off, the host asks the program to end, and a quarter of a
second later it kills it. This goes to the whole process group, which holds
the program and what it started. When a program ends by itself, the host
kills what is left of the group.

The host ends a command in the same way when it writes more than its limit.
The call then fails, and the gadget gets what was read so far.

A process can leave the group and keep the output open. The host doesn't
wait for it longer than about half a second. The gadget then gets the result
of the program, with a mark that the output may be incomplete.

**The install review shows the limits.** They stand in a line below the
program, such as "limited to 1 minute and 1 MiB of output per stream". The
line names only what is tighter than the host's own limit. The gadget's card
in the settings shows the same.

**A raised limit is a new grant.** When an update raises a limit of a rule,
the review lists the program as added, even when another limit is lowered.
Lowering a limit changes nothing in the review. A rule whose program,
arguments, folder or variables change counts as a new one, and the old one
is listed as removed.

## Consequences

- The review of an update does not name the old value of a raised limit.
- A rule without a limit for the input allows more than any rule with one.
  So removing this limit is a new grant too.
- A process that leaves the group can run on after the command has ended.
