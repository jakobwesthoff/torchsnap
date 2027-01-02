# 98. Write records at the chosen level to a log file in release builds

Date: 2026-11-18

## Status

Accepted

## Context

When something goes wrong on a user's machine, for example an update that
can't be downloaded, somebody has to find out why. A developer who starts
Torchsnap from a terminal reads its messages there. The installed app has no
terminal. The developer console shows log records too, but it is off by
default and then collects nothing (ADR 87). So a failure would leave no
trace.

Records come from three places: the code of Torchsnap and its dependencies,
which use the `log` crate, the part that runs the gadgets, and the gadgets
themselves. The file has to get all of them, also while the console is off.

## Decision

**A release build writes its log records to the file `torchsnap.log`.** It
lies in the log directory (ADR 148), on macOS `~/Library/Logs/Torchsnap/`,
where the system's own Console app lists it. Whether the developer console
is on makes no difference. A debug build writes no file and logs to the
terminal.

**The user chooses how much goes in.** The setting `log_file.level` names
the lowest level that the file takes, and its default is `warn`. The
Developer page of the settings window has the choice, next to the path of
the file. A change applies at once. What a chosen level leaves out is not
formatted either, unless the console wants it.

**Dependencies write warnings and errors at most.** GPUI, the UI framework,
or wasmtime, which runs the gadgets, would otherwise fill the file with
debug output. So `debug` and `trace` only bring more records of Torchsnap
and its gadgets. With `error`, the dependencies are limited to errors too.

**`off` means that Torchsnap writes nothing to the file.** It doesn't create
or open it. A file that is already there stays as it is. The crash report is
a file of its own, and Torchsnap writes it also with `off` (ADR 102).

**The level holds from the moment Torchsnap has read its settings.** That is
one of the first steps of a start. A warning or an error from before goes
into the file whatever the level is, also with `off`.

**Work that takes time is in the file too, also with the console off.** Such
work, for example a call into a gadget, is an operation and writes one
record when it ends (ADR 87). The file takes that record by its level: an
error for a failure, a lower level for a success. An operation that has been
running for 5 seconds gets a warning. So at the default level, work that
fails or hangs leaves a line.

## Consequences

- A user can attach the file to a bug report, and can choose a lower level
  first to get more into it.
- At the default level a record below `warn` is missing in the file. The one
  exception is the record that names the version at each start (ADR 211).
- With `off`, a bug report has little more than the crash report.
- The number and size of the files are limited (ADR 99). A more verbose
  level fills them faster, so they cover less time.
- Keeping an eye on operations has a small cost while the console is off:
  each one is entered in a table and taken out again.
