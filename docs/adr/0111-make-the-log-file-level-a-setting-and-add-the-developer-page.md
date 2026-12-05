# 111. Make the log file level a setting and add the Developer page

Date: 2026-11-18

## Status

Accepted

Amends [84. Collect flat log records only while the dev console is enabled](0084-collect-flat-log-records-only-while-the-dev-console-is-enabled.md)

Amends [91. Write warn and error records to a log file in release builds](0091-write-warn-and-error-records-to-a-log-file-in-release-builds.md)

Amends [101. Keep host records, cap and escape every line of the log file](0101-keep-host-records-cap-and-escape-every-line-of-the-log-file.md)

## Context

The log file took warn and error records only, and the two switches
that open Torchsnap to developer tools, the Control API and the developer
console, sat in the Advanced section of the General page.

## Decision

- The setting `logFile.level` holds `error`, `warn`, `info`, `debug` or
  `trace`. Its default is `warn`. A missing value, `null` and any other
  value read as `warn`. The collector in core and the logger of the app
  follow the setting while the app runs.
- The file takes the records at the chosen level and above. This holds for
  the host's records, for gadget records and for the records of
  Torchsnap's own crates in the `log` crate. A dependency never goes below
  warn: its records go in at the stricter of warn and the chosen level, so
  `error` limits it to errors and `trace` keeps it at warn. Info and below
  carry no stack.
- The per-gadget limit of ADR 101 counts warnings and errors apart from
  info and below, so a gadget that floods debug lines does not push its
  own errors out. The retention figure of ADR 101 holds for the default
  level: a more verbose level writes more text and the files cover less
  time.
- A debug build writes no file. The setting is stored there and has no
  effect.
- The settings window has a page Developer, in a sidebar group of its own
  after Customization. It holds the level select, the path of the log
  file with a button that shows it in Finder, and the Control API and
  developer console switches. The General page no longer has an Advanced
  section. In a debug build the page names no path ("Debug builds log to
  stderr and write no file.") and the button is off.
- The button shows the log file in Finder. The file and its folder are
  created with the first warning, so when the file does not exist it shows
  the nearest folder that does.

Amendment to ADR 84: the switch `devConsole.enabled` is on the Developer
page, not in the Advanced group of the General page.

Amendment to ADR 91: records of the chosen level and above reach the file,
not only warn and error.

Amendment to ADR 101: the limiter keys its budgets by gadget, class and
whether the record is a warning or an error.

## Consequences

- A user can raise the level to get debug output into the log file that
  goes with a bug report.
- A debug level fills the ten files faster than the default.
