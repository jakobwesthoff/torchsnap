---
title: "Clean the llvm-cov target before every coverage run"
kind: bug
component: project
impact: low
origin: implementation
tags: [tooling, testing, gpui-rewrite]
---
# Clean the llvm-cov target before every coverage run

`just coverage` (`coverage-crates` in `just/quality.just`) runs
`cargo llvm-cov --workspace --no-report` and the reports on top of
whatever `target/llvm-cov-target/` already holds. On 2026-11-18 a run at
803b7e2e reported numbers that did not belong to the source: lines
95.58 % over 281,897 regions, with blank and doc-comment lines of
`crates/torchsnap-core/src/updates/location.rs` listed as missed and the
arms of `LocationProblem::message` missed although a test calls it and
ran. Right after `cargo llvm-cov clean --workspace`, the same commit
measured 95.84 % over 207,958 regions, in line with the 210,535 regions
of the previous round, and the odd lines were gone.

## Problem

Which leftover in the llvm-cov target skewed the run is not established.
Only the effect is: a measurement without a clean first can map counts
onto lines that no longer hold that code, so per-file numbers and the
missed-line list cannot be trusted.

## Suggested fix

Run `cargo llvm-cov clean --workspace` as the first line of
`coverage-crates`. It costs one instrumented rebuild per run, which the
build cache keeps short.
