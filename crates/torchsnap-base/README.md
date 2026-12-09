# torchsnap-base

What the other Torchsnap host crates share, and nothing they could not
share: error plumbing, calls whose failure does not matter, panic marks,
path resolution, unicode helpers, the app directories, bounded file reads,
the async runtime handle, the recurring-work service, the records of the
dev console (`console`), the settings store (`settings`) and the helper
processes (`helper`). The crate
depends on no other Torchsnap host crate. Its only Torchsnap dependency is
`torchsnap-gadget-manifest`, whose rules `paths`, `error` and `settings`
build on.

## How it works

- `error`: `Cause` and `Chain` (re-exported from the manifest rules) print a
  source chain on one line, `find_source` finds a concrete cause in a chain
  and `SharedError` is the error a view keeps in its state.
- `best_effort`: `discard` drops a result and states why that is harmless,
  `remove_file` and `remove_dir_all` remove leftovers and log only a
  failure that is not "already gone". The `let_underscore_must_use` lint
  has no other exception.
- `panics`: code that catches a panic on purpose runs inside `recovering`.
  The process-wide panic hook asks `is_recovering` to tell that panic from
  one that ends the process.
- `runtime`: one tokio handle per process. A binary that owns a runtime
  installs it with `init`. Without one, the first use starts a default
  runtime, which tests and tools get.
- `recurring`: `RecurringWork` runs every recurring job, a gadget's timers
  and the host's own cleanups, on fixed points of the wall clock
  (`next_run_of`), offset by a hash of the job's identity so jobs do not
  run together. `Placement::Exactly` counts the interval from the start
  instead. The `test-support` feature adds `ManualTime`, timers and a wall
  clock that a test moves by hand (ADR 63).
- `paths`: `PlatformPaths` and `GadgetPaths` resolve the `${...}` tokens of
  permission patterns, and `Platform` with `is_for_other_system` tells which
  patterns belong to another operating system.
- `app_dirs`: the directories of settings, data, cache and logs for a bundle
  identifier.
- `fs_read`: opening a regular file without blocking and reading to the end
  under a cap.
- `unicode`: types for positions in grapheme clusters and in UTF-16 code units.

### The console

`console` holds the records of the dev console and the log file: how host
code writes a record, how the collector holds it and how the console shows
it. A collector holds records only while the console setting is on (ADR
0037).

Host code writes through a `Log`, a cheap clone of the collector's entry
that carries the gadget, the operation and the threads its records are
about (`with_thread`, ADR 0037). The `torchsnap_base::record!` macro
formats a record only when the console or the log file takes it.
`Operation` writes one record for something that takes time, with its
steps, its duration and, on failure, the failed step.

`Collector` keeps two rings of records and hands them out through
subscriptions. A subscription is a position in the buffer: its first read
returns the held records and later reads return what came after. `view`
turns records into rows with filters, counts and copy texts, without a UI
toolkit. `file_text`, `file_fields` and `file_limit` render a record as a
line of the log file and bound what the file takes. `log_crate` is the
entry for the `log` crate's records. `stack` captures a stack for the
records that carry one. The `test-support` feature adds
`console::testing`, console handles for the tests of crates that write
records.

### The settings

`settings` is the key-value store behind `settings.json`, the table of the
host's typed keys, the notifier that tells subsystems about a change, and
the console's start from its setting.

`FileSettingsStore` reads and writes one flat JSON object. Its keys are
dotted names such as `control_channel.enabled` or `gadgets.<id>.<key>`.
`SettingsStore` is the trait the rest of the host takes, so a test can hand
in another store.

`settings::keys` is the one table of the host's own keys. A key implements
`SettingKey`: its name, its value type and the value it has while unset. A
missing key reads as its default, and so does a value of the wrong type,
which `read` reports so the caller can log it. Gadget keys
(`gadgets.<id>.*`, `enabled.<id>`) are not in the table and are read and
written raw.

`SettingsNotifier` keeps one `tokio::sync::watch` channel per full key. A
caller that changed a setting reads the new value and calls `notify`.
Subsystems such as the control server watch their key and follow it.
`CoalescingDispatcher` serializes the change dispatch of one gadget and
keeps only the latest value of a key that changed several times while a
callback ran.

`settings::console_start` builds the console collector from the stored
`dev_console.enabled` and keeps it in step with the setting.

The `test-support` feature adds `settings::memory::MemorySettings`, a
store in memory that counts saves and can be told to fail one. Only
dev-dependencies enable it.

### The helper processes

`helper` runs work in a child process of its own, so that its memory, its
crashes and its hangs stay out of the app. A kind of helper is a type that
implements `Helper`: its name, its protocol number, its identity and its
request and answer types. Its executable, `torchsnap-helper-<NAME>`, calls
`serve` with a `Serve` implementation from its `main`.

The app finds the executable with `Program::bundled`, next to its own, and
starts it with `Supervisor::start`, which clears the environment, waits
for the helper's handshake and compares its protocol and identity.
`Supervisor::call` sends one request and waits for its answer until a
deadline. A helper that misses the deadline, crashes or writes a frame
that is no answer is killed and reaped, and the `CallError` carries its
exit status and the end of its stderr. A `Killer` ends a helper from
another thread. A helper ends by itself when its stdin closes, which also
happens when the app dies.

The frames are a `u32` length, little-endian, and a postcard message. A
frame longer than its limit is refused before it is read. After the
handshake, each request and answer frame is followed by a payload of raw
bytes: a `u64` length, little-endian, and the bytes. `Supervisor::call`
streams the request's payload from a reader and the answer's into a
writer, so the app never holds a payload in memory. `Serve::handle` reads
the request's payload as a stream too and returns the answer's as a
`Payload`, a reader with its length.

The `test-support` feature adds `Program::test_binary` and
`serve_test_entry`: a test re-executes its own binary, and one test of
it serves as the helper.

## Getting started

1. Drop a result that cannot matter, and say why.

   ```rust
   torchsnap_base::best_effort::discard(sender.send(event), "the receiver may be gone");
   ```

2. Run work that catches panics inside `recovering`.

   ```rust
   torchsnap_base::panics::recovering(|| resolve(stack))
   ```

3. Start a task on the process runtime from any thread.

   ```rust
   torchsnap_base::runtime::spawn(run_reactor(handle.clone(), host, enabled_watch, initial_enabled));
   ```

4. Resolve the directories of an app.

   ```rust
   let dirs = torchsnap_base::app_dirs::AppDirs::resolve(identifier)?;
   ```

5. Create a console collector. `Collector::new(false)` makes one that is
   off and holds no records.

   ```rust
   let collector = torchsnap_base::console::Collector::new(true);
   let log = collector.log();
   ```

6. Write a record. The format arguments run only when something takes the
   record.

   ```rust
   torchsnap_base::record!(log, Info, "gadget.load", version = v, source = kind; "Loaded {id} {v}");
   torchsnap_base::record!(log, Warn, "settings.read"; "Cannot read the settings file");
   ```

7. Read what the collector holds and what comes after.

   ```rust
   let subscription = collector.subscribe();
   ```

8. Open the settings store. A damaged file can be recovered with
   `FileSettingsStore::open_or_recover`.

   ```rust
   FileSettingsStore::open(path).map(|store| (store, None))
   ```

9. Watch a key and react when it changes.

   ```rust
   let enabled_watch: SettingsWatch<bool> =
       notifier.watch_with_initial("control_channel.enabled", Value::from(initial_enabled));
   ```

10. Add a key of the host by adding it to the table in
    `src/settings/keys.rs`, with its name, its type and its default.
