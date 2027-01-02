# 100. Escape and cap every text of a log line

Date: 2026-11-18

## Status

Accepted

## Context

A release build writes its log records to a file (ADR 98), one record per
line. A line has the time, the level, where the record comes from, the
message and its fields:

```text
2026-11-18T09:12:04+01:00 WARN gadget:my-gadget: No answer status=503
```

Much of that text is not Torchsnap's own. A gadget writes its own messages
and fields, and an error often quotes what a website or the system answered.
Such a text could hold a line break and after it something that looks like
another record. It could hold control characters that change what a terminal
shows, or be so long that it fills the file.

## Decision

**Every text that goes into a line is made safe by the same function,
`file_text`.** It does two things:

- It writes line breaks, control characters and invisible characters as
  visible text, such as `\n`. The backslash is escaped as well, so a reader
  can tell a line break from a `\n` that was in the text. One record stays
  one line.
- It cuts a text that is too long in the middle and says how much is
  missing. What is left is the beginning and the end.

**Each kind of text has its own limit.** A message may have 4 KiB, or 1 KiB
when a gadget can cause such records as often as it likes (ADR 209). A field
may have 512 bytes. The report of a crashed gadget, the field `trap`, may
have 4 KiB, as it holds the steps that led to the crash.

**A field can't pretend to be another part of the line.** In the name of a
field, everything but letters, digits, `_`, `.` and `-` becomes `_`. A value
with a space, a quote or an `=` stands in quotes. Torchsnap adds fields of
its own to a line: `thread` (ADR 88), `duration` and `stack` (ADR 101). A
gadget's field with such a name gets a `_` at its end.

**Nothing else about the text changes.** `file_text` writes a URL as it is,
with its query and a password in it. This holds for the crash report too,
which uses the function for the messages of earlier panics (ADR 102).
Torchsnap can't tell what a value of a gadget means, so it doesn't look for
secrets in it. A gadget that logs what the user typed does so under its own
responsibility. Torchsnap's own code takes secrets out of some texts before
it writes the record (ADR 210).

## Consequences

- New code that writes to the file passes each text through `file_text`, and
  fields through `file_fields`.
- When Torchsnap refuses a command that a gadget wants to run, the message
  names an argument by its position, such as `argument 2`. The value itself
  could be something the user typed.
- What a user typed can still get into the file. The message of a panic, for
  example, can quote a part of the text that the code was working on.
