---
title: "Carry the build and gate savings found on Linux over to macOS"
kind: chore
component: project
origin: discussion
tags: [tooling, macos]
---
# Carry the build and gate savings found on Linux over to macOS

The numbers below were measured on a Linux machine (Fedora, 4 cores, build output on an NVMe disk). Every saving in time or disk writes found there is recorded here, so it can be applied on macOS later. Some are in the repository and still need a measurement on macOS. Others live in local gate scripts or in the machine setup and have to be redone on macOS. Keep this list current while the work goes on on Linux.

## In the repository: measure on macOS

- One clippy pass over the workspace and the visual tests (`lint-workspace-clippy` in `just/workspace.just`, `docs/development.md` "Lints"). On Linux the separate `--package` pass took 60 s. `just lint-workspace` is green on macOS; measure it against the earlier 28 s warm.
- The release lint may be left out by a gate that picks steps by the diff, when no changed file names `debug_assertions`, if it runs once per round (`docs/development.md` "Lints"; 2026-11-25). On Linux it costs 153 s cold.

- The slowest tests were made cheaper in two rounds on 2026-11-26 (commits 454d926f to 96700fde and 2e1063d0 to 196bc02e , both ranges on main). On Linux the suite's summed test time fell from 257 s to 152 s and nextest's wall time from 67 s to about 40 s. Several bounds were tuned for both machines from Linux numbers only: the 80-term loop-free statements (`GIVEN_UP_TERMS` in `guest_sql/tests.rs`, about 800 ms on an M4 Pro by an earlier measurement), the 120-term statement in `a_statement_past_its_call_s_limit_ends_the_call_near_the_limit`, `LONG_TICK_INTERVAL` in `epoch_tests.rs`, and the paused-clock drain tests in `caps/command/child_tests.rs`. The suite passes on macOS. Look for those tests among the slowest there.
- The gadget tool's test stub runs `cargo metadata` with `RUSTC_WRAPPER=` (`tools/cargo-torchsnap/tests/common/mod.rs`). On Linux, kache served each of cargo's rustc probes in the fresh sandbox, 0.27 s per call instead of 0.17 s. Measure the gain on macOS.
- The workspace tests run under cargo-nextest (ADR 0051, `just test-workspace`, `just test-affected`, `tools/nextest`). On Linux the whole suite took 67 s instead of 80 s, and a change in the app 106 s instead of 174 s. On macOS the suite and the screenshot tests pass under nextest (`just fullcycle` and `just test-visual`, 2026-12-09). Left: confirm there that `tools/nextest` drops the macOS `kache test-runner` (`CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER`), and measure against the earlier `cargo test --workspace` times.

## In the gate scripts: redo for macOS

The Mac's gates are the scripts `lead-gates.sh` and `gate-plan.py`, the Linux versions are `linux-gates.sh` and `measure-run.sh`. All four are attached to this todo; they are not part of the repository.

- The release lint by the `debug_assertions` rule above: `gate-plan.py` has no such rule yet.
- A step that passed is left out while its inputs stay the same. A fingerprint is taken over the content of the step's input paths and stored after a pass, so a fix in a tool test does not rerun the Rust tests. `--full` ignores it. The macOS gate plan picks only by the branch diff.
- Every step is measured on its own (time, bytes written per disk, swap, lowest free memory) into one table. On macOS the write meter reads `ioreg`, the Linux one `/sys/block/*/stat`.

## In the machine setup: consider for macOS

- Cargo's intermediate build output goes to a directory outside the worktree (`CARGO_BUILD_BUILD_DIR`, `{workspace-path-hash}` per workspace), next to kache's store on the same file system, so kache can hand out hits without a copy. On macOS every worktree keeps it in `target.noindex`. Whether one APFS volume for build dir and store lets kache clone instead of copy is to be measured.
- The build dir on a tmpfs, with kache kept (2026-11-26). On Linux, six fixed rebuild scenarios took 455 s instead of 461 s and wrote 0.41 GB instead of 1.86 GB against the NVMe build dir. A cold `cargo test --workspace --no-run` took 241 s with kache and 768 s without. The tmpfs grew to 17 GB over a night of runs, and on 2026-11-26 it filled its 24 GB during a day of test changes: 21 GB were stale test binaries, one set for each state of the code, and the build failed with "No space left on device" while 7.7 GB were swapped out. A round on a RAM disk needs the stale artifacts swept (or the workspace's build dir removed) once it nears the size. On macOS a RAM disk needs `hdiutil` and copies every kache hit across volumes (measured earlier), so measure there again.

## In the way of working: apply on macOS too

- Tests in tiers (2026-11-26): while developing, only the affected test (`just test-unit`, `just test-target`). Per commit, the changed crates' unit tests and clippy. The full gates once per task, with small tasks bundled. Changes to low crates bundled. No idle waiting on a run.

## To watch

- cargo's `resolver.feature-unification = "workspace"` would end the one-time rebuild of each package's feature set under `-p`. cargo 1.98.1 and 1.100.0 ignore it without `-Zfeature-unification` (tried 2026-11-26 and 2026-12-04). Take it up once it is stable.

## Done when

Each item above is applied on macOS or rejected there with a reason, and the measured numbers are noted with it.
