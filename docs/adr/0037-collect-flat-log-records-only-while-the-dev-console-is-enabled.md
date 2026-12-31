# 37. Collect flat log records only while the dev console is enabled

Date: 2026-11-15

## Status

Accepted

Amended by [40. Write records at the chosen level to a log file in release builds](0040-write-records-at-the-chosen-level-to-a-log-file-in-release-builds.md): release builds also write records to a log file, whether the console is on or off.

Amended by [56. Run a gadget's periodic work from its timer subscriptions on one service that spreads all recurring work over the wall clock](0056-run-a-gadget-s-periodic-work-from-its-timer-subscriptions-on-one-service-that-spreads-all-recurring-work-over-the-wall-clock.md): a schedule has no console thread of its own any more, and a timer's tick stays in the thread `timer:<key>`.

Amended by [61. Write a gadget's stdout and stderr as its console records](0061-write-a-gadget-s-stdout-and-stderr-as-its-console-records.md): what a gadget prints to stdout or stderr becomes its console records.

Amended by [97. Ship the app's commands as a gadget that asks for each one](0097-ship-the-app-s-commands-as-a-gadget-that-asks-for-each-one.md): the call `open-developer-tools` replaces the host effect that opened the console, and the app ignores it while the console is off.

## Context

Until now the log stream had three kinds of items: messages, span
starts and span ends. The host wrote a span around every guest call and
around each step of loading a gadget, and wrote messages in ten places.
A span carried a name and a duration. It did not say what a call
returned, what a gadget registered or why something failed. The console
showed spans as a tree, with metadata behind a chevron.

The loader wrote its records with the source `Host` and the gadget id
as a metadata pair. The runtime wrote its spans with the source
`Gadget(id)`. The console's source filter therefore showed only part of
what the host recorded about a gadget, and a record did not say whether
the host or the gadget wrote it.

Most host diagnostics went to `eprintln!` and never reached the
console.

Records could be lost in three places: a producer channel of 1,024
items, a ring of 10,000 items and a broadcast channel of 256 items. The
console read the history and subscribed in two steps, and items written
in between were lost.

Gadgets logged through the WIT import `logging` with `log`,
`span-start` and `span-end`. Metadata was a list of string pairs. A
gadget carried span handles by hand, and the host kept every open span
in a registry.

The dev console shipped in every build and collected always.

The GPUI rewrite makes the console opt-in through a setting, with
nothing collected while it is off. The app, ui and platform crates log
through the `log` crate, and gadgets' log calls reach one function in
core. The console reads through a port with a stream and a clear call,
the buffer has a stated bound, and text is copied with buttons and cannot
be selected. Records say what happened, name the gadget on host records,
have no tree and carry durations as attributes.

Four designs were compared. `tracing` has typed fields and a target on
every event, and spans as objects of their own. The OpenTelemetry log
data model has flat records, keeps who emits apart from what a record
is about, and correlates by an id on the record. `slog` hands out child
loggers that stamp their context on every record. The "wide event"
practice writes one record per unit of work at its end, with outcome
and duration.

## Decision

### Records

A log record is flat and readable on its own. It has a sequence number,
a time, a level (trace, debug, info, warn, error), an origin (`Host` or
`Guest`), an optional gadget id, a target, a message, typed fields
(text, integer, float, flag, duration), an optional duration, an
optional operation id and a list of threads.

Origin says who wrote the record. The gadget id says which gadget it is
about. A host record about a gadget carries both `Host` and the id.

There are no span records and no parent links. Something that takes
time is an operation, and an operation writes exactly one record when
it ends: Info with the duration and the collected fields on success,
Error with the error chain on failure, Warn when it was dropped without
a result. The durations of its steps are fields of that record. Records
written while an operation runs carry its id.

While records are collected, an operation that has been open for 5 s
gets one Warn record saying that it is still running. With the console
off this also holds when a log file mirror is set (ADR 40).

A message of a console record is cut to 4 KiB, a text value to 512 bytes
(4 KiB for the `trap` of a host record) and a key to 64 bytes. Cut content
keeps its head and its tail. A record keeps every field it is given. The caps of
the log file lines are in ADR 40.

A record whose payload is larger than the `max_bytes` of the ring it goes into
is cut before the ring holds it. Fields are dropped from the end until the
payload and a marker fit, and the record gets a last field
`fields_left_out=<count>` with the number of dropped fields, so the row, the
filter text and a copy of the record show it. A record that is over the budget
by its message or details alone loses its fields and gets the marker. The rule
applies to every record, and message and details keep their own caps. A gadget
that names a field `fields_left_out` is not told apart from the marker.

### Threads

A record has `threads: Vec<ThreadKey>`, a field of its own beside `op`, `gadget`
and `duration`, not one of `fields`. An operation is one call and a thread is
the records of one thing across calls, so a record can have both and the two
are independent. A record is in as many threads as there are things it
belongs to, and the count has no cap, since only host code sets threads.

A `ThreadKey` is a kind and an id. The kind is the enum `ThreadKind`
(`Request`, `Session`, `Install`, `Update`, `Timer`, `Migration`), the
id is text, and a key is written and shown as `kind:id`, such as `request:12`.
The kinds are an enum on purpose: a producer that needs a thread of a new kind
adds a variant to `ThreadKind`, which keeps the numbers of different producers
apart.

- Code that knows the console sets threads with `Log::with_thread(key)`: every
  record written through that handle carries the handle's threads, and an
  operation started on it carries them on its end record.
  `Operation::with_thread(key)` adds a thread to one operation. A thread that
  is already set is not added twice.
- A crate that only uses the `log` crate writes
  `log::warn!(thread = "install:abc"; "...")`. The bridge (`log_crate.rs`)
  lifts the key-value `thread` into `Record::threads`, as it lifts `gadget`.
  The value may hold several keys separated by commas, and the key may be
  repeated. A value that is no key, or has a part that is none (an unknown
  kind, no id, an id with whitespace or longer than 128 bytes), is not lifted
  and stays an ordinary field.
- A record of a gadget (`record_guest`) cannot set threads.
- Gadget requests set the thread `request:<n>`, and a view session sets
  `session:<n>` on its open, update and close records and on the warnings about
  its tree and images. A gadget install request sets `install:<id>` on its
  queueing, staging, review and result, and an update run sets
  `update:<version>` on its check, download, install, restart and their
  failures. A timer tick sets `timer:<key>` on the `gadget.update` call that
  takes it. A record about a migration is in `migration:<id>`, where the id
  is the gadget's for its database, the file's stem for a database of the
  app and `settings` for the settings file.
- The records after a trap are in no thread but carry the operation of the call
  that trapped (`Record::op`). The records about what a guest call caused (the
  lane's settle records, the effect drops and the record of a
  late answer) carry that call's operation. The migration notes of a gadget's
  database carry the operation `gadget.database` that spans the open.
- A thread is a plain key. Nothing opens or closes it, lists the open threads
  or links a thread to another. Setting or stopping a timer writes no record,
  the panic record of a crashed process and the `app.crash` note of the next
  one share no id, a retried `enable` names no earlier attempt, and the effect
  drops of a successful search carry no operation.
- The ids of threads count against the byte budget of the ring and are cut to
  128 bytes when a record is stored. A record cut to the budget loses fields
  before it loses threads.
- A key-value `thread` that other code already uses with a value such as
  `request:12` is lifted into the record's threads.

### Ways in

One collector in core takes every record. It has three entries.

- Gadgets: the WIT import `logging.log`. The host adds the gadget id,
  the origin `Guest` and the id of the host operation that is calling
  the gadget.
- The gadget runtime, the gadget host and the capabilities
  (`torchsnap-gadget-runtime`, `torchsnap-gadget-host`, `torchsnap_gadget_services::caps`):
  a handle. `for_gadget(id)` returns a handle that puts
  the gadget on every record. `log` macros are not used in these paths.
- The app, ui and platform crates and the rest of core: the `log`
  macros. The app's logger passes records to the collector. The
  key-value `gadget` sets the record's gadget. Targets starting with
  `torchsnap` pass at every level, other crates' records from Warn up.

Writing a record takes one lock for the time of moving a pointer. It
does no I/O, calls no gadget and waits for no reader, so any thread may
write, the main thread included.

### The gadget API

The WIT interface `logging` becomes:

```wit
interface logging {
  enum level { trace, debug, info, warn, error }
  variant value { text(string), int(s64), float(f64), flag(bool), duration-us(u64) }
  record field { key: string, value: value }
  enabled: func(level: level) -> bool;
  log: func(level: level, message: string, fields: list<field>, duration-us: option<u64>);
}
```

Durations are microseconds. `span-start`, `span-end` and the `span`
parameter of `log` are removed, and the host keeps no open spans for
gadgets. 
The Rust SDK offers `trace!`, `debug!`, `info!`, `warn!` and `error!`
with the `log` crate's syntax (`key = value` pairs, a semicolon, a
format string with arguments) and `logging::op(message)` with `finish`,
`fail` and `run`, which writes one record with the duration. The macros
ask `enabled(level)` with their own level first and format nothing when
it is false. The host answers per level: yes for every level while the
console collects, and otherwise for the levels a mirror of guest records
takes, which includes the levels the log file takes (ADR 40). `log_info!`
and its siblings and the span functions are removed.

### Opt-in and bound

The setting `dev_console.enabled` (bool, default false) is a switch on
the Developer page of the settings window.

While it is off, the collector holds no buffer and keeps no record in
memory. An entry returns after reading one flag unless the log file takes
the record (ADR 40). The tray item "Developer Tools..." and the
launcher entry "Developer Tools" are not offered, and a host effect
that asks for the console is ignored.

Turning it on allocates the buffer and writes a record saying that
collection starts now. The collector is built from the stored setting
before gadgets are discovered. Turning it off closes the console
window, ends every open stream and frees the buffer.

One ring holds every level in the order the records arrive. It holds at most
50,000 records and 64 MiB of record payload, and when it is over a limit the
oldest record drops out first, whatever its level. A flood of Debug records
therefore pushes an old warning or error out of the console. The log file
(ADR 40) still holds it when it took its level.

### Reading

There is no channel and no broadcast between writers and the buffer. A
subscription is a position in the buffer. Its first read returns the
held records, later reads return what came after, both from the same
read under the same lock. A read returns how many records were dropped
from the buffer before the subscription reached them, and a subscription keeps
one position. Dropping the
subscription ends it. Clearing empties the buffer for everyone.

### The console window

The console shows one row per record in the order of writing: time,
level, gadget or "Torchsnap", a `host` tag on host records about a
gadget, message, duration and all fields. Rows do not expand.

Filters: a toggle per level with the count of held records (Trace
starts off, the others on), a source filter stored as the set of hidden
sources, a text filter over message, target, gadget and fields, and a
filter for one operation and one for a thread. Filters are gone when the window closes.

A row shows each thread of its record as an item at the end of the line of
fields, after the `key=value` items: the Heroicon `link` in the muted text colour
followed by `kind:id` in the accent text colour of the operation number. A click
on one filters the list by that thread. The toolbar shows a chip for the active
thread filter next to the operation chip, and its cross clears it. A record
passes the filter when its threads contain the key, and the thread filter
combines with the other filters. The key `T` filters the selected record by a
thread: the first press uses its first thread and each further press the next
one, and after the last the first again. The text filter searches each thread as
its `kind:id` text. The copy line of a record ends with its threads
(`thread=request:12,session:3`) and the row's accessible label names each one.

A row of its own marks where records were dropped. Each row has a copy
button, and "Copy all" copies every row that passes the filters. Text
cannot be selected.

After a crash, the next console window that is built shows one Error
record with the time of the crash and the path of `crash.log`. A marker
file `crash.seen` keeps it from being shown again. While the setting is
off the note is not shown and stays pending.

## Consequences

- Nothing from before the setting was turned on can be read. To see a
  problem that happens at start, the setting has to be on and the app
  started again.
- Nothing is written to disk except `crash.log` and, in release builds,
  the log file (ADR 40).
- An operation's row comes after the rows of what happened inside it,
  since it is written at the end. Its duration says when it began.
- The order of an operation's steps is visible only as the order of
  its fields.
- A search writes one Debug record for the whole search. A gadget gets
  a record of its own for a search only when it failed or warned.
- `Record::target` holds dotted names for records written through the
  handle and module paths for records from the `log` macros.
- The span functions go away, and with them the host-side span registry
  and the rest of the old logging module (channel, ring buffer).
- A gadget's stdout and stderr are records of the gadget (ADR 61).
