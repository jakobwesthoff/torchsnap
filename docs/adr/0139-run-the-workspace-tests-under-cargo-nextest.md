# 139. Run the workspace tests under cargo-nextest

Date: 2026-11-26

## Status

Accepted

## Context

`cargo test --workspace` runs the 58 test executables of the root
workspace one after another; only the tests inside one executable run in
parallel. On a four-core Linux machine with everything built, the whole
suite took 80 s, 75 s of it running the executables. The largest one,
gadget-runtime's unit tests (1156 tests), ran 24 s alone.

cargo-nextest runs the tests of all executables side by side, each test
as a process of its own, and selects tests by package with filtersets
such as `rdeps(<crate>)` while keeping the `--workspace` feature
resolution. Measured on the same machine on 2026-11-26, one run each:

| Run | `cargo test --workspace` | nextest |
| --- | --- | --- |
| whole suite, nothing changed | 80 s | 67 s |
| after a change in `torchsnap-app` | 174 s | 106 s (`rdeps(torchsnap-app)`, 2357 tests) |
| after a change in `torchsnap-base` | 270 s | 244 s (`rdeps(torchsnap-base)`, 6647 tests) |

These nextest figures are without a target runner. kache's
`test-runner`, set as the target runner on the machines that use kache,
paces each test binary it starts through kache's scheduler. Under nextest
that happens once per test: the whole suite took 263 s, and the
gadget-runtime executable alone 71 s against 23 s without it.

nextest runs no doctests. The workspace has one that runs (in
`torchsnap-ui`) and six that are ignored.

## Decision

`just test-workspace` runs `cargo nextest run --workspace --no-fail-fast`
and then `cargo test --workspace --doc`. `just test-affected <crate>...`
runs the tests of the named crates and of every crate that depends on
them, through `rdeps(...)`.

Both call nextest through `tools/nextest`, which unsets the target runner
variable of the host triple when it names kache's `test-runner` and
leaves any other runner as it is. Without kache the variable is not set
and nothing changes.

`just test-unit`, `just test-target` and `just test-repeat` stay on
cargo, since one test executable gains nothing from nextest.

## Consequences

- cargo-nextest is a tool the build needs: `just install` installs it
  unless one is on `PATH`, `just doctor` checks for it, and CI installs a
  prebuilt one.
- Every test runs in a process of its own. A test cannot rely on state
  another test of the same executable left behind, and a lock that keeps
  two tests apart works only within one process.
- The suite has not run under nextest on macOS yet; the macOS gates
  before the release are its first run there.
- The doctests take a cargo run of their own after nextest.
