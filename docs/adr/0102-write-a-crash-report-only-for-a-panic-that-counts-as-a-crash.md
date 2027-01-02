# 102. Write a crash report only for a panic that counts as a crash

Date: 2026-11-18

## Status

Accepted

## Context

A panic is Rust's way to stop when the code meets something it did not
expect. Many panics don't end Torchsnap. Code that runs foreign or risky
work catches them, writes a record and goes on. An example is the code that
tells a gadget about a changed setting. Other panics end the whole program.

After such an end, the user should find a report that can go into a bug
report. This is the file `crash.log` in the log directory (ADR 148). It holds
the last crash only. If a caught panic were written there too, it would say
"Torchsnap crashed" when nothing crashed. It would also replace the report
of a real crash.

The report is written in Rust's panic hook, a function that runs at the
moment of the panic. At that moment nobody can tell yet whether some code
further up will catch it.

## Decision

**Only a panic that counts as a crash is written to `crash.log`.** Code that
catches panics says so beforehand, by running its work inside
`torchsnap_base::panics::recovering`. The hook sees that and writes no
report. It does the same on the threads of Torchsnap's async runtime, tokio,
which catches the panics of the work it runs, and on those that decode
images. It knows these threads by their name. Every other panic counts as a
crash, also one on the main thread. This includes a panic on a plain thread,
such as the one that checks an archive before an install. It ends only that
thread, and Torchsnap goes on.

**A second panic while the first is still being cleaned up is a crash.**
Rust ends the process in this case, even if some code wanted to catch the
first one.

**Every panic is also a log record.** It is an error with the stack
(ADR 101), so a caught panic can be found in the log file. The setting for
the log file (ADR 98) applies to this record but not to the crash report,
which is written even with `off`.

**The report lists up to three panics that came before.** A caught panic is
often the cause of the crash that follows.

**The developer console tells about a crash once.** The next console window
after it shows an error with the time and the path of the report. While the
console is off, the note waits. A file `crash.seen` beside the report
remembers that it was shown.

## Consequences

- New code that catches panics runs the work inside `recovering`. Without
  it, a caught panic is reported as a crash.
- A panic on a thread of the runtime can end the process after all, for
  example in a function that C code calls. The hook can't see that, so there
  is no report. The log file has the record.
- Torchsnap resolves the stack for the report on the thread that crashed. It
  takes time, but that thread ends there anyway.
