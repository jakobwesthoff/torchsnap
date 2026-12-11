# Logging System

Torchsnap collects flat log records from three kinds of writers: WASM
gadgets, host code in the host crates and the rest of the app. One
collector in `torchsnap_base::console` takes every record and keeps them in a
bounded in-memory buffer that the developer console reads (ADR 0037).
A release build also writes records to a log file (ADR 0040), warn and
error by default and down to the level the Developer page sets. The page
can also turn the file off (ADR 0040).

The collector holds no buffer and takes no record while the developer
console is off. The setting `dev_console.enabled` is off by default.

## Contents

- [Architecture](#architecture)
- [Record model](#record-model)
- [Gadget authors (WASM guest)](#gadget-authors-wasm-guest)
- [Host developers (Rust)](#host-developers-rust)
- [Developer console](#developer-console)
- [Host events](#host-events)
- [Log file](#log-file)
- [Crash log](#crash-log)
- [Limits](#limits)

---

## Architecture

```
WASM gadget            gadget runtime in core          app, ui, platform, rest of core
  logging.log            Log handle / Operation           log crate macros
       │                        │                              │
       ▼                        ▼                              ▼
Collector::record_guest   Log::write                  app logger ─► Collector::record_log
       └────────────────────────┼──────────────────────────────┘
                                ▼
                     Collector (bounded buffer)
                                │
                                ▼
                 subscription: a position in the buffer
                                │
                                ▼
                       developer console window
```

There is no channel and no broadcast between writers and the buffer.
Writing a record takes one lock for the time of moving a pointer. It
does no I/O, calls no gadget and waits for no reader, so any thread may
write, the main thread included. A subscription is a position in the
buffer: its first read returns the held records and later reads return
what came after, both from the same read under the same lock.

Source files:

- `crates/torchsnap-base/src/console/record.rs`: `Record`, `Level`,
  `Origin`, `Value` and the size limits.
- `crates/torchsnap-base/src/console/collector.rs`: `Collector`, the
  ring, subscriptions.
- `crates/torchsnap-base/src/console/log.rs`: the `Log` handle, the
  `record!` macro and `Operation`.
- `crates/torchsnap-base/src/console/log_crate.rs`: the entry for the
  `log` crate.
- `crates/torchsnap-base/src/settings/console_start.rs`: building the collector
  from the setting.
- `crates/torchsnap-base/src/console/view.rs`: rows, filters, counts and
  copy texts of the console, without a UI toolkit.
- `crates/torchsnap-app/src/windows/console/`: the console window.
- `crates/torchsnap-app/src/file_log.rs`: the log file.
- `gadgets/gadget-sdk/src/logging.rs` and
  `gadgets/gadget-sdk/wit/torchsnap-gadget.wit`: the gadget side.

---

## Record model

A record is flat and readable on its own. It has a sequence number, a
time, a level (`Trace`, `Debug`, `Info`, `Warn`, `Error`), an origin
(`Host` or `Guest`), an optional gadget id, a target, a message, typed
fields (text, integer, float, flag, duration), an optional duration and
an optional operation id.

Origin says who wrote the record. The gadget id says which gadget the
record is about. A host record about a gadget carries both `Host` and
the id.

There are no span records and no parent links. Something that takes
time is an operation, and an operation writes exactly one record when
it ends: Info with the duration and the collected fields on success,
Error with the error chain on failure, Warn when it was dropped without
a result. Records written while an operation runs carry its id. An
operation that has been open for 5 s gets one Warn record saying that
it is still running. It is written to the console while records are
collected and to the log file of a release build also while the console
is off.

A message is cut to 4 KiB, a text value to 512 bytes and a field key to
64 bytes. A record has no limit on its field count. A record larger than
the byte budget of the ring that holds it loses its last fields and ends
with the field `fields_left_out=<count>`. Cut content keeps its head and
its tail.

`Record::target` holds dotted names (`gadget.load`) for records written
through the handle and module paths for records from the `log` macros.

A record also carries a list of details: named, multi-line text that the
row does not show and a copy of the record includes (at most 4 per record,
a name up to 32 bytes, a text body up to 64 KiB). The stack of an error or
warning is the first kind, named `stack`. It is captured when the record is
written (error records always, warnings only while the console collects,
for host records about a gadget only while the console collects, and at
most 20 per second for errors and 5 per second for warnings per writer of
records) and turned into text only when somebody reads it. The console
marks a row with details by a chip per detail after the fields. A click
on a chip, or Enter on the selected row, shows every detail of the record
under the row, its name over its text, and hides them again. The copy
button of the row and `c` copy the line followed by each detail, its text
indented by four spaces; "Copy all" copies one line per record. A release
build has function names in a stack and no source positions.

---

## Gadget authors (WASM guest)

Gadgets use the `logging` interface of the WIT package
`torchsnap:host`:

```wit
interface logging {
  enum level { trace, debug, info, warn, error }
  variant value { text(string), int(s64), float(f64), flag(bool), duration(u64) }
  record field { key: string, value: value }

  enabled: func(level: level) -> bool;
  log: func(level: level, message: string, fields: list<field>, duration: option<u64>);
}
```

Durations are microseconds. The host adds the gadget id, the origin
`Guest` and the id of the host operation that is calling the gadget. A
gadget passes no ids.

`enabled(level)` says whether the host takes a record of that level. It
answers per call, and the gadget does not keep the answer:

| Host state | Levels it takes |
|---|---|
| Developer console on | every level |
| Console off, debug build (guest records go to stderr) | info, warn, error |
| Console off, release build with the log file | the log file level and above: warn and error by default, none when the log file is off |
| Console off and no mirror | none |

The Rust SDK wraps this in macros that ask `enabled(level)` with their
own level first and format nothing when the host takes no record of it.
`trace!`, `debug!`, `info!`, `warn!`
and `error!` take `key = value` pairs, a semicolon and a format string:

```rust
use torchsnap_gadget_sdk::prelude::*;

info!("Enabled with {} petnames", names.len());
warn!(url = url, status = 503; "Fetch failed, keeping the cached list");
```

Field values are integers, floats, `bool`, `Duration`, `&str` and
`String`. An unsigned integer above `i64::MAX` is written as text.
Anything else goes through `Display` with `logging::display(&value)`.

Something that takes time is an operation. It writes one record when it
ends, with the time it took and its fields:

```rust
let names = logging::op("Generated petnames")
    .field("count", 50_000)
    .run(|| Ok::<_, String>(generate_petnames(50_000)))?;
```

`finish()` writes an Info record, `fail(&error)` an Error record, and
an operation dropped by an early `return` a Warn record. An operation
reads the clock only when the host takes an Error record, and each of
its records is written only when the host takes its level. A panic traps
the component and the host writes the record for it.

Gadgets built against 0.2.0 do not load: `span-start`, `span-end`, the
`span` parameter and string-pair metadata are gone, and `log_info!` and
its siblings with them. The host keeps no compatibility layer.

---

## Host developers (Rust)

Three entries lead into the collector.

**The gadget runtime in core** (`wasm/`, the loader, the gadget host,
the capabilities) writes through a `Log` handle. `for_gadget(id)`
returns a handle that puts the gadget on every record. The `record!`
macro formats nothing while the collector is off:

```rust
record!(log, Info, "gadget.load", version = v, source = kind; "Loaded {id} {v}");
record!(log, Warn, "settings.read"; "Cannot read the settings file");
```

`log.op("target")` starts an `Operation`. It collects fields with
`field`, times steps with `time` and `try_time`, and ends with
`finish`, `fail` or `discard`. While the collector is off an operation
is inert: it reads no clock and takes no id. `crate::record!` replaces
the `log` macros and `eprintln!` in these paths.

**The app, ui and platform crates and the rest of core** use the `log`
crate. The app's logger passes records to `Collector::record_log`. The
key-value `gadget` sets the record's gadget:

```rust
log::warn!(gadget = id.as_str(); "icon extraction failed");
```

Targets starting with `torchsnap` pass at every level, other crates'
records from Warn up.

**Gadgets** reach the collector through `Collector::record_guest`.

`settings::console_start::start(store, notifier)` builds the collector from the stored
setting before anything that can log, and follows the setting from then
on. Call it first, so a start with the setting on holds the records of
the start itself.

---

## Developer console

The console shows one row per record in the order of writing: time,
level, gadget or "Torchsnap", a `host` tag on host records about a
gadget, message, duration and all fields. Rows do not expand.

- The switch is in Settings, Developer. While it is off,
  the tray menu has no "Developer Tools..." item and the launcher has no
  "Developer Tools" entry.
- Turning it on starts collecting from that moment and writes a record
  saying so. Turning it off closes the console window, ends every open
  subscription and frees the buffer.
- Filters: a toggle per level with the count of held records (Trace
  starts off, the others on), a source filter stored as the set of
  hidden sources, a text filter over message, target, gadget and fields,
  and a filter for one operation. Filters are gone when the window
  closes.
- A row of its own marks where records were dropped before the console
  read them.
- Each row has a copy button, and "Copy all" copies every row that
  passes the filters. Text cannot be selected. A copied line has this
  form, in the local time zone:

  ```text
  <date> <time> <LEVEL> <source> [host] <target> <message> [(<duration>)] [<key>=<value> ...] [op=<n>]
  ```

  `<source>` is the gadget id, or `Torchsnap` for a record without a
  gadget. `host` follows it on a record the host wrote about a gadget. The
  duration reads `850 us`, `12.4 ms` or `3.21 s`. A text value that
  contains whitespace is quoted. `op=<n>` is the operation id. A row
  that marks dropped records copies as `... <n> records were dropped before
  this point ...`. For example:

  ```text
  2026-11-15 23:10:04.123 INFO calculator host gadget.enable Enabled calculator (3.2 ms) op=42
  ```
- After a crash, the next console window that is built shows one Error
  record with the time of the crash and the path of `crash.log`. A
  marker file `crash.seen` keeps it from being shown again. While the
  setting is off the note is not shown and stays pending.
- A strip under the list shows the console's keys as key caps. The
  record keys (`s`, `o`, `c`) appear while a record is selected.
- Every mascot draw of the launcher writes one Debug record with the
  target `torchsnap_app::mascot` and the fields `time`, `pool`, `share`,
  `character`, `variant`, `occasions` (the conditions that held),
  `recent` (the recently shown characters, newest first) and `excluded`.
  Filter the text for `mascot` to see them.

---

## Host events

The host writes these records about gadgets and its own services. The
target is the dotted name in the first column.

| Target | Level | When |
|--------|-------|------|
| `gadget.load` | Info | A gadget was loaded, with `version`, `source` and `path` |
| `gadget.load` | Warn | A gadget was skipped because the same id was already loaded from an earlier root |
| `gadget.load` | Error | A gadget could not be loaded |
| `gadget.compile` | Info or Error | The component was compiled or prepared, or that failed. Nothing is written when it was already resident |
| `gadget.enable`, `gadget.disable` | Info or Error | `enable()` or `disable()` returned or failed. `gadget.disable` is Error as well when a gadget panicked in its shutdown or `disable()` while the app quit |
| `gadget.describe` | Debug or Error | A WASM gadget described itself after its start, or could not |
| `gadget.update` | Debug or Error | A WASM gadget took its events in a `gadget-events.update` call, with an `events` field that lists each event as written (see below), and the count in the message, or answered with an error or trapped. Actions, settings actions, shortcuts, setting changes, timers and finished requests reach a WASM gadget this way |
| `gadget.stats` | Debug or Error | A WASM gadget answered a settings page `stats` item, with the `item`, or could not |
| `gadget.lane` | Warn | A background call of a WASM gadget (a setting change, a timer, a finished request) failed, and no caller reads the error. Also the lane's own warnings, such as a gadget that asked to be called again 200 times in a row, or a view's footer line held back by the one-line-per-2-s rule (at most one record per view per 2 s, counting the lines held since; the count left when the view ends gets a record of its own), or an action, shortcut or settings action that answered after its caller stopped waiting, naming the effects applied and dropped |
| `gadget.effect` | Warn | An effect a gadget asked for was dropped because its entry point does not honour it, with `effect` (one record per kind, with a `count` for several) |
| `gadget.effect` | Debug | A `dismiss` or `show-message` of a background call was dropped because the interaction it answers is over |
| `gadget.slow` | Warn | The start of a gadget (instantiating its component, before the gadget has a card note) ran past its 10 s slow time and goes on, with `call`; a running gadget's slow call is the card note's `gadget.host` record. The time counts from when the call holds the gadget's store, unlike the "still running" warning, which counts from when the operation opened and so also covers a call that waits behind another |
| `gadget.slow` | Info | A start reported slow ended, or was stopped, after the time it names |
| `gadget.host` | Warn | The host put a note on the gadget's card, with its text: a call that runs past its slow time (2 s for a search or a view call, 10 s for the others) and goes on |
| `gadget.host` | Info | A note of the host went, with what ended it: the slow call ended or was stopped after the time it names, or the gadget stopped running |
| `gadget.crash` | Error | A gadget crashed and was turned off, with `cause` and `trap` |
| `gadget.crash` | Warn | The switch of a crashed gadget could not be saved |
| `gadget.setting` | Error | A setting value could not be encoded for a WASM gadget, or a native gadget panicked while handling a settings change |
| `gadget.catalog` | Debug | A WASM gadget published its catalog: "published N catalog entries" |
| `gadget.catalog` | Warn | The host refused a published catalog (the previous entries stay), naming the row; the icon gate dropped an icon of a new list; or a publish reached an instance that keeps no catalog |
| `gadget.search` | Error | A search failed. A successful search writes no record |
| `gadget.search` | Warn | The host dropped an icon of a WASM gadget's search answer: an `AppIcon` without the `icon-cache` permission or of an app it did not find, or an `AssetIcon` path that is absolute, a URL, has a `..` segment or names no favicon the host issued |
| `gadget.ui` | Warn | The host refused a WASM gadget's rows tree, inline view or view tree, naming the rule and, for a row, its path, or dropped an inline view because the manifest lacks the `inline-view` permission. Also a view's image the host dropped or could not read, a view's image key that came with other bytes than the picture the host holds under it (the host replaces the picture with the new bytes; once per key and session), a view's tree with more markdown links than the host opens, and a view's link that did not open |
| `gadget.execute` | Error | The UI asked for an entry or slot the host does not hold |
| `gadget.shortcut` | Error | The handler of a gadget's global shortcut failed |
| `shortcuts.register` | Warn | A global shortcut could not be registered, with the settings `key` |
| `gadget.cap.command` | Warn | The spawn directory of a command call could not be removed |
| `gadget.database` | Debug | The open of a gadget's database ended: `Opened the database of <name>` or `Did not open the database of <name>`, with the duration. The migration notes of `gadget.cap.sql` carry its operation |
| `gadget.cap.sql` | Info | A gadget's database is still opening, its migrations have run for the seconds it names (after 2 s, then every 30 s); then, only after such a record, the database opened after the time it names, or the migrations were stopped by a turn-off |
| `gadget.cap.sql` | Warn | Opening a gadget's database that got a "still opening" record failed after the time it names, with the error |
| `console.enabled` | Info | The console was switched on: "Collecting records from now on" |

Records written by operations (the calls into a gadget: `gadget.enable`,
`gadget.disable`, `gadget.describe`, `gadget.update`, `gadget.stats` and
`gadget.search`) carry the operation id of the call. A call into a gadget waits when the gadget
is still busy with an earlier call. When the wait was longer than 1 ms,
the record has a `wait` field with the duration, so a slow call can be
told from a gadget that was blocked.

The `events` field of `gadget.update` lists the events of the call in the
order the gadget got them, joined by `, `. A call that took none has no
`events` field, and its message says `took 0 events`. Each event is a kind
word and its identifying part, written as it arrived and not redacted:

| Event | Text |
|-------|------|
| Action of a result | `action <command>` |
| Action item of a settings page | `settings-action <message>` |
| Setting of the gadget changed | `setting <key>=<value>` |
| Shortcut | `shortcut <id>` |
| Finished request | `completed` |
| Timer | `tick <id>` |

For example: `action open:42, setting manual_token=abc, tick refresh,
completed`. A value that holds `, ` reads like the start of another
event, which the kind words tell apart. The text is escaped and cut like
every other field. The `gadget.ui.update` record of a view lists its events
the same way, with `query <text>`, `selection <key>` (or `selection none`),
`message <text>` and `task #<id>` besides.

Every record about a request of the gadget (an HTTP request, a command, a
website lookup or a sleep) is in the thread `request:<n>`, `<n>` being the
request's number: the record of the call that started it, the audit record
of a command that ran (`gadget.cap.command`), and the record of the update
that takes the completion. A call that started several requests is in one
thread per request, and so is an update that takes several completions. A
`completed` in the `events` field does not repeat the number, so the threads
of the record say which requests finished. Filter by `request:12` to see
them all. A start that the host refuses has no number and no thread.

Every record about one open view is in the thread `session:<n>`, `<n>` being
the session's number: the `gadget.ui.open` record, each `gadget.ui.update`,
the `gadget.ui.close`, and the `gadget.ui` and `gadget.lane` warnings and
refusals about the view's tree and images. Two sessions of the same view have
different numbers. An update that also takes completions is in the thread of
its session and of each request. The warnings about an inline view have no
session and no thread.

Every record about one gadget install is in the thread `install:<id>`, `<id>`
being the id of the install request, and every record about one update of
Torchsnap is in `update:<version>`, `<version>` being the version on offer.
An install writes four Info records, each with the `gadget` field: `queued
<path> for review` (no gadget yet), `staged the archive of <id> <version>`,
`the review of <id> <version> passed` (a refused install has no such record)
and `installed <id> <version>, which starts after the next restart`. The
`gadget` field is the gadget's id as the archive names it. Two Warn
records end a request that went wrong: `staging the archive failed: <cause>`
(no `gadget`) and `installing <id> <version> failed: <cause>`. The warning
about a gadget built for another API is in the request's thread too. An input that is
no `.torchsnap` file has no request and no thread.

An update writes `the update check found version <v>` when a check finds
one, `downloaded the update archive of <n> bytes`, `installed version <v> at
<path>` once the swap is done and `restarting to finish the update to <v>`.
The failure of the install, the warnings about the volume of the app and the
marker, the warning that the skipped version could not be saved and the swap
records of the platform are in the same thread. A check that finds nothing,
and a check that fails, know no version: they write no thread, and neither
does the warning that the time of the last check could not be saved.

Every `gadget.update` call that takes a timer tick is in the thread
`timer:<key>`, `<key>` being the key the gadget gave the timer. The warning
about a tick the gadget could not take is in the timer's thread. Setting and stopping a timer write no
record. A view's own timers set no thread.

The records written after a call about what it caused carry that call's
operation: the `gadget.lane` warning about an event
the gadget could not take, the record of an action that answered after its
caller stopped waiting, and the `gadget.effect` records of dropped effects,
in a background call, a view call or a result action, and the records about
the effects a view call asks of the gadget as a whole. A call that started
while the console was off has no operation. The effects of a search that
succeeded are dropped without one.

The open of a gadget's database is the operation `gadget.database`. It writes
one Debug record when the open ends, `Opened the database of <name>` or
`Did not open the database of <name>`, with the duration. The `gadget.cap.sql`
notes about the migrations carry the same operation, so the operation chip
shows them together.

The `gadget.lane` warnings about one view are in the thread `session:<n>`: the
16-timer cap, the other subscribe warnings, the held footer lines (also those
counted when the view ends or the gadget goes off), the drops of a view call's
effects and the warnings a native view's call raised. A warning about the lane
as a whole, such as a dropped notify for several sessions or a gadget that
asked to be called again 200 times, is in no thread.

A trap is one call, so the records after it share that call's operation and
no thread: the error record of the failed call, the `gadget.crash` record
and, when the switch could not be saved, its warning. Filter by the
operation to see them together. A call that started while the console was
off has no operation, and neither do its crash records.

---

## Log file

A release build writes the records of the `log` crate, of every target,
to `torchsnap.log` in `AppDirs::log_dir`, whether the console is on or
off. That directory is `~/Library/Logs/Torchsnap/` on macOS and
`$XDG_STATE_HOME/app.torchsnap/` on Linux (`~/.local/state/app.torchsnap/`
by default). Gadget records are written as well, with the target `gadget:<id>`.
The level from which records are written is the setting `log_file.level`
(Settings, Developer): `off`, `error`, `warn`, `info`, `debug` or `trace`,
`warn` by default. `off` writes nothing and creates no file; a file that
exists stays, and the setting applies at once in both directions (ADR 0040).
`crash.log` is a separate report and is written whatever the setting says. Records of Torchsnap's own crates, of the host and of gadgets
go in down to that level. A record of a dependency goes in at the stricter
of warn and the chosen level. Debug builds write no file and
log to stderr: records of targets that start with `torchsnap` from `info`
up, records of other crates from `warn` up. A stderr line is
`torchsnap <LEVEL> <target>: <message>`. Release builds write nothing to
stderr.

- With `TORCHSNAP_PROFILE_DIR` set, the directory is `<profile>/logs`.
- A file holds at most 5 MiB. Ten files stay: `torchsnap.log`, the
  newest finished file `torchsnap.log.1` as plain text, and
  `torchsnap.log.2.gz` to `torchsnap.log.9.gz`, gzip-compressed. A rotation
  only renames files; the writer thread compresses the file that was `.1`
  when it has no line waiting.
- A line is `<RFC 3339 time> <LEVEL> <target>: <message>`, then the
  record's fields, its duration and its stack, each only when the record
  has one: `... failed count=3 note="two words" duration=12.4ms stack=...`.
  - Fields are ` key=value`, all of the record. A key keeps letters, digits, `_`,
    `.` and `-`; every other character becomes `_`. A value is one escaped
    line, cut to 512 bytes (the `trap` of a host record to 4 KiB), and in
    double quotes when it holds a space, a quote or an `=`. No value is
    replaced: `query`, `command` and `argv` are written like every other
    field. A gadget's own message and fields reach the file as the gadget
    wrote them, URLs included.
  - The duration is `850us`, `12.4ms` or `3.21s`.
  - The line of an error or warning ends with ` stack=<frames>`: the
    frames of the code that logged it, joined by ` | `, at most 40 frames
    and 8 KiB, cut at whole frames. `stack=` is the last field, and the
    frames contain `=`. A message can contain ` stack=` as well, so a reader
    splits at the last occurrence (`rsplit_once(" stack=")`). A release build
    has function names and no source positions. The writer thread resolves
    the stack. The file takes at most 960 KiB of error stack text and 320
    KiB of warning stack text per 60 s: over its share a line is written
    without its stack and one note says so. Records about a gadget and
    warnings of dependencies carry no stack.
- A gadget's lines and the host records of its capability calls
  (`gadget.cap.*`) are limited to 600 lines and 320 KiB per 60 s and
  gadget, counted apart for the two classes, and their messages are cut to
  1 KiB. The first line over the limit writes one note, and the first line
  of the next window says how many were dropped.
- The logger puts each line on a queue of 256 lines and a writer thread
  does the I/O. A full queue drops the new line.

---

## Crash log

A panic that ends the process writes `crash.log` in the log directory, next
to the log file: `~/Library/Logs/Torchsnap/crash.log` on macOS,
`~/.local/state/app.torchsnap/crash.log` by default on Linux, and
`logs/crash.log` below the profile directory under `TORCHSNAP_PROFILE_DIR`.
Its marker `crash.seen` lies beside it. Debug builds write it too, though
they write no log file.
The file is written whether the console is on or off, and only the last
crash is kept. A panic that the code recovers from is no crash: it writes
no `crash.log` and leaves an error record instead (see below). The file
never leaves the machine, so a bug report attaches it by hand. A panic inside a gadget is not a crash of the app: it traps the
gadget's component and the host writes the record for it.

The report is plain text, one `key: value` per line, then the backtrace:

```text
Torchsnap 0.16.0 crashed
time: 2026-11-15T23:10:04+01:00
thread: main
location: crates/torchsnap-app/src/start.rs:97:9
message: first line of the panic message
more lines of the message, if any

backtrace:
...
```

The time is local, to the second. The backtrace is captured whether or
not `RUST_BACKTRACE` is set. The console reads the `message:` line for
its crash note, so the key names stay as they are.

When the process had panicked before, the report ends with the section
`panics before this one:`: the last three panics of the process, one per
line with time, `recovered` or `crash`, thread, location and message. The
texts are escaped like a line of the log file: a message is one line,
control characters are escaped. A recovered
panic is often the root cause of the crash that follows.

A panic counts as recovered when it happens inside code that catches
panics on purpose (the delivery of a settings change to a gadget) or on a
thread of the tokio runtime, which catches the panics of its tasks. A panic
on the main thread, on a GPUI executor thread or on any other thread is a
crash. A destructor that panics while another panic unwinds inside such code
is a crash. That includes the tasks and blocking jobs that core's runtime
helpers start. A panic that ends the process on a runtime thread outside
such code, for another reason (it cannot unwind out of a non-unwinding frame) is reported as
recovered, as the hook cannot tell it apart.

The hook lets the default panic output reach stderr and logs every panic as
an error record (`panic: <message> (<location>)`). In the log file the
line of a panic ends with `stack=`, the frames of the panicking code
joined by ` | `, at most 40 frames and 8 KiB.

---

## Limits

| Limit | Value |
|-------|-------|
| Records held | 50,000 and 64 MiB of record payload, in one ring for every level |
| Message | 4 KiB |
| Text value | 512 bytes |
| Field key | 64 bytes |
| Fields per record | Every field is kept. A record over the ring's byte budget loses its last fields and ends with `fields_left_out=<n>` |
| Details per record | 4, each name 32 bytes, each text 64 KiB |
| Stacks captured | errors 20 per second, warnings 5 per second |
| Stack text in the log file | errors 960 KiB and warnings 320 KiB per 60 s, a line takes 40 frames and 8 KiB |
| "Still running" warning | 5 s from when the operation opened |
| Slow gadget call warning | 2 s for a search or a view call, 10 s for the others, from when the call holds the store |
| Log file | 5 MiB per file, ten files, eight of them gzip-compressed |
| Gadget lines in the log file | 600 lines and 320 KiB per 60 s, class and kind (warnings and errors, or below) |

The ring drops its oldest record first, whatever its level. The values come from
`Limits::default` and the constants in `record.rs` and `collector.rs`.
