# 40. Write records at the chosen level to a log file in release builds

Date: 2026-11-18

## Status

Accepted

Amends [37. Collect flat log records only while the dev console is enabled](0037-collect-flat-log-records-only-while-the-dev-console-is-enabled.md)

Amended by [140. Name the version at each start and record what happened without what may be secret](0140-name-the-version-at-each-start-and-record-what-happened-without-what-may-be-secret.md): the file takes the record of a start at every level but `off`, and the URLs in the records of what a user did and of HTTP requests lose their query.

Amended by [139. Limit the host's warnings about a gadget's answers in the log file](0139-limit-the-host-s-warnings-about-a-gadget-s-answers-in-the-log-file.md): the limit's second class also takes the warnings about what a gadget answers.

Amended by [64. Put the log, the crash report, the settings and the compile cache in the platform's directories](0064-put-the-log-the-crash-report-the-settings-and-the-compile-cache-in-the-platform-s-directories.md): the log directory on Linux is `~/.local/state/app.torchsnap`, and `crash.log` lies beside the log file.

## Context

The developer console is opt-in (ADR 37). With the console off, a release
build would log nothing, and a packaged app has no stderr. A failure in
the field (the launcher does not show, an update download fails) would
leave no trace.

Records of the file come from three paths. The `log` crate carries the
records of the app, ui and platform crates and of dependencies. Gadgets
write through the WIT `logging.log`, which bypasses the `log` crate. The
gadget runtime in core writes its records through `console::Log` and its
operations. With the console off, the file must still receive all three,
and what a gadget writes must not forge records, send terminal sequences,
rotate the file away or push the host's own records out.

## Decision

A release build writes the records of the `log` crate, of every target,
to `torchsnap.log` in the log directory (ADR 64): on macOS
`~/Library/Logs/Torchsnap/torchsnap.log`, the location that Console.app
lists, on Linux `<state dir>/app.torchsnap/torchsnap.log`. Records of the host and of gadgets reach the file
too. This holds whether the console is on or off. Debug builds write no
file and keep logging to stderr.

### Which records

- The setting `log_file.level` holds `off`, `error`, `warn`, `info`, `debug`
  or `trace`. Its default is `warn`. A missing value, `null` and any other
  value read as `warn`. The collector in core and the logger of the app
  follow the setting while the app runs. In a debug build the setting is
  stored and has no effect.
- While the setting is `off`, the collector in core and the logger of the app
  take no record for the file: they report no level as taken, so a gadget
  formats no record the file alone would have wanted, and the `log` macros
  format nothing for it. The console is not affected and keeps collecting
  while its own switch is on. The file and its folder are neither created nor
  opened, and a file that exists stays as it is and is not deleted. A change of
  the setting applies at once, and switching back to a level continues to
  append to the same file. The panic hook still writes `crash.log`, in the
  log directory (ADR 64), for a crash, a file of its own that the setting
  does not govern, while the error
  record the hook also writes follows the log file's rule and stays out of the
  file. The Developer page's select lists `off` first and then `error` to
  `trace`. `Collector::set_file_level` takes an `Option<Level>`, and
  `None` is off.
- The file takes the records at the chosen level and above. This holds for
  the host's records, for gadget records and for the records of
  Torchsnap's own crates in the `log` crate. A dependency never goes below
  warn: its records go in at the stricter of warn and the chosen level, so
  `error` limits it to errors and `trace` keeps it at warn.
- The `record!` macro and the `log` macros format a record when the console
  collects or the file takes its level.
- The settings window has a page Developer, in a sidebar group of its own
  after Customization. It holds the level select, the path of the log
  file with a button that shows it in Finder, and the Control API and
  developer console switches. The file and its folder are created with
  the first record, so when the file does not exist the button shows the
  nearest folder that does. In a debug build the page names no path
  ("Debug builds log to stderr and write no file.") and the button is off.
- Records of gadgets (WIT `logging.log`) reach the file through a second
  mirror of the collector in core, next to the debug stderr one. The app
  sets it when a log file exists. `Collector::record_guest` hands it each
  guest record the file takes, also while the console is off. A gadget asks
  `enabled(level)` before it formats a record, and the host answers yes for
  the levels the file takes (and for info and above in debug builds,
  whose stderr mirror takes those), so a release build formats no gadget
  record the file would not take.
- Host records of the gadget runtime (a trap, a compile failure, a failed
  capability call) reach the file through the same mirror, also with the
  console off. With the console off, an operation writes its end only when
  the file takes the level of that end: a failure, or a warning when it is
  dropped without a result. The console's ring is unchanged and is never
  limited.
- While a file mirror is set, every operation that starts with the console
  off is watched, within the bound of 256 open operations. The watchdog
  ticks while the console collects or a file mirror is set, and the 5 s
  "still running" warning of ADR 37 goes to the file. The operation stays
  inert otherwise: it takes no console id. For a failure that the file
  takes, it keeps every field that is set on it and its start time, so the file line shows what the console would. A
  watched operation stops being watched before its end line is written, so
  the file never shows "still running" after the end. Switching the console
  off keeps all watched operations when a file mirror is set, and drops
  them when none is. A warning about an operation the console holds no
  records for names no operation id. Without a file mirror and with the
  console off, nothing is tracked.

### The files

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
  their name. A file left by the last run continues and counts toward the
  cap.
- The logger formats the line and puts it on a queue of 256 lines. A
  writer thread does the I/O. A full queue drops the new line, so no
  thread, the main thread included, waits for the disk. The writer counts
  the lines a full queue dropped and writes one line with the count once
  the queue has room. The panic hook flushes the queue with a bounded wait,
  so a stalled disk cannot hang a crash.
- An I/O error never panics. The first one is reported to stderr in
  debug builds and nowhere in release builds. Each later line tries
  again.

### The line

- A line is `<RFC 3339 time> <LEVEL> <source>: <message>[ key=value]`.
  The source is `gadget:<id>` for a gadget's own record, the target for a
  host record, and `<target> [gadget:<id>]` for a host record about a
  gadget.
- Text rule for every variable part of a line (message, field values,
  target, gadget id and the `log`-crate line): the text is cut to 64 KiB
  first, then control
  and invisible formatting characters (C0, DEL, C1, soft hyphen, zero
  width and bidirectional controls, line and paragraph separators, BOM)
  and the backslash are escaped, then the text is cut in the middle to
  its cap with a marker. The cut to 64 KiB keeps the first and the last
  32 KiB. One log record is one line.
- Caps: a message is cut to 1 KiB when it is limited (what a gadget
  writes, and the host records of its capability calls) and to 4 KiB for
  every other host record. The limiter counts the bytes of the message
  as written, after escaping and cutting.
- A line ends with the fields of the record, then its duration, then
  its stack: ` key=value` for every field, ` duration=12.4ms`
  (`850us`, `3.21s`), ` stack=<frames>`. The fields are the ones the
  console shows, of host records, of gadget records and of records of the
  `log` crate. A key is cut to 64 bytes and keeps letters, digits, `_`,
  `.` and `-`, every other character becomes `_`, so a key cannot hold a
  line break, a space or an `=`. A value goes through the text rule and is
  cut to 512 bytes, the `trap` of a host record to 4 KiB. A value with a
  space, a quote or an `=`, and an empty one, is written in double
  quotes with `"` escaped. The threads of a record (ADR 37) follow the
  other fields as one field, `thread=request:12,session:3`, through the text
  rule. A field a gadget names `thread` gets a trailing `_`, as `stack` and
  `duration` do.
- A panic message of the host can quote up to 256 bytes of a string it
  sliced, and the trap text of a gadget up to 4 KiB of its own output. Both
  can hold what a person typed. A message names what a gadget
  chose by position, not by value: the denials of a command call name an
  argument by its number and a working directory without its path.
- Text a gadget wrote reaches the file as written. The message of a
  gadget's record, the error message that its `execute()` returns, and its
  fields go through the text rule (escape and caps) and nothing
  else. The code
  cannot tell what a gadget's value means, so a gadget that logs what a
  person typed does so under its own responsibility.

### Limits per gadget

- A per-gadget limit of 600 lines and 320 KiB per fixed window of 60 s.
  Its budgets are keyed by gadget, by class and by whether the record is
  a warning or an error, so a gadget that floods debug lines does not push
  its own errors out. The classes are what the gadget writes (guest) and
  the host records of its capability calls (target starting with
  `gadget.cap.`). A line counts its message, its fields, its duration and
  200 bytes for the time, level and source. The first line over the limit
  writes one note, the first line of the next window writes how many lines
  were dropped. Host records of every other kind (traps, enable and
  compile failures, API mismatch, operation ends, stuck operations) are
  not limited.
- A gadget has up to four budgets of 320 KiB: two classes (guest and
  capability) times two kinds (warn and error, or below). At the default
  level the file takes nothing below warn, so only the two budgets for
  warnings and errors are used. Across the edge of a fixed window a budget
  can write the end of one window and the start of the next, so at the
  default level a gadget writes at most 2 classes times 2 windows times
  320 KiB, 1280 KiB, in a short time. Over a longer time it writes
  640 KiB a minute. A line the host wrote at the end of the current file
  survives nine rotations, 45 MiB (46080 KiB) of new text, so replacing it
  takes a gadget about 72 minutes at the default level. At a level below
  warn all four budgets are used: up to 2560 KiB in a short time, 1280 KiB
  a minute, and replacing the line takes about 36 minutes. A more verbose
  level also writes more text from the host, so the files cover less time.

### Details and stacks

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
- Info and below carry no stack. Error and warn records capture while the
  console collects, and with the console off when the log file takes the
  record. A host record about a gadget captures only while the console
  collects and carries no stack in the file. A record of the `log` crate
  captures for the file when its error is not about a gadget, or its
  warning comes from a `torchsnap*` target and is not about a gadget. Each
  writer of records takes at most 20 error captures and 5 warn captures per
  second.
- The log file line of an error or warning ends with ` stack=<frames>`,
  as the last field: the frames of the code that logged, the frames of the
  panic and logging machinery left out, at most 40 frames and 8 KiB, cut at
  whole frames, through the text rule. A message can contain ` stack=`
  too, so a reader splits at the last occurrence. The writer thread
  resolves the stack, asks the stack budget before it resolves and writes
  the plain line when the resolution fails. The file takes at most 960 KiB
  of error stack text and 320 KiB of warning stack text per 60 s window,
  counted apart so a burst of warnings cannot use up the budget errors
  need. Over its share a line is written without its stack and one note
  names the kind. A line is its message cap plus 8 KiB at most, and a
  window takes 1280 KiB of stack text on top of what a gadget can write.
- A release build has no debug info, so a stack has function names and no
  source positions.
- The console marks a row that has details with a chip per detail after
  its fields, and names them in the row's label. A click on a chip, or
  Enter on the selected row, expands the row to show every detail's name
  and text, resolved off the main thread, and collapses it again. The
  row's copy button and `c` copy the line followed by each detail, its
  text indented by four spaces. "Copy all" copies one line per record.

### Panics and crash reports

The panic hook writes `crash.log` unless the panic is recovered. A panic
is recovered when the thread is inside
`torchsnap_base::panics::recovering` (used where code catches a panic and
goes on, such as the delivery of a settings change to a gadget, the settings
dispatcher and the image pool) or when it is on a thread of core's tokio runtime,
known by its name. Every other thread is a crash, the main thread and
GPUI's executor threads included. A recovered panic reported as "Torchsnap
crashed" would replace the report of a crash that ended an earlier run.

- A second panic on a thread while a recovered one unwinds in a scope is a
  crash. The tasks and blocking jobs that core's runtime helpers spawn run
  in such a scope as well, so this holds for them. On a runtime thread
  outside a scope the rule is by name only, so a panic that ends the
  process there (a nounwind boundary) is reported as recovered.
- The hook keeps the last three panics of the process, recovered or not. A
  crash report ends with them under `panics before this one:`.
- Every panic is logged as an error record. Its line in the log file of a
  release build ends with `stack=`, the frames of the panicking code
  joined by ` | `, under the stack rules above (40 frames, 8 KiB, the
  per-window budget).

## Consequences

- A gadget that panics in its settings handler produces an error record
  and no crash report, and a recovered panic leaves its stack in
  `torchsnap.log`.
- A packaged app leaves its records in a file a user can attach to a bug
  report. A user can raise the level to get debug output into it.
- A trap, a compile failure or a failed capability call leaves a line in
  the file of a release build with the console off. A hung gadget call
  leaves one line after 5 s.
- A gadget cannot forge a second record or send a terminal sequence into
  the file, and one record cannot exceed its cap. A gadget that logs in a
  loop loses lines after the first 600 of a minute or 320 KiB, and the file
  says so. The console still shows every record.
- Every error and every warning of Torchsnap's own code in
  `torchsnap.log` of a release build says where it was logged from, up to
  the stack budget. The console shows which rows carry a stack and copies it
  with the row.
- At most ten files of up to 5 MiB each stay on disk, eight of them
  compressed. A debug level fills them faster than the default.
- An operation with the console off costs, when a file mirror is set, one
  lock of the operation table and a small allocation of its target and
  gadget id.
- The collector's file mirror takes a `FileRecord`, so the app no longer
  sees a raw message.
- A normal quit flushes the writer, so no logged record is lost. A
  panic, a kill or a crash can lose the lines still queued. `crash.log`
  covers panics that end the process, the log file the others.
- The console and the log file write URLs, queries, commands and their
  arguments as they are, and a user who attaches the file to a bug report
  attaches them. Code that logs a secret has no redaction as a safety net.
- With `log_file.level` at `off`, a user leaves no new line in
  `torchsnap.log`, also for errors and for the panic record of a crash. A bug
  report then has the crash report and nothing from the log file.
