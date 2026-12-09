---
title: "Measure a first start with the compile helper and Cranelift"
kind: investigation
component: gadget-host
horizon: next
origin: implementation
tags: [memory]
---
# Measure a first start with the compile helper and Cranelift

Gadgets compile in the compile helper `torchsnap-helper-compile`, one
process per compile, and with Cranelift instead of Winch (ADR 73, ADR 74).
What is left is the measurement that shows the app's memory after a first
start and the cost of the helper. Its figures go into ADR 74 (memory and
time) and ADR 73 (the helper's size) before those ADRs reach `main`; the
todo is deleted then.

## Baseline

The figures of 2026-12-08 in ADR 74, measured with Winch compiling in the
app, six bundled gadgets (calculator, emoji-picker, bangs, open-url, awake,
dictionary): on the Mac a warm idle `phys_footprint` of about 22 MB and a
cold idle about 53 MB above it; on Linux a warm idle resident memory of
61 MB and about 198 MB cold. No rebuild of 0.17.0: the candidate runs with
the same six gadgets, and the calendar only in a separate extra run.

## Method

- Builds: the release app, the headless example
  (`-p torchsnap-gadget-host --example headless`) and
  `$(tools/list-helpers --cargo-args)` in one cargo call, so
  `target/release/torchsnap-helper-compile` sits next to them and shares
  their wasmtime features.
- Harnesses: the engine-memory scripts of the GPUI rewrite logbook
  (`design/engine-memory/`), with the compiler switch removed. Linux:
  `run.py app` and `headless`. Mac: `run_mac.py`, headless only. Five
  repetitions, a fresh profile per cold run.
- Mac: the app process's `phys_footprint` at 10, 30, 35, 40, 45, 60 and
  90 s after all `.cwasm` exist, plus `phys_footprint_peak` from
  `footprint -p`, which is per process.
- Linux: per process `VmRSS`, `VmHWM` and `Pss_Anon` from `smaps_rollup`.
- Not the peaks of `/usr/bin/time`: `ru_maxrss` includes the largest reaped
  descendant on Linux and macOS, and the Mac footprint of `time -l` does
  not include descendants.
- Helper peaks: a 20 ms poller over the app's children (`pgrep -P`, then
  `VmHWM` from `/proc/<child>/status` on Linux, `ps -o rss=` on the Mac).
  Report the largest single helper and the largest sum at one time.
- Time until all gadgets are enabled (Linux log) or all `.cwasm` exist
  (Mac); user CPU; the `helper_start` step of the `gadget.compile`
  records; after ready, no helper process and no zombie left.
- Sizes: the release `torchsnap-helper-compile` on disk and compressed,
  and the app binary's growth from linking Cranelift.

## Acceptance

- Mac cold idle within 3 MB of warm (about 22 MB) and flat to 90 s.
- Linux app cold idle resident memory within about 5 MB of warm (about
  61 MB), `Pss_Anon` close to 12 MB.
- The app's cold peak near its warm peak.
- The cold time to all enabled is reported. With Cranelift it is driven
  by compile time (1.05 s on the Mac, 2.8 s on Linux, 2026-12-08); the
  helper's own cost stays under 5 %.
- One manual run on the signed bundle: `footprint` 60 s after a first
  start on an empty profile.

## Relations

- Relates to: [Compile the gadgets of a first start one at a time](01M95CHXBRZ3BBQSEHGAC49RHP-compile-the-gadgets-of-a-first-start-one-at-a-time.md), closed once these figures are in
- Relates to: [Decide whether a gadget view call does less work per keystroke](01M9BJ5A6PXFPAX6JFKJ1GKV4J-decide-whether-a-gadget-view-call-does-less-work-per-keystroke.md), option 3 (Cranelift)
