# 209. Limit what a gadget can put into the log file

Date: 2027-01-01

## Status

Accepted

## Context

A release build writes log records to a file that a user can attach to a bug
report (ADR 98). Old records make room for new ones, as only ten files of 5
MiB stay (ADR 99). So whoever writes very much pushes out what others have
written.

A gadget can do that in two ways. It can log in a loop. It can also make the
host, the part of Torchsnap that runs it, write about it. An example is a
gadget that asks for something it may not have, or that answers each call
with something the host has to refuse. The host writes a record each time.

A broken gadget like this must not push the records of Torchsnap itself out
of the file.

## Decision

**A gadget has a share of the file, 600 lines and 320 KiB a minute.** A
healthy gadget writes less than that, and somebody who reads the file needs
only a line or two for each problem. What is over the share is dropped. At
the first dropped line, the file gets a note, and the first line of the next
minute comes with the number of lines that were dropped.

**A gadget has such a share for each of two kinds of lines:**

- what the gadget logs itself;
- what the host writes because of something the gadget can do as often as it
  likes. These are the records about the functions that the gadget calls,
  such as an HTTP request, and the warnings about an answer of the gadget,
  such as a refused view.

**In both kinds, warnings and errors have a share apart from the levels
below.** So a gadget that floods the file with debug lines does not lose its
own errors.

**All other records of the host have no limit.** This includes a crash of
the gadget, a failed start and a call that hangs. A call that ends with an
error is not limited either, also when the gadget answered with that error
itself. The same goes for what the app writes with the `log` crate while it
works for a gadget, such as the warning that it can't read the dark mode.

## Consequences

- At the default level, a gadget that uses up its share of both kinds needs
  about 72 minutes to push a record of the host out of the files. With a
  level below `warn` it can write twice as much and needs about 36 minutes.
- A gadget that answers every call with an error writes one record for each
  call, without a limit.
- The host recognises the second kind by the target of a record, the name
  that says what it is about. A new warning about a gadget's answer needs
  one of the targets that `crates/torchsnap-base/src/console/file_limit.rs`
  lists, or its own is added there. Otherwise it has no limit.
- The developer console has no such limit and shows every record (ADR 87).
