# 84. Collect flat log records only while the dev console is enabled

Date: 2026-11-15

## Status

Accepted

Amended by [91. Write warn and error records to a log file in release builds](0091-write-warn-and-error-records-to-a-log-file-in-release-builds.md)

Amended by [107. Watch operations for the log file while the console is off](0107-watch-operations-for-the-log-file-while-the-console-is-off.md)

Amended by [111. Make the log file level a setting and add the Developer page](0111-make-the-log-file-level-a-setting-and-add-the-developer-page.md)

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

The GPUI rewrite fixes these points (architecture decisions D19 and
D22): the console is opt-in through a setting and nothing is collected
while it is off; the app, ui and platform crates log through the `log`
crate; gadgets' log calls reach one function in core; the console reads
through a port with a stream and a clear call; the buffer has a stated
bound; text is copied with buttons and cannot be selected. The owner
asked for records that say what happened, for the gadget on host
records, for no tree, for durations as attributes and for a better
logging API, modelled on proven designs.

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
(text, integer, float, flag, duration), an optional duration and an
optional operation id.

Origin says who wrote the record. The gadget id says which gadget it is
about. A host record about a gadget carries both `Host` and the id.

There are no span records and no parent links. Something that takes
time is an operation, and an operation writes exactly one record when
it ends: Info with the duration and the collected fields on success,
Error with the error chain on failure, Warn when it was dropped without
a result. The durations of its steps are fields of that record. Records
written while an operation runs carry its id.

While records are collected, an operation that has been open for 5 s
gets one Warn record saying that it is still running.

A message is cut to 4 KiB, a text value to 512 bytes and a key to 64
bytes, and a record takes at most 16 fields. Cut content keeps its head
and its tail.

### Ways in

One collector in core takes every record. It has three entries.

- Gadgets: the WIT import `logging.log`. The host adds the gadget id,
  the origin `Guest` and the id of the host operation that is calling
  the gadget.
- The gadget runtime in core (`wasm/`, the loader, the gadget host, the
  capabilities): a handle. `for_gadget(id)` returns a handle that puts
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
  variant value { text(string), int(s64), float(f64), flag(bool), duration(u64) }
  record field { key: string, value: value }
  enabled: func(level: level) -> bool;
  log: func(level: level, message: string, fields: list<field>, duration: option<u64>);
}
```

Durations are microseconds. `span-start`, `span-end` and the `span`
parameter of `log` are removed, and the host keeps no open spans for
gadgets. `torchsnap:gadget` and the SDKs become 0.3.0 (ADR 56). No
compatibility layer for 0.2.0 is kept.

The Rust SDK offers `trace!`, `debug!`, `info!`, `warn!` and `error!`
with the `log` crate's syntax (`key = value` pairs, a semicolon, a
format string with arguments) and `logging::op(message)` with `finish`,
`fail` and `run`, which writes one record with the duration. The macros
ask `enabled(level)` with their own level first and format nothing when
it is false. The host answers per level: yes for every level while the
console collects, and otherwise for the levels a mirror of guest
records takes. `log_info!`
and its siblings and the span functions are removed.

### Opt-in and bound

The setting `devConsole.enabled` (bool, default false) is a switch on
the Developer page of the settings window.

While it is off, the collector holds no buffer and every entry returns
after reading one flag. The tray item "Developer Tools..." and the
launcher entry "Developer Tools" are not offered, and a host effect
that asks for the console is ignored.

Turning it on allocates the buffer and writes a record saying that
collection starts now. The collector is built from the stored setting
before gadgets are discovered. Turning it off closes the console
window, ends every open stream and frees the buffer.

The buffer holds at most 10,000 records and 16 MiB of record payload,
in two rings: warn and error records share 2,000 records and 4 MiB,
the other levels share 8,000 records and 12 MiB. Each ring drops its
oldest record first.

### Reading

There is no channel and no broadcast between writers and the buffer. A
subscription is a position in the buffer. Its first read returns the
held records, later reads return what came after, both from the same
read under the same lock. A read returns how many records were dropped
from the buffer before the subscription reached them. Dropping the
subscription ends it. Clearing empties the buffer for everyone.

### The console window

The console shows one row per record in the order of writing: time,
level, gadget or "Torchsnap", a `host` tag on host records about a
gadget, message, duration and all fields. Rows do not expand.

Filters: a toggle per level with the count of held records (Trace
starts off, the others on), a source filter stored as the set of hidden
sources, a text filter over message, target, gadget and fields, and a
filter for one operation. Filters are gone when the window closes.

A row of its own marks where records were dropped. Each row has a copy
button, and "Copy all" copies every row that passes the filters. Text
cannot be selected.

After a crash, the next console window that is built shows one Error
record with the time of the crash and the path of `crash.log`. A marker
file `crash.seen` keeps it from being shown again. While the setting is
off the note is not shown and stays pending.

### Dropped from the React console

Tree mode and the flat/tree toggle, span rows, the "running" pill, the
span count, the depth indent, expanding a row for its metadata, text
selection, copying by clicking a row, the colour dot per source, zebra
striping, the dropped-messages banner, the 16 ms batching task and its
`dropped` messages, `devtools_log_stats`, and the frontend as a
producer of records.

## Consequences

- A gadget built against WIT 0.2.0 does not load and has to be rebuilt
  against 0.3.0. Every gadget in the repository is rebuilt and its log
  calls are converted.
- Nothing from before the setting was turned on can be read. To see a
  problem that happens at start, the setting has to be on and the app
  started again.
- Nothing is written to disk except `crash.log`.
- An operation's row comes after the rows of what happened inside it,
  since it is written at the end. Its duration says when it began.
- The order of an operation's steps is visible only as the order of
  its fields.
- A search writes one Debug record for the whole search. A gadget gets
  a record of its own for a search only when it failed or warned.
- `Record::target` holds dotted names for records written through the
  handle and module paths for records from the `log` macros.
- The span functions go away. The host-side span registry stays as unused
  code until its todo
  `01KWFZ4KKAQ7SPWNM2NCKET1GN-remove-the-unused-span-registry-from-the-gadget-logging-module.md`
  removes it.
- The four todos about the React console's log stream (an item lost
  between history and subscription, a leaked subscription, an inverted
  source filter, a banner over the last rows) become tests of the
  collector, the console state and the window.
- The package LG2 builds the record, the collector, the handle, the
  operations, the console state in core, the WIT and SDK change and the
  gadget runtime's records. F11 builds the app's logger and the panic
  hook. WC builds the port, the model and the window. Every other
  package writes the records of its own area.
- Left open, each as a todo: gadget stdout and stderr as records, a
  rate limit per gadget, saving the log to a file.
