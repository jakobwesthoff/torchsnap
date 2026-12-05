# 107. Watch operations for the log file while the console is off

Date: 2026-11-17

## Status

Accepted

Amends [84. Collect flat log records only while the dev console is enabled](0084-collect-flat-log-records-only-while-the-dev-console-is-enabled.md)

Amends [101. Keep host records, cap and escape every line of the log file](0101-keep-host-records-cap-and-escape-every-line-of-the-log-file.md)

## Context

ADR 84 gives an operation that has been open for 5 s one Warn record
saying it is still running, and only while records are collected. With
the console off, which is the default, an operation is inert and the
watchdog tracks none. A gadget call that never returns therefore leaves
nothing in the log file of a release build (ADR 91, 101), although that
file exists for such cases.

## Decision

- While a file mirror is set, every operation that starts with the
  console off is watched, within the existing bound of 256 open
  operations. The watchdog ticks while the console collects or a file
  mirror is set, and the stuck warning goes to the file through the
  host mirror of ADR 101. The operation stays inert otherwise: it takes
  no console id. For a failure that the log file takes, it keeps up to
  16 fields (a hidden field's value is never read) and its start time, so
  the file line shows what the console would (ADR 101).
- A watched operation stops being watched before its end line is
  written, so the file never shows "still running" after the end.
- Switching the console off keeps all watched operations when a file
  mirror is set, and drops them as before when none is. A warning about
  an operation the console holds no records for names no operation id.
- Without a file mirror and with the console off, nothing is tracked.

Amendment to ADR 84: its sentence "While records are collected, an
operation that has been open for 5 s gets one Warn record" now also
holds with the console off when a file mirror is set, for the log file.

Amendment to ADR 101: its remark that a hung gadget call with the console
off leaves no trace no longer holds.

## Consequences

- A hung gadget call with the console off leaves one line in
  `torchsnap.log` after 5 s.
- An operation with the console off costs, when a file mirror is set,
  one lock of the operation table and a small allocation of its target
  and gadget id.
