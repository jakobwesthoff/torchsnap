# 109. Attach details and stacks to records

Date: 2026-11-17

## Status

Accepted

Amends [91. Write warn and error records to a log file in release builds](0091-write-warn-and-error-records-to-a-log-file-in-release-builds.md)

Amends [101. Keep host records, cap and escape every line of the log file](0101-keep-host-records-cap-and-escape-every-line-of-the-log-file.md)

## Context

An error record says what failed and not where it was written from. A
problem seen in the console (a `RefCell already borrowed` error on every
launcher open) could not be traced to code without a debugger.

## Decision

- A record carries a list of details: a name and a multi-line text. A
  detail's text is either ready or lazy; the stack of the code that wrote
  the record is a lazy detail named `stack`. At most 4 details per record,
  a name up to 32 bytes, a ready text up to 64 KiB.
- A stack is captured when the record is written and turned into text only
  when somebody reads it, and never on the thread that logs or draws.
  Capturing and resolving share one lock in std, so no capture is taken
  while any thread resolves, and none inside std's backtrace code. A
  resolution that starts between that check and the capture still makes the
  capturing thread wait for the lock until it ends.
- Error records capture always, warn records only while the console
  collects. A host record about a gadget captures only while the console
  collects. Info and below never capture. Each writer of records takes at
  most 20 error captures and 5 warn captures per second.
- The console marks a row that has details with a chip per detail after
  its fields, and names them in the row's label. The row's copy button and
  `c` copy the line followed by each detail, its text indented by four
  spaces. "Copy all" copies one line per record.
- The log file line of an error ends with ` stack=<frames>`, as the last
  field: the frames of the code that logged, the frames of the panic and
  logging machinery left out, at most 40 frames and 8 KiB, cut at whole
  frames, through the text rule of ADR 101. A message can contain
  ` stack=` too, so a reader splits at the last occurrence. The writer
  thread resolves the stack, asks the stack budget before it resolves and
  writes the plain line when the resolution fails. The file takes at most 64 KiB of stack text per 60 s window; over
  that a line is written without its stack and one note says so. A warning
  and a host record about a gadget carry no stack in the file.
- A release build has no debug info, so a stack has function names and no
  source positions.

Amendment to ADR 101: its caps paragraph gains the stack: a line is the
message cap plus 8 KiB, and a window takes 64 KiB of stack text on top of
what a gadget can write.

## Consequences

- The console shows which rows carry a stack and copies it with the row.
- Every error in `torchsnap.log` of a release build says where it was
  logged from, up to the stack budget.
