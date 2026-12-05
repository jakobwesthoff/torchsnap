# torchsnap-base

What the other Torchsnap host crates share, and nothing they could not
share: error plumbing, calls whose failure does not matter, panic marks,
path resolution, unicode helpers, the app directories, bounded file reads,
the async runtime handle and the recurring-work service. The crate depends
on no other Torchsnap host crate. Its only Torchsnap dependency is `torchsnap-gadget-manifest`, whose
rules `paths` and `error` build on.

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
