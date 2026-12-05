# 108. Report only unrecovered panics as crashes

Date: 2026-11-17

## Status

Accepted

Amends [91. Write warn and error records to a log file in release builds](0091-write-warn-and-error-records-to-a-log-file-in-release-builds.md)

## Context

The panic hook wrote `crash.log` for every panic, also for those that core
catches on purpose and survives. A recovered panic was reported as "Torchsnap
crashed" and replaced the report of a crash that had ended an earlier run.

## Decision

- The hook writes `crash.log` unless the panic is recovered. A panic is
  recovered when the thread is inside `torchsnap_core::panics::recovering`
  (used at the two places that catch panics and go on: the delivery of a
  settings change to a gadget and the settings dispatcher) or when it is on a
  thread of core's tokio runtime, known by its name. Every other thread is
  a crash, the main thread and GPUI's executor threads included.
- A second panic on a thread while a recovered one unwinds in a scope is a
  crash. The tasks and blocking jobs that core's runtime helpers spawn run
  in such a scope as well, so this holds for them. On a runtime thread
  outside a scope the rule is by name only, so a panic that ends the process
  there (a nounwind boundary) is reported as recovered.
- The hook keeps the last three panics of the process, recovered or not. A
  crash report ends with them under `panics before this one:`.
- Every panic is logged as an error record. Its line in the log file of a
  release build ends with `stack=`: the frames of the panicking code
  joined by ` | `, the frames of the panic machinery left out, at most
  40 frames and 8 KiB, cut at whole frames. The text goes through the
  text rule of ADR 101.

Amendment to ADR 91: its remark that `crash.log` covers panics now holds
for panics that end the process. The log file covers the others.

## Consequences

- A gadget that panics in its settings handler produces an error record and
  no crash report.
- A recovered panic leaves its stack in `torchsnap.log`.
