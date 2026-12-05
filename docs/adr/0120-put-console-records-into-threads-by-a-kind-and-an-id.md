# 120. Put console records into threads by a kind and an id

Date: 2026-12-02

## Status

Accepted

Amends [84. Collect flat log records only while the dev console is enabled](0084-collect-flat-log-records-only-while-the-dev-console-is-enabled.md)

Amends [87. Write records at the chosen level to a log file in release builds](0087-write-records-at-the-chosen-level-to-a-log-file-in-release-builds.md)

## Context

A record carries the number of the operation it was written under
(`Record::op`, ADR 84). An operation is one call. Records that belong
together across several calls have no shared mark: the calls of one
request, the opening, updates and closing of one view session, the records
of one install or one update run, the ticks of one timer. A reader of the
console cannot list them together.

Jakob decided on 2026-12-02 (asqr rounds 143, 145, 146 and 147) to give a
record an optional list of thread keys. The records of one thing then share
a key, the console filters by it, and a parent link between operations
stays a later step
(`01M8V22VKCH6197MVS3KKDPA5X-link-an-operation-to-the-operation-that-caused-it-to-show-causal-chains.md`).

## Decision

- A record has `threads: Vec<ThreadKey>`, a field of its own beside `op`,
  `gadget` and `duration`, not one of `fields`. A record is in as many
  threads as there are things it belongs to. The count has no cap, since
  only host code sets threads.
- An operation is one call, a thread is the records of one thing across
  calls. A record can have both, and the two are independent.
- A `ThreadKey` is a kind and an id. The kind is the enum `ThreadKind`
  (`Request`, `Session`, `Install`, `Update`, `Timer`, `Task`,
  `Migration`), the id is text. A key is written and shown as `kind:id`,
  for example `request:12`.
- The kinds are an enum on purpose. A producer that needs a thread of a new
  kind adds a variant to `ThreadKind`, and that edit is intended and
  expected. The kind keeps the numbers of different producers apart.
- Code that knows the console sets threads with `Log::with_thread(key)`:
  every record written through that handle carries the handle's threads,
  and an operation started on it carries them on its end record.
  `Operation::with_thread(key)` adds a thread to one operation. A thread
  that is already set is not added twice.
- A crate that only uses the `log` crate writes
  `log::warn!(thread = "install:abc"; "...")`. The bridge (`log_crate.rs`)
  lifts the key-value `thread` into `Record::threads`, as it lifts `gadget`.
  The value may hold several keys separated by commas, and the key may be
  repeated. A value that is no key, or has one part that is none (an unknown
  kind, no id, an id with whitespace or longer than 128 bytes), is not
  lifted and stays an ordinary field.
- A record of a gadget (`record_guest`) cannot set threads.
- The log file line writes the threads as one field,
  `thread=request:12,session:3`, after the other fields and through the
  text rule of ADR 87. A field a gadget names `thread` gets a trailing `_`,
  as `stack` and `duration` do.
- The console row shows each thread as an item of its own at the end of
  the line of fields, after the `key=value` items. An item is the Heroicon
  `link` in the muted text colour followed by `kind:id` in the accent text
  colour of the operation number. A click on one filters the list by that
  thread.
- The toolbar shows a chip for the active thread filter next to the
  operation chip, and its cross clears it. A record passes the filter when
  its threads contain the key. The thread filter combines with the other
  filters, and Escape (show all) clears it with the source and operation
  filters.
- One key, `T`, filters the selected record by a thread. The first press
  uses the first thread of the record, each further press the next one, and
  after the last the first again. With one thread it filters by that thread.
- The text filter searches each thread as its `kind:id` text.
- The copy line of a record ends with its threads
  (`thread=request:12,session:3`) and the row's accessible label names each
  one.

## Consequences

- Gadget requests set the thread `request:<n>`, and a view session sets
  `session:<n>` on its open, update and close records and on the warnings
  about its tree and images. The records after a trap are in no thread but
  carry the operation of the call that trapped (`Record::op`), as a trap is
  exactly one call. A gadget install request sets `install:<id>` on its
  queueing, its staging, its review and its result, and an update run sets
  `update:<version>` on its check, download, install, restart and their
  failures. A timer tick sets `timer:<key>` and a scheduled task `task:<name>`
  on the `gadget.update` call that takes it, and the `gadget.task` record of
  a task is in `task:<name>`. The lane's warnings about one view session (its
  timer cap, subscribe warnings, held footer lines and the warnings of a
  native view's call) are in `session:<n>`. The records about what a guest
  call caused (the lane's settle records, `gadget.task`, the effect drops and
  the record of a late answer) carry that call's
  operation, as the records after a trap do. The migration notes of a
  gadget's database carry the operation `gadget.database` that spans the
  open. The `migration` kind has no producer, and the console shows and
  filters its threads from records of tests only until one attaches them.
- Some records stay unlinked by decision (the thread plan of 2026-12-02):
  setting or stopping a timer writes no record, the panic record of a
  crashed process and the `app.crash` note of the next one share no id, a
  retried `enable` names no earlier attempt, and the effect drops of a
  successful search carry no operation.
- Adding a kind touches `ThreadKind` only, and the console, the log file and
  the filter take it unchanged.
- A record with many threads has a long line of fields. The row shows
  them all and wraps them.
- The ids of the threads count against the byte budget of the ring (ADR 119)
  and are cut to 128 bytes when a record is stored. The count of threads is
  not cut, and a record cut to the ring's budget loses fields before it
  loses threads.
- A thread is a plain key. Nothing opens or closes it, lists the open
  threads or links a thread to another, and a thread of a kind with no
  producer is never shown.
- A key-value `thread` that other code already uses with a value such as
  `request:12` is lifted into the record's threads from now on.
