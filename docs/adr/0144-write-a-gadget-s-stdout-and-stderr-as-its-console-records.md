# 144. Write a gadget's stdout and stderr as its console records

Date: 2026-12-08

## Status

Accepted

## Context

A Rust program can print text with `println!` and `eprintln!`. The text goes
to the two output streams of the program, stdout and stderr, and in a
terminal you can read it. A gadget can print too, as can any library that it
uses.

If a gadget shared the streams of Torchsnap, its text would go wherever
Torchsnap's own output goes. Nobody reads the output of an installed app, so
the text would be lost. A stream can also block: when the program at its
other end stops reading, a write waits. A gadget that prints would then hang
for longer than its time limit allows (ADR 111).

## Decision

**What a gadget prints becomes its own log records.** Each gadget gets two
streams of its own. The host, the part of Torchsnap that runs the gadget,
makes one record of each line, as if the gadget had logged it (ADR 89). A
line on stdout is a debug record, and a line on stderr is a warning.

**A write never waits and never fails.** The host takes the text from the
gadget at once and keeps only the line that is not finished yet.

**What the host takes is limited.** In each call into the gadget and for
each stream, it looks at 64 KiB, writes 256 records and keeps 1024 bytes of
a line. It drops the rest. At the end of the call, a warning says how many
lines and bytes are missing.

**A line without a line break is written at the end of the call.** The text
is not lost when a gadget prints something and never ends the line.

## Consequences

- `println!` shows in the developer console while the console is on. It is
  in the log file only when the user has set the level to `debug` or `trace`
  (ADR 98).
- `eprintln!` is in the log file at the default level already. In a debug
  build it also shows in the terminal, which `println!` doesn't.
- A gadget that shows its progress by printing to the same line over and
  over shows it only when the call ends.
- The limits are first values. They were not measured with real gadgets.
