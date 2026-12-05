# 117. Let the user turn the log file off

Date: 2026-12-01

## Status

Accepted

Amends [87. Write records at the chosen level to a log file in release builds](0087-write-records-at-the-chosen-level-to-a-log-file-in-release-builds.md)

## Context

Jakob decided in asqr rounds 134 and 142 on 2026-12-01 that the developer
console and the log file are developer tools, and that whoever does not
want them turns them off. The console has its own switch. The log file
had none: its level had no value that writes nothing (ADR 87).

Round 142 settled two points. The off state is a choice in the same
selection as the level, not a second setting. An existing log file stays
when the user turns logging off.

## Decision

The setting `log_file.level` takes a sixth value, `off`, stored as the
word `"off"`. The default stays `warn`, and a missing, `null` or unknown
value still reads as `warn`.

While the setting is `off`:

- The collector in core and the logger of the app take no record for the
  file: they report no level as taken, so a gadget formats no record the
  file alone would have wanted, and the `log` macros format nothing for
  it. The console is not affected and keeps collecting while its own
  switch is on.
- The file and its folder are neither created nor opened. A file that
  exists stays as it is and is not deleted.
- A change of the setting applies at once. Switching back to a level
  continues to append to the same file.
- The panic hook still writes `crash.log` for a crash. That report is a
  file of its own in the app data folder, not the log file, and the
  setting does not govern it. The error record that the hook also writes
  for the panic follows the log file's rule and stays out of the file
  while it is off.

The Developer page's select lists `off` first and then `error` to `trace`,
the least output first, as the page ordered the levels before. Its
description says what Off does.

`Collector::set_file_level` takes an `Option<Level>`, and `file_level`
returns one. `None` is off.

## Consequences

- A user who sets Off leaves no new line in `torchsnap.log`, also for
  errors and for the panic record of a crash. A bug report then has the
  crash report and nothing from the log file.
- `crash.log` stays the one file that a crash leaves with the log file
  off.
- A file from before the switch to Off stays on disk until the user
  removes it.
