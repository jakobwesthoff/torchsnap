# torchsnap-test-support

Test helpers that more than one Torchsnap crate needs. Only tests use it:
a crate lists it under `[dev-dependencies]`, never under `[dependencies]`,
and `tests/architecture/dependencies.rs` of `torchsnap-architecture` fails the build
if a normal dependency names it.

## How it works

A process has one logger and the test harness runs tests in parallel
threads. `log_capture` installs one logger for the whole test binary. It
keeps the records of the Torchsnap crates (targets that start with
`torchsnap_`) and hands each test only the records its own thread logged.
Records of other crates are dropped, because wasmtime emits trace records
by the million while a test compiles a component.

`ReadOnlyDir` makes a directory read-only for the length of a test, so a
test can make a delete fail. It gives the permissions back when dropped,
so the temporary directory can still be removed.

`compile_cache::dir_for` gives the tests of gadget bridges one compile-cache
directory per WASM content, under `test-compile-cache` next to the `deps`
directory of the running test executable. A bridge writes the compiled
component to its cache directory, and a directory of its own per test would
compile the same fixture into a new file each time. The caller's closure
compiles the content into the directory once per process, under a lock per
content, before the first test gets the path. A cache directory holds one
content, because a cache removes the other compiled files in its
directory.

## Getting started

1. Add the crate as a dev-dependency.

   ```toml
   [dev-dependencies]
   torchsnap-test-support = { path = "../torchsnap-test-support" }
   ```

2. Wrap the code under test in `capture` and assert on the records.

   ```rust
   use torchsnap_test_support::log_capture::capture;

   let records = capture(|| cache.cleanup("weather", &HashSet::new()));
   assert!(records.iter().any(|record| record.level == log::Level::Warn));
   ```

3. Make a failure happen by locking a directory.

   ```rust
   let _locked = torchsnap_test_support::ReadOnlyDir::new(shard);
   ```

Helpers that need types of another Torchsnap crate do not live here, since
this crate depends on none. They sit behind a `test-support` feature of
the crate that owns the types.
