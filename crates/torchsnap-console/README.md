# torchsnap-console

The records of the dev console and the log file: how host code writes a
record, how the collector holds it and how the console shows it. A
collector holds records only while the console setting is on (ADR 0084).

## How it works

Host code writes through a `Log`, a cheap clone of the collector's entry
that carries the gadget, the operation and the threads its records are
about (`with_thread`, ADR 0120). The
`record!` macro formats a record only when the console or the log file
takes it. `Operation` writes one record for something that takes time,
with its steps, its duration and, on failure, the failed step.

`Collector` keeps two rings of records and hands them out through
subscriptions. A subscription is a position in the buffer: its first read
returns the held records and later reads return what came after. `view`
turns records into rows with filters, counts and copy texts, without a UI
toolkit. `file_text`, `file_fields` and `file_limit` render a record as a
line of the log file and bound what the file takes. `log_crate` is the
entry for the `log` crate's records. `stack` captures a stack for the
records that carry one.

## Getting started

1. Create a collector. `Collector::new(false)` makes one that is off and holds no records.

   ```rust
   let collector = Collector::new(true);
   let log = collector.log();
   ```

2. Write a record. The format arguments run only when something takes the
   record.

   ```rust
   record!(log, Info, "gadget.load", version = v, source = kind; "Loaded {id} {v}");
   record!(log, Warn, "settings.read"; "Cannot read the settings file");
   ```

3. Read what the collector holds and what comes after.

   ```rust
   let subscription = collector.subscribe();
   ```
