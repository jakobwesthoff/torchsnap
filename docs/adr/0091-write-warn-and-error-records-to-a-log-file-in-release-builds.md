# 91. Write warn and error records to a log file in release builds

Date: 2026-11-16

## Status

Accepted

Amends [84. Collect flat log records only while the dev console is enabled](0084-collect-flat-log-records-only-while-the-dev-console-is-enabled.md)

Amended by [101. Keep host records, cap and escape every line of the log file](0101-keep-host-records-cap-and-escape-every-line-of-the-log-file.md)

Amended by [108. Report only unrecovered panics as crashes](0108-report-only-unrecovered-panics-as-crashes.md)

Amended by [111. Make the log file level a setting and add the Developer page](0111-make-the-log-file-level-a-setting-and-add-the-developer-page.md)

Amended by [109. Attach details and stacks to records](0109-attach-details-and-stacks-to-records.md)

## Context

ADR 0084 makes the developer console opt-in and states that nothing is
written to disk except `crash.log`. It leaves "saving the log to a
file" open. With the console off, a release build logs nothing, and a
packaged app has no stderr. A failure in the field (the launcher does
not show, an update download fails) leaves no trace.

## Decision

A release build writes the records of the `log` crate, of every target,
to `~/Library/Logs/Torchsnap/torchsnap.log`, the macOS location that
Console.app lists. Which levels reach the file is the setting
`logFile.level` (ADR 111): `warn` and `error` by default. This holds
whether the console is on or off. Debug builds write no file and keep
logging to stderr.

- The directory comes from `AppDirs::log_dir`. With `TORCHSNAP_PROFILE_DIR`
  set it is `<profile>/logs`, so a test instance never writes into the
  user's Logs folder.
- The directory and the file are created when the first record arrives.
- The file is rotated before a line would take it past 5 MiB. Ten files
  stay: `torchsnap.log`, the newest finished file `torchsnap.log.1` as
  plain text, and `torchsnap.log.2.gz` to `torchsnap.log.9.gz`,
  gzip-compressed. A rotation only renames files. The writer thread
  compresses the file that was `.1` in chunks of 64 KiB when its queue is
  empty and looks at the queue between two chunks, so neither the line that
  caused the rotation nor a flush before a crash waits for the whole file.
  A file left uncompressed by a quit is compressed at the next start. A step
  of a rotation that failed is not done again by the next attempt, a failure
  of each kind (write, rotation, compression) is reported once until that
  kind works again, and the files are opened without following a link at
  their name. A file left by
  the last run continues and counts toward the cap.
- A line is `<RFC 3339 time> <LEVEL> <target>: <message>`, followed by the
  fields, the duration and the stack of the record (ADR 101, 109).
- The logger formats the line and puts it on a queue of 256 lines. A
  writer thread does the I/O. A full queue drops the new line, so no
  thread, the main thread included, waits for the disk.
- An I/O error never panics. The first one is reported to stderr in
  debug builds and nowhere in release builds. Each later line tries
  again.
- With the file attached and the console off, the `log` macros format
  from `warn` up.

Amendment to ADR 0084: its consequence "Nothing is written to disk
except `crash.log`" now reads "except `crash.log` and the log file in
release builds". The console's collector, its opt-in and its bound are
unchanged.

## Consequences

- A packaged app leaves its warnings and errors in a file a user can
  attach to a bug report.
- Records of gadgets (WIT `logging.log`) bypass the `log` crate. The
  collector in core has a second mirror next to the debug stderr one,
  set by the app when a log file exists. `Collector::record_guest`
  hands it each guest record of level warn and above, also while the
  console is off, and the line reads
  `<time> <LEVEL> gadget:<id>: <message>` followed by its fields and
  duration (ADR 101). Info and below never reach the file. A gadget asks
  `enabled(level)` before it formats a record. With the console off,
  the host answers yes for warn and error because of this mirror (and
  for info and above in debug builds, whose stderr mirror takes
  those), so a release build formats no gadget record below warn.
- At most ten files of up to 5 MiB each stay on disk, eight of them
  compressed.
- A normal quit flushes the writer, so no logged record is lost. A
  panic, a kill or a crash can lose the lines still queued. `crash.log`
  covers panics.
- Messages carry whatever the code logged, paths included. Code that
  logs must not put secrets into `warn` or `error` messages.
