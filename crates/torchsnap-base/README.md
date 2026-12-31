# torchsnap-base

This crate is the bottom layer of Torchsnap's host logic: the pieces every
host crate shares. It holds the records behind the dev console and the log
file, the settings store, the helper processes, and a set of small helpers
the other crates would otherwise each write themselves. It depends on no
other host crate, only on the manifest rules of `torchsnap-gadget-manifest`.
You'll end up here when you add a setting, write a log record, start a
helper process, or need one of the small helpers.

## How it fits together

Most modules are small and stand on their own:

- `error` holds the shared error pieces: a one-line rendering of a source
  chain, a way to find a concrete cause in one, and `SharedError`, the
  failure a view keeps in its state.
- `best_effort` drops a result whose failure doesn't matter, and says why.
- `panics` marks panics that host code catches on purpose, so the panic
  hook can tell them from one that ends the process.
- `runtime` is the one tokio handle per process. The app installs its
  runtime with `init`, and tests and tools without one of their own get a
  default runtime on first use.
- `recurring` runs repeated work, such as a gadget's timers or a cache
  cleanup, on fixed points of the wall clock.
- `time` reads the clock as the integers the host stores.
- `app_dirs` resolves the directories for settings, data, cache and logs
  and names the folders each gadget has in them, and `paths` resolves the
  `${...}` tokens of permission patterns.
- `fs_read` opens and reads a file without blocking and under a size cap.
- `blob` has the `Blob` trait for content that is too large for a gadget's
  memory, such as a long text. The host keeps the bytes and reads them through
  the trait, and the gadget gets only a reference to them.
- `search` is the case-insensitive text search behind filtered lists such
  as the console's filter.
- `unicode` names the unit of highlight positions, UTF-16 code units, as a
  type.

Three parts are bigger. Each has its own folder under `src/`.

`console` holds the records of the dev console and the log file. Host code
writes through a `Log`, usually with the `record!` macro, which formats a
record only when the console or the log file will take it. An `Operation`
stands for something that takes time and writes one record at its end,
also when an early return or a panic cuts it short. A `Collector` keeps
records in a bounded ring while the console setting is on and hands them
out through subscriptions. The window that shows them lives in the app.

`settings` is the store behind `settings.json`. `FileSettingsStore` reads
and writes one flat JSON object with dotted keys such as
`control_channel.enabled` or `gadgets.<id>.<key>`. The rest of the host
takes the `SettingsStore` trait, so a test can hand in another store. The
host's own keys are typed and listed in `settings/keys.rs`. Gadget keys
aren't in that table and are read and written raw. Their names come from
`enabled_key` and `gadget_setting_key` in `settings`. `SettingsNotifier` tells
subsystems about a change: whoever changed a setting calls `notify`, and a
subsystem that cares watches the key.

`helper` runs work in a child process of its own, so its memory, its
crashes and its hangs stay out of the app. The compile helper in
`torchsnap-helper-compile` is the one kind so far. This module holds the
mechanism both sides share: the app starts a helper with `Supervisor` and
talks to it over its stdin and stdout, and the helper's `main` calls
`serve`. A helper ends by itself when its stdin closes, which also happens
when the app dies.

## Making a change

To add a host setting, add it to `src/settings/keys.rs` with
`setting_key!`, giving its key, its value type and its default. A key that
is missing from the file, or holds a value of the wrong type, reads as the
default.

To rename a key that a released version already wrote, add a migration
routine to `src/settings/migrations/`. The routines run over the file
before the store serves its first read, so the rest of the host never sees
an old key.

To write a record from host code, take a `Log` and use `record!`:

```rust
torchsnap_base::record!(log, Info, "gadget.load", version = v, source = kind; "Loaded {id} {v}");
```

To drop a result on purpose, use `best_effort::discard` with the reason.
The workspace denies `let_underscore_must_use`, so a plain `let _ =` on a
result fails clippy.

```rust
torchsnap_base::best_effort::discard(sender.send(event), "the receiver may be gone");
```

To run something on an interval, register it with `RecurringWork` in
`src/recurring.rs`. Unless a job asks for `Placement::Exactly`, it gets a
fixed offset from a hash of its owner and name. So jobs with the same
interval don't run together, and a machine that slept through a run does it
at the first slot after it wakes.

To add a kind of helper process, follow "Adding a new helper" in
[docs/development.md](../../docs/development.md#adding-a-new-helper).

## Tests

Most tests are unit tests next to the code, and
`just test-unit torchsnap-base` runs them. Two more in `tests/` check that
searching and the console filter allocate nothing for non-ASCII text. They
count allocations with a global allocator, so each runs in a binary of its
own, and `just test-unit` leaves them out.

Every other crate of the host logic depends on this one. After a change to
a shared helper, `just test-affected torchsnap-base` runs the tests of all
of them, the app's included.

The `test-support` feature gives other crates' tests what they need from
here. Only dev-dependencies turn it on.

- `recurring::ManualTime` is a set of timers and a wall clock that a test
  moves by hand.
- `console::testing` has console handles for tests of code that writes
  records.
- `settings::memory::MemorySettings` is a settings store in memory.
- `Program::test_binary` and `serve_test_entry` run a test binary as a
  helper.
- `helper::without_core_dumps` keeps a child process that a test lets
  abort from leaving a core dump, the copy of its memory that some systems
  save for a debugger. `serve_test_entry` calls it for you.

## Further reading

The sections of [docs/development.md](../../docs/development.md) go deeper
into these parts:

- [Errors](../../docs/development.md#errors) for the error structure and
  the names of error types.
- [The log file](../../docs/development.md#the-log-file) for the rules of
  code that writes records.
- [Helper processes](../../docs/development.md#helper-processes) for how
  the app finds and checks its helpers.
- [Searchable lists](../../docs/development.md#searchable-lists) for how a
  filtered list uses `search`.
