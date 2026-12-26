---
title: "Split `caps/command.rs` into the capability, its directory rules and the child process"
kind: refactor
component: gadget-host
origin: review
tags: [cleanup]
---
# Split `caps/command.rs` into the capability, its directory rules and the child process

`crates/torchsnap-gadget-services/src/caps/command.rs` has 1622 lines and holds parts that share little. One reviewer in the cleanup review of 2026-12-26 found this. It was read in the code and not tried.

## Today

The file has headings for its parts already: the capability with its errors and the order of its checks; the areas a gadget can write (`WritableAreas`, `check_rule_locations`); the working directory; the directories made for each run and their sweep (`SpawnDirs`); the environment; and the child process with its time limit, its pipes and its process group. The last part, from `run_child_with_caps` to `signal_name`, is over 400 lines and knows nothing about gadgets.

## Proposal

A folder `caps/command/` with:

- `mod.rs`: `CommandCap`, options, result, errors, and `prepare` with the order of the checks
- `writable_areas.rs`
- `spawn_dirs.rs`
- `child.rs`

The tests in `command_tests.rs` (3336 lines) move along with what they test. Only moves, no change of behaviour.

`argv_matcher.rs` stays in `gadget_source`. ADR 21 names the file, and moving it gains nothing.

## Later, not in this step

For a `path-under` argument the matcher resolves the path and drops the result. `prepare` then asks `path_under_arguments` for the positions and resolves each path again. If `path-under` stays, `matches` should return the resolved arguments, so that the path that was checked is the one that is passed on. If it goes, so does this code. Wait for that decision.

Against it: the headings do part of the job, and a move makes the history harder to follow in security code.

Effort: small.

## Relations

- Relates to: [Decide whether gadgets need the command permission's path-under arguments and per-rule limits](01M8MKH7DVDYA51QBDPBWKRXHV-decide-whether-gadgets-need-the-command-permissions-path-under.md)
- Relates to: [Refuse a command call that two rules accept at run time instead of guessing rule overlap from the manifest](01M8MK4R98A788JVFC0NMA6THD-refuse-a-command-call-that-two-rules-accept-at-run-time-instead-of.md), which changes `matches`
