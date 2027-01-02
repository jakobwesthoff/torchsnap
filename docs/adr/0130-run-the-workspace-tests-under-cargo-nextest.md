# 130. Run the workspace tests under cargo-nextest

Date: 2026-11-25

## Status

Accepted

## Context

The crates of the app form one Cargo workspace. Cargo builds their tests
into many executables and runs these one after the other. Only the tests
inside one executable run side by side.

cargo-nextest is another program that runs the tests of a Cargo project. It
runs the tests of all executables side by side and starts a process for each
test. We measured both on a Linux machine with four cores, where everything
was built already. `cargo test` took 80 s for all tests and nextest 67 s.

nextest can also select tests by crate, for example those of a crate and of
all crates that depend on it. After a change in `torchsnap-app`, a run of
just those took 106 s with the build, and a run of everything with
`cargo test` took 174 s.

## Decision

The tests of the workspace run under cargo-nextest. `just test-workspace`
runs all of them, and `just test-affected <crate>` those of a crate and the
crates that depend on it. nextest can't run the tests in doc comments, so
`just test-workspace` runs these with Cargo afterwards.

Recipes that run a single test executable, such as `just test-unit`, stay
with Cargo, as nextest brings nothing there.

Our recipes start nextest through the script `tools/nextest`. It is needed
because of kache, a compiler cache that some machines use. kache can also
start test programs, and it makes each of them wait for its turn on the
machine. nextest starts a process for every test, so all tests together took
263 s that way. The script leaves kache out of the start of tests. Without
kache it changes nothing.

## Consequences

- cargo-nextest has to be installed to run the tests. `just install` does
  that.
- Each test runs in a process of its own. It can't rely on what another test
  left behind, and a lock in memory does not keep two tests apart.
