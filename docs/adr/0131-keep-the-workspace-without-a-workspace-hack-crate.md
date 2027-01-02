# 131. Keep the workspace without a workspace-hack crate

Date: 2026-11-25

## Status

Accepted

## Context

A Rust crate can have optional parts, its features. Cargo turns on those
that the crates of a build ask for. If we build the whole workspace, that is
the sum of what all our crates want. If we build one crate alone, it is only
what this crate wants. Many dependencies are then compiled a second time
with other features.

This costs time and disk space. We built the whole workspace and then tested
each of our crates alone, one after the other. Cargo compiled 916 crates
again and wrote 11.17 GB. It keeps these results, so a second round compiled
nothing.

There is a known remedy, a workspace-hack crate. The tool cargo-hakari
generates a crate that turns on all features the workspace uses, and every
other crate depends on it. Then a dependency is always built the same way.

## Decision

The workspace has no workspace-hack crate. This rests on a measurement of
two variants.

With the default settings of cargo-hakari, features that only tests need get
into the app that we ship, such as GPUI's `test-support`.

The seven crates this concerns can be excluded from it. Then the app is
clean, and the first round compiles 195 crates and writes 8.65 GB. From the
second round on it saves nothing. In return it has these costs:

- The list of excluded crates has to be kept by hand, whenever a test needs
  a new feature.
- The first `cargo clippy` for a small crate in a new worktree checks 203
  crates instead of 51 and takes 15 s instead of 3 s.
- Two rules on dependencies in the architecture test fail with such a crate
  and have to change.
- cargo-hakari's own check, `cargo hakari verify`, can't be used, as it does
  not accept the excluded crates.

Most of what is still written in both variants comes from linking the test
executables, which a workspace-hack crate does not change.

## Consequences

- The first build of a single crate in a worktree compiles many dependencies
  again, once for each set of features. After that it compiles only what
  changed.
