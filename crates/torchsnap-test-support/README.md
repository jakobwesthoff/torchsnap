# torchsnap-test-support

This crate holds test helpers that more than one Torchsnap crate needs. It
depends on no other Torchsnap crate, so every crate can use it in its
tests. You'll end up here when a test needs to read log records, make a
file operation fail, or share a compiled gadget with other tests.

## How it fits together

Only tests use this crate. A crate lists it under `[dev-dependencies]`,
never under `[dependencies]`, and the architecture test fails when a normal
dependency names it.

```toml
[dev-dependencies]
torchsnap-test-support = { path = "../torchsnap-test-support" }
```

The crate has four helpers.

`log_capture` lets a test assert on the log records its code wrote. A
process has one logger, and the test harness runs tests in parallel
threads. So `capture` installs one logger for the whole test binary and
hands each test only the records its own thread logged. The logger keeps
records whose target starts with `torchsnap_` and drops the rest, since
wasmtime emits trace records by the million while a test compiles a
component.

```rust
let records = torchsnap_test_support::log_capture::capture(|| {
    assert_eq!(rig.machine.install(Some("0.12.0")), InstallOutcome::Failed);
});
assert_eq!(records[0].level, log::Level::Error);
assert_eq!(records[0].threads, ["update:0.12.0"]);
```

A captured record also carries its target, its message and the gadget it
names.

`ReadOnlyDir` makes a directory read-only while it lives, so a test can
make a delete fail. When it's dropped, it makes the directory writable
again, so the temporary directory can still be removed. It exists on Unix
only.

`compile_cache::dir_for` lets the tests of gadget bridges share compiled
gadgets. A bridge compiles its gadget's WASM on first use and writes the
result to a cache directory. Without this helper, every test would compile
the same fixture again into a directory of its own. `dir_for` hands out one
directory per WASM content, below the target directory, and runs your
closure once per process to compile the content into it.

`stack_serial` is a lock for tests that resolve a console stack or expect a
capture of one. A resolution in another test would make the capture
decline.

## Making a change

A new helper belongs here only if it needs no types of another Torchsnap
crate. A helper that does goes behind a `test-support` feature of the crate
that owns the types, as `torchsnap-base` and `torchsnap-storage` do. Only
dev-dependencies may turn such a feature on. `just lint` checks that for
the crates listed in `lint-workspace-test-features` in
`just/workspace.just`.

## Further reading

- The rule that keeps this crate a dev-dependency is
  `test_support_users` in
  [`tests/architecture/dependencies.rs`](../torchsnap-architecture/tests/architecture/dependencies.rs)
  of `torchsnap-architecture`.
