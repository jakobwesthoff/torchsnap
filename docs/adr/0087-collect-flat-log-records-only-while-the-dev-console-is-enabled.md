# 87. Collect flat log records only while the dev console is enabled

Date: 2026-11-15

## Status

Accepted

## Context

Torchsnap has a developer console, a window that shows what the program and
its gadgets are doing. Each row is a log record: one thing that happened,
and when. The console is part of every build, so it had to be decided when
Torchsnap collects records for it.

It also had to be decided what a record is. Much of what the console reports
takes time, such as a call into a gadget. A log can describe such work as a
span, with one entry for its start, one for its end and further spans
inside. If a span has only a name and a duration, it says how long a call
took, but not what the call returned or why it failed.

## Decision

**The console is off by default, and while it is off nothing is kept in
memory for it.** The user turns it on with the setting
`dev_console.enabled`, on the Developer page of the settings window. Only
then does the collector, the part that takes in all records, set up its
buffer. Turning the setting off closes the window and frees the buffer. The
ways to open the console, such as its entry in the launcher, are offered
only while it is on.

**Records are flat: each can be read on its own, without links to a
parent.** A record has a level, a message, typed fields such as a number or
a duration, and the gadget it is about, if there is one. It also says who
wrote it, the host (the part of Torchsnap that runs the gadgets) or the
gadget itself. The two are separate because the host writes records about a
gadget too, such as the one for a failed start.

**Work that takes time is one record, written when it ends.** The code calls
it an operation. Its record has the outcome, the duration and the durations
of its steps as fields. There is no record for the start. What is written
while an operation runs carries its number, so the console can show these
records together.

An operation that hangs never reaches its end. So the collector writes a
warning about an operation that has been running for 5 seconds.

**One buffer holds all levels, in the order the records arrive.** So what
happened around an error stays beside it until the buffer is full. It holds
at most 50,000 records and 64 MiB of text. Then the oldest record goes
first, whatever its level.

**The console reads directly from that buffer.** A reader is only a position
in it. Its first read gets what is already there and the next one continues
after it, so no record is lost between the two. There is no queue between
the writers and the reader, as a queue has a limit of its own where records
get lost. A reader that is too slow learns how many it missed.

**Code that runs gadgets writes through a handle, all other code of
Torchsnap through the `log` crate.** A gadget has an interface of its own
(ADR 89). The handle, `console::Log`, carries the gadget, so every record
written through it names that gadget. The app's logger passes the records of
the `log` crate to the same collector. Writing a record never waits for a
reader or the log file, so any thread may do it, the main thread too.

## Consequences

- What happened before the setting was turned on can't be read in the
  console. To see a problem at start, turn the setting on and start
  Torchsnap again. Release builds also write a log file, which does not
  depend on the console (ADR 98).
- Many debug records can push an old error out of the buffer.
- The record of an operation comes after the records of what happened inside
  it. Its duration tells when it began.
- New code in the gadget runtime must not use the `log` macros. The test
  `crates/torchsnap-gadget-host/tests/console_paths.rs` checks this and
  lists the exceptions.
