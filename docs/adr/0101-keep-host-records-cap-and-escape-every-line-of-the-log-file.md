# 101. Keep host records, cap and escape every line of the log file

Date: 2026-11-17

## Status

Accepted

Amends [91. Write warn and error records to a log file in release builds](0091-write-warn-and-error-records-to-a-log-file-in-release-builds.md)

Amended by [107. Watch operations for the log file while the console is off](0107-watch-operations-for-the-log-file-while-the-console-is-off.md)

Amended by [109. Attach details and stacks to records](0109-attach-details-and-stacks-to-records.md)

Amended by [111. Make the log file level a setting and add the Developer page](0111-make-the-log-file-level-a-setting-and-add-the-developer-page.md)

## Context

ADR 0091 sends the `warn` and `error` records of the `log` crate and of
gadgets to the log file. Three gaps stayed open.

- Host records of the gadget runtime go through core's `console::Log`
  and its operations, not through the `log` crate. With the console off,
  which is the default, `Log::write` and the end of an operation did
  nothing, so a trap, a compile failure or a failed capability call left
  no trace in the file.
- A line of a gadget, or a `log`-crate record, went into the file as it
  came. One message could hold a line break and forge a second record,
  a terminal escape sequence, or megabytes of text that rotate the
  file.
- A gadget can write, or provoke a warning of the host, in a loop and
  push the host's own records out of the files.

## Decision

Core builds one file copy of each record and the app formats it.

- Every `warn` and `error` record of the host and of gadgets reaches the
  file, also with the console off. With the console off, an operation
  writes its end only when it fails, ends at `warn` or above, or is
  dropped without a result. A finished or discarded operation at `info`
  and below writes nothing. The `record!` macro formats from `warn` up
  when only the file wants the record.
- The console's ring is unchanged and is never limited.
- A line is `<RFC 3339 time> <LEVEL> <source>: <message>[ key=value]`.
  The source is `gadget:<id>` for a gadget's own record, the target for a
  host record, and `<target> [gadget:<id>]` for a host record about a
  gadget.
- Text rule for every variable part of a line (message, field values,
  target, gadget id and the `log`-crate line): the text is cut to 64 KiB
  first, then URLs lose their userinfo, query and fragment, then control
  and invisible formatting characters (C0, DEL, C1, soft hyphen, zero
  width and bidirectional controls, line and paragraph separators, BOM)
  and the backslash are escaped, then the text is cut in the middle to
  its cap with a marker. The cut to 64 KiB keeps the first and the last
  32 KiB. A word (up to whitespace, a quote or a bracket, where a URL
  ends) that one of its two seams splits loses its piece on that side
  when the whole word holds a `://`, so no part of a URL is left without
  its scheme. Redaction runs before the cut to the cap, so that cut
  cannot leave half a URL.
- Caps: a message is cut to 1 KiB when it is limited (what a gadget
  writes, and the host records of its capability calls) and to 4 KiB for
  every other host record. The limiter counts the bytes of the message
  as written, after redacting, escaping and cutting.
- A line ends with the fields of the record, then its duration, then
  its stack: ` key=value` for at most 16 fields, ` duration=12.4ms`
  (`850us`, `3.21s`), ` stack=<frames>`. The fields are the ones the
  console shows, of host records, of gadget records and of records of the
  `log` crate. A key is cut to 64 bytes and keeps letters, digits, `_`,
  `.` and `-`, every other character becomes `_`, so a key cannot hold a
  line break, a space or an `=`. A value goes through the text rule and is
  cut to 512 bytes, the `trap` of a host record to 4 KiB. A value with a
  space, a quote or an `=`, and an empty one, is written in double
  quotes with `"` escaped. A gadget's message and fields reach the file
  as the gadget wrote them, through that rule; the code cannot tell what a
  gadget's value means.
- The value of the keys `query`, `command` and `argv` is written as
  `<hidden>`, for host and gadget records alike and whatever the case of
  the key: they hold what a person typed (a search query, a command and
  its arguments), and a file users attach to bug reports must not. The key
  stays, so a reader sees that a value was there. The fail messages of
  search, execute and the command audit carry none of the three.
- Hiding a key does not reach what a text quotes. A panic message of the
  host can quote up to 256 bytes of a string it sliced, and the trap text of
  a gadget up to 4 KiB of its own output. Both can hold what a person
  typed, and the key rule cannot see it. A message names what a gadget
  chose by position, not by value: the denials of a command call name an
  argument by its number and a working directory without its path.
- Text a gadget wrote reaches the file as written. The message of a
  gadget's record, the error message that its `execute()` returns, and,
  at the level info and below, its `info!`, `debug!` and `trace!`
  records go through the text rule (escape, URL redaction, caps) and
  nothing else: only the value under a hidden key is masked. A gadget
  that logs what a person typed does so under its own responsibility.
- A per-gadget limit of 600 lines and 320 KiB per fixed window of 60 s,
  counted apart for two classes: what the gadget writes (guest), and the
  host records of its capability calls (target starting with
  `gadget.cap.`). A line counts its message, its fields, its duration and
  200 bytes for the time, level and source. The first line over the limit
  writes one note, the first line of the next window writes how many lines
  were dropped. Host records of every other kind (traps, enable and
  compile failures, API mismatch, operation ends, stuck operations) are
  not limited. Across the edge of a fixed window a bucket can write the
  end of one window and the start of the next, so a gadget writes at most
  two classes times two budgets, 1280 KiB, in a short time. A line the host
  wrote at the end of the current file survives nine rotations, 45 MiB of
  new text, so replacing it takes a gadget at least 36 minutes.
- The writer counts the lines a full queue dropped and writes one line
  with the count once the queue has room. The panic hook flushes the
  queue with a bounded wait, so a stalled disk cannot hang a crash.
- A hung gadget call with the console off is covered by ADR 107.

Amendment to ADR 0091: host records also reach the file through the
same mirror as gadget records, and the fields and the duration of a
record reach it.

## Consequences

- A trap, a compile failure or a failed capability call leaves a line in
  the file of a release build with the console off.
- One log record is one line. A gadget cannot forge a second record or
  send a terminal sequence into the file, and one record cannot exceed
  its cap.
- A gadget that logs in a loop loses lines after the first 600 of a
  minute or 320 KiB, and the file says so. The console still shows every
  record.
- The collector's file mirror takes a `FileRecord`, so the app no longer
  sees a raw message.
- Messages of `warn` and `error` still must not carry secrets. The text
  rule removes URL credentials and queries, not other secrets.
