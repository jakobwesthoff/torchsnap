# 61. Write a gadget's stdout and stderr as its console records

Date: 2026-12-08

## Status

Accepted

Amends [37. Collect flat log records only while the dev console is enabled](0037-collect-flat-log-records-only-while-the-dev-console-is-enabled.md)

Amends [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

## Context

A gadget's WASI stdout and stderr were the host process's own. A `println!`
in a gadget reached the terminal the app was started from. In a bundled app
nobody reads that terminal, so the output was lost, and the console and the
log file never saw it (ADR 37). A write to a full stdout or stderr pipe also
blocked the guest past the call's ceiling (ADR 45).

## Decision

The runtime gives each instance two output streams of its own, one for stdout
and one for stderr. They split what the guest writes into lines and write
each line as a guest record of the gadget, the same way the `logging` import
does: the source is the gadget id, the origin is `Guest` and the operation is
the guest call that printed. A stdout line is a Debug record, a stderr line a
Warn record. A trailing `\r` is cut from a line, an empty line writes no
record and bytes that are not UTF-8 become replacement characters.

A stream never waits and the guest never sees an error from it. Per stream and
per guest call it looks at 64 KiB, writes at most 256 records and keeps at
most 1024 bytes of a line, marking a cut line with `…`. What exceeds that is
dropped and counted, and the end of the call writes one Warn record with the
counts. The unfinished line a stream holds is at most one line of 1024 bytes.
A line without a newline is written when the call ends, or when the instance
is dropped.

## Consequences

A gadget's `println!` shows in the developer console while the console is on,
in the log file when its level takes Debug, and no longer in the terminal.
`eprintln!` is a Warn record, so it also reaches the log file at its default
level and, in debug builds, the terminal through the stderr mirror of guest
records.

A write to stdout or stderr never blocks on the host's pipes. The call's
time limit of ADR 45 covers it like any other guest code.

A gadget that prints more than the caps loses the excess. The note says how
much. The caps are first values, not measured against real gadgets.

The streams hold a gadget's prints back until a newline, the end of the call
or the drop of the instance. A gadget that prints a progress line in a long
call and flushes it without a newline shows it when the call ends.
