---
title: "Carry the build and gate savings found on the Linux machine over to the Mac"
kind: chore
component: project
origin: discussion
tags: [tooling, macos]
---
# Carry the build and gate savings found on the Linux machine over to the Mac

Since 2026-11-25 the rewrite is worked on from a Linux machine (Fedora, 4 cores, build output on a scratch NVMe). Jakob asked that every saving in time or disk writes found there be recorded here, so it can be applied on the Mac later. Some are in the repository and reach the Mac with the next merge, but still need a run there. Others live in the lead's gate scripts or in the machine setup and have to be redone on the Mac. Keep this list current while the work goes on on Linux.

## In the repository: check on the Mac

- One clippy pass over the workspace and the visual tests (`lint-workspace-clippy`, `check-workspace` in `just/rewrite.just`, `docs/development.md` "Lints"). On Linux the separate `--package` pass took 60 s. Check on the Mac that `just lint-workspace` stays green and measure it against the earlier 28 s warm.
- The release lint may be left out by a gate that picks steps by the diff, when no changed file names `debug_assertions`, if it runs once per round (`docs/development.md` "Lints"; Jakob, 2026-11-25). On Linux it costs 153 s cold.

- The workspace tests run under cargo-nextest (ADR 0139, `just test-workspace`, `just test-affected`, `tools/nextest`). On Linux the whole suite took 67 s instead of 80 s, and a change in the app 106 s instead of 174 s. It has not run on macOS yet. Check there that the screenshot tests still pass with one process per test: `CAPTURE_LOCK` in `crates/torchsnap-ui/src/test_support/screenshot.rs` only serializes the scenes inside one process. Also check that `tools/nextest` drops the Mac's `kache test-runner` (`CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER`), and measure against the earlier `cargo test --workspace` times.

## In the lead's gate scripts: redo for the Mac

The Mac's gates are `plans/tools/lead-gates.sh` and `plans/tools/gate-plan.py` in the logbook `~/playground/2026_11_15_torchsnap-gpui-launcher-experiment`. The Linux versions are `tools/linux-gates.sh` and `tools/measure-run.sh` in `~/playground/2026_11_25_torchsnap-rewrite-linux`.

- The release lint by the `debug_assertions` rule above: `gate-plan.py` has no such rule yet.
- A step that passed is left out while its inputs stay the same. A fingerprint is taken over the content of the step's input paths and stored after a pass, so a fix in a tool test does not rerun the Rust tests. `--full` ignores it. The Mac's gate plan picks only by the branch diff.
- Every step is measured on its own (time, bytes written per disk, swap, lowest free memory) into one table. On the Mac the write meter reads `ioreg`, the Linux one `/sys/block/*/stat`.

## In the machine setup: consider for the Mac

- Cargo's intermediate build output goes to a directory outside the worktree (`CARGO_BUILD_BUILD_DIR`, `{workspace-path-hash}` per workspace), next to kache's store on the same file system, so kache can hand out hits without a copy. On the Mac every worktree keeps it in `target.noindex`. Whether one APFS volume for build dir and store lets kache clone instead of copy is to be measured.
- The build dir on a tmpfs, with kache kept (Jakob, 2026-11-26). On Linux, six fixed rebuild scenarios took 455 s instead of 461 s and wrote 0.41 GB instead of 1.86 GB against the NVMe build dir. A cold `cargo test --workspace --no-run` took 241 s with kache and 768 s without. The tmpfs grew to 17 GB over a night of runs. On the Mac a RAM disk needs `hdiutil` and copies every kache hit across volumes (old logbook `plans/disk-writes.md`), so measure there again.

## In the way of working: apply on the Mac too

- Tests in tiers (Jakob, 2026-11-26): while developing, only the affected test (`just test-unit`, `just test-target`). Per commit, the changed crates' unit tests and clippy. The full gates once per task, with small tasks bundled. Changes to low crates bundled. No idle waiting on a run. The Torchsnap project memory `fewer-test-runs` holds it.

## To watch

- cargo's `resolver.feature-unification = "workspace"` would end the one-time rebuild of each package's feature set under `-p`. cargo 1.98.1 ignores it without `-Zfeature-unification` (tried 2026-11-26). Take it up once it is stable.

## Done when

Each item above is applied on the Mac or rejected there with a reason, and the measured numbers are noted with it.
