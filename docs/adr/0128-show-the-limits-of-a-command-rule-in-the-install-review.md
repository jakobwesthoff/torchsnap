# 128. Show the limits of a command rule in the install review

Date: 2026-11-23

## Status

Accepted

Amends [51. Install gadgets through a review queue with staged copies](0051-install-gadgets-through-a-review-queue-with-staged-copies.md)

## Context

ADR 51 leaves `timeout-ms-max`, `max-output-bytes` and `max-stdin-bytes` of
a command rule out of the install review because the host does not enforce
them. ADR 118 ("Commands") enforces all three: a call's timeout is cut to
`timeout-ms-max` and to 30 minutes, its output per stream to
`max-output-bytes` and to 64 MiB, and a stdin longer than `max-stdin-bytes`
is refused as `permission-denied`. `cwd` is already shown.

## Decision

The install review and the gadget cards of the Gadgets page show these
limits. A rule's limits are the values the host enforces: a bound above the
host's maximum reads as the maximum. They go into one line under the
program, after the folder and variable lines, for example "limited to 1
minute, 1 MiB of output per stream and 4 KiB of input". The line names
only a limit tighter than the host's own, so a rule without bounds of its
own gets no line. Stdin has no host maximum, so a `max-stdin-bytes` always
shows.

The gadget cards draw every line of a program as the review does (folder,
variables, limits).

In a replace review, a program that the installed version already had counts
like this:

- a raised limit is a new grant: the program is listed as added, and the
  installed rule is not listed as removed;
- a lowered or an equal limit changes nothing;
- one limit raised and another lowered is a new grant;
- a changed program, argument rule, folder or variable is listed as before,
  the new rule as added and the old as removed.

A rule with no `max-stdin-bytes` allows more than any rule that has one.
A replace that raises a limit does not name the old value.
