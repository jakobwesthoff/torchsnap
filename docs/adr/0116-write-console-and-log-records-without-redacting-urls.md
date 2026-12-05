# 116. Write console and log records without redacting URLs

Date: 2026-12-01

## Status

Accepted

Amends [87. Write records at the chosen level to a log file in release builds](0087-write-records-at-the-chosen-level-to-a-log-file-in-release-builds.md)

## Context

ADR 87 has the text rule of the log file drop the userinfo, the query and
the fragment of every URL, so a secret in a URL stays out of a file that
users attach to bug reports.

Jakob decided on 2026-12-01 (asqr round 138) that the developer console
and the log file are developer tools. Whoever does not want their
records switches them off. The developer console is off by default and has
its own switch. The log file got its own way to be switched off the same
day: [117. Let the user turn the log file off](0117-let-the-user-turn-the-log-file-off.md).

The decision came up while the console learned to list the events a gadget
took in its `gadget.update` record. Those events hold action commands,
setting values and other text a URL redaction cannot sort from the rest.

## Decision

The console and the log file write URLs as they are. `redact_urls` is gone
from `crates/torchsnap-console/src/file_text.rs`, and so is the part of the
cut to 64 KiB that dropped a word with a `://` at a seam.

Jakob decided in asqr round 140, the same day, that the log file also
stops hiding the values of the keys `query`, `command` and `argv`.
`HIDDEN_FIELDS`, `HIDDEN_VALUE` and their use in
`crates/torchsnap-console/src/file_fields.rs` and in the field handling of
an operation that began while the console was off are gone. The file writes
those three fields with their values, like every other field.

The text rule of the file still escapes control and invisible formatting
characters and the backslash, so one record stays one line, and it still
cuts a text to the caps of ADR 87.

## Consequences

- A URL with credentials, a query or a fragment reaches the log file and the
  console unchanged, in a message, a field, a stack or the panic report.
  A user who attaches the file to a bug report attaches those URLs.
- The cut to 64 KiB keeps the first and the last 32 KiB of a long text
  without looking at words.
- Code that logs a secret in a URL, or a search query, a command or its
  arguments, no longer has the file as a safety net.
- A user who attaches the log file to a bug report attaches the queries,
  commands and arguments of the gadgets that logged them.
