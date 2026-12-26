---
title: "Link the integration tests of a crate into one test executable"
kind: chore
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, performance, tooling]
---
# Link the integration tests of a crate into one test executable

`torchsnap-app` has ten files under `tests/`, and cargo links each into an executable of its own against the whole app, core and wasmtime. Four of them come out at 192 MB each and hold one, one, three and twelve tests. Several say they are separate files because "the process holds one test", which nextest gives every test anyway since ADR 0051. One `tests/integration/main.rs` with the files as modules would link once.

## Finding

Sizes of the test executables of the last full gate build (the build directory of the Linux gate machine, read 2026-11-29):

| Executable | Size | Tests |
|---|---|---|
| `torchsnap_app` (unit tests) | 287 MB | 2286 |
| `crash_hook` | 192 MB | 12 |
| `console_crash_note` | 192 MB | 3 |
| `console_log_stack` | 192 MB | 1 |
| `stack_lines` | 192 MB | 1 |
| `heroicons` | 74 MB | 2 |
| `async_channels` | 47 MB | 5 |
| `keyed_state` | 46 MB | 2 |
| `control`, `single_instance_processes` | 7 MB each | 15 ignored, 5 |

`unwind_log_stack` builds on macOS only. That is about 940 MB of executables and nine link steps on Linux beside the unit tests, for 46 tests. The README ("Building and testing efficiently") measures what a link costs: after a one-file change in `torchsnap-app`, `cargo test --workspace` takes 43 s and writes 0.49 GB, almost all of it relinking these executables.

Why the files are apart, from their module docs:

- `console_log_stack.rs`, `stack_lines.rs`, `unwind_log_stack.rs`: "The process holds one test: the log file is attached once per process." And "the test lives outside the crate so that the logging code sits in a different file".
- `crash_hook.rs`, `console_crash_note.rs`, `single_instance_processes.rs`: the test executable starts itself again as a subprocess with an environment variable that selects a helper test.
- `async_channels.rs`, `keyed_state.rs`: probes of GPUI and tokio behaviour ("which lifetime does state created under an element id have?"), which use nothing of the app.
- `heroicons.rs`: a check across crates. (`link_rule.rs` went with `42e138616`, which moved link checking to `torchsnap-link`.)

`tools/cargo-torchsnap/tests/` has seven executables the same way (`build`, `bundle`, `cli`, `pack`, `real_build`, `repository_gadgets`, `sdk_api`, 15 to 25 MB each), `torchsnap-gadget-runtime/tests/` five, `torchsnap-gadget-host/tests/` three.

## Why it is worth less than it costs

One executable per file is cargo's default, not a decision. The one real reason given, one test per process, held under `cargo test`; under nextest (`just test-workspace`, `just test-affected`) every test is a process of its own whatever executable it comes from. The "different file" reason holds for a module of a shared executable as well: `tests/integration/stack_lines.rs` is still another file than the code under test. The self-starting tests need the executable's path and a test filter, which work the same in a merged executable.

## Proposal

`crates/torchsnap-app/tests/integration/main.rs` with `mod crash_hook; mod console_crash_note; ...`, as `torchsnap-architecture/tests/architecture/` and `torchsnap-ui/tests/visual/` already do. `control.rs` stays apart (it needs the `window-screenshot` binary and runs through `just test-control`). The same for `tools/cargo-torchsnap/tests/`.

Move the two probes that use nothing of the app (`async_channels`, `keyed_state`) to `torchsnap-ui`'s or a small crate's tests, or delete them if what they pinned down is settled: a probe of a dependency's behaviour is a note, and it relinks with every app change today.

What would be lost: `cargo test --test console_log_stack` by plain cargo would run several log-attaching tests in one process. `just test-target` calls plain `cargo test`; it would have to go through `tools/nextest`, or the three stack tests keep one shared small executable of their own. The names in `just test-target crash_hook` change to a filter.

## Effort and risk

Small: file moves, one `main.rs`, the self-start filters (`crash_hook` runs `current_exe` with a test name, which gets a module prefix), `docs/development.md` and the README table. Risk: a test that relied on being alone in its process under plain `cargo test`. Measure the relink after a one-line app change before and after.

## To assess

- Is plain `cargo test` on these tests still a supported way to run them, or is nextest the only runner?
- Do `async_channels` and `keyed_state` still earn their place, now that the components built on those answers have their own tests?
- The four 192 MB executables suggest the app's dev-dependencies pull core and the runtime into every integration test. Would a `tests` crate with fewer dependencies for the stack tests be smaller still?

Found by Fable in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small. Repository facts hold; the sizes come from a build directory the check did not open.
- Measure the relink after a one-line app change before and after, as proposed.
