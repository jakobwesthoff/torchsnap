# 79. Hold the rules on blocking, printing and unwrapping with lints

Date: 2026-10-23

## Status

Accepted

## Context

Some calls compile and pass the tests, but do harm in the running app. All
windows are drawn on one thread, the main thread. A function that sleeps or
waits for another program there freezes every window until it returns.
Output with `println!` goes past the log, so nobody finds it in the
developer console or in the log file. And a failed `unwrap()` ends in a
panic that does not say why the code expected a value.

## Decision

**Lints refuse these calls, so they fail the check of a change instead of
waiting for a reviewer.** The rules hold in the crates around the user
interface and the operating system, such as `torchsnap-app`, `torchsnap-ui`
and `torchsnap-platform`:

- **No call that blocks its thread**, such as `std::thread::sleep` or
  waiting for a process. In the app, work that takes its time runs on a pool
  (ADR 94). Code of the windows and their components that waits for time
  to pass uses a timer of GPUI, the UI framework, which a test can move
  forward.
- **No output past the log.** Code writes records with the `log` crate, so
  that they reach the console and the log file and follow the chosen level.
- **No `unwrap()`.** `expect()` takes its place, with the reason why it
  cannot fail.

Clippy, the linter of Rust, checks the rules. Each of these crates has a
`clippy.toml` that lists the banned calls with the reason. Clippy knows
which function a call means, so another name for it does not get past the
ban. The same file holds bans that other ADRs decide, such as the one on
closing a window past the window registry (ADR 2). The ban on `unwrap()` is
the lint `unwrap_used` in the `Cargo.toml` of the crate.

**An exception is written down where it is made**, as
`#[expect(..., reason = "...")]` and never as an `#[allow]`.

## Consequences

- Some places have to block, for example the platform code that waits for a
  program of the system. Each of them has its `#[expect]`.
- The crates of the host logic have no ban on blocking calls. For output,
  the architecture test covers them too, as a build script or an example may
  print and Clippy cannot tell them apart from the rest of a crate.
- `docs/development.md` lists all lints, in its section "Lints".
