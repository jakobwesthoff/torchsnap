# 101. Attach the stack to an error's record and resolve it only when it is read

Date: 2026-11-18

## Status

Accepted

## Context

A log record says what went wrong. Whoever looks for the cause also wants to
know which code wrote it, and what called that code. This list of calls is
the stack.

Getting a stack has two steps of very different cost. Capturing it notes
only addresses, which takes some tens of microseconds. Resolving turns the
addresses into the names of functions and takes far longer. Rust's standard
library allows only one thread at a time to do either of them. A thread that
captures while another one resolves has to wait, and it may be the main
thread, which draws the windows.

## Decision

**The records of errors and warnings carry the stack of the code that wrote
them.** Only those that a gadget writes itself have none. The stack is
captured when the record is written and resolved only when somebody reads
it, never on the thread that logs or draws. In the developer console
(ADR 87) that is when the user expands or copies a record. For the log file
(ADR 98), the thread that writes the file does it.

While any thread resolves a stack, no other captures one. The record then
goes without it, so that the thread that logs does not have to wait. Records
below warnings have no stack.

**The log file leaves out some stacks that the console shows.** In the file,
a record about a gadget has no stack, as a gadget can cause such records as
often as it likes. A warning of a dependency has none either, as it doesn't
come from Torchsnap's own code.

**The number and the length of stacks are limited.** Without limits, one
error that repeats would cost time and fill the file:

- In a second, 20 errors and 5 warnings get a stack. The records of the part
  that runs the gadgets and those of the `log` crate are counted apart.
- In the file, a stack has at most 40 calls and 8 KiB, and a longer one is
  cut. It begins with the code that logged, as the calls of the logging
  itself are left out.
- In a minute, the file takes 960 KiB of stacks of errors and 320 KiB of
  stacks of warnings. They are counted apart, so that many warnings don't
  take the room that errors need.

A record over the limit of a second or a minute is still written, only
without its stack.

**The stack of a panic is captured also while another thread resolves one**,
and the limit for a second does not count it. In the file, the limit for a
minute holds for it too.

## Consequences

- A stack in a release build names functions but no files and lines, as the
  build has no debug information.
- An error without a stack in the file is no fault. It is about a gadget,
  another thread was resolving at that moment, or a limit was reached.
- In the file, the stack is the last thing on the line, after ` stack=`. A
  message can contain that text too, so a tool that reads the file splits at
  the last one.
