---
title: "Make a public item without a production caller visible"
kind: refactor
component: project
status: needs-discussion
origin: review
tags: [cleanup, simplification, tooling]
---
# Make a public item without a production caller visible

Since the host is split into library crates, an item that another crate might use is `pub`, and the compiler never reports an unused `pub` item. Code that lost its last caller stays, together with its tests. This came up while checking the findings of the cleanup review of 2026-12-26 and is no reviewer's finding. The numbers come from a text search and are rough.

## Changes a rule

- **The rule.** AGENTS.md, "Tests and quality gates", makes every clippy warning a failure, and that is the only guard against dead code. ADR 33 splits the host logic into crates. It wanted a fixed layering that the build enforces, and says nothing about visibility.
- **What it costs today.** Clippy cannot see dead code across the crates. `SqlStorage` still has four methods with a set of tests, although the gadget database replaced them. `installed_gadget_permissions` in `torchsnap-install` is called only by its own test. `SHORTCUT_PROBLEMS_CHANGED` in `torchsnap-gadget-services`, `MatchIndices::from_graphemes` in `torchsnap-base` and `fades_out` in the app's `shell/fade.rs` have no caller at all.
- **Why change it.** Tests make such code look used, and every refactoring carries it along.
- **What is lost.** Some freedom to write a helper before its caller exists.
- **What the text would say.** In AGENTS.md: "An item is `pub` only when production code of another crate uses it. What only tests use is behind `cfg(test)` or the crate's `test-support` feature." ADR 33 needs no change, unless the check becomes part of the architecture test. Then its list of enforced rules gets one more line.

## How much there is

A script that counted names over `crates/`, `gadgets/` and `tools/` found 3451 `pub` items, and 90 whose name occurs once in production code. Of these, 48 have a `cfg`, carry `dead_code` or are in a fake or test kit. Most of the others are accessors that only tests read, such as `Collector::holds_buffer`. The search misses an item that shares its name with a used one, such as `SqlStorage::rollback_open_transaction`.

## To decide

1. **Rule only.** One sentence in AGENTS.md. It costs nothing, and nobody notices when it is broken.
2. **Rule and a search by hand.** A script in `tools/` lists the names that occur once outside tests. Somebody runs it before a release or a cleanup. No list of exceptions has to be kept.
3. **Rule and a gate.** The same search as a test in `torchsnap-architecture`, with a list of allowed names. It starts with several dozen exceptions, and a search by name has false hits and gaps.

I recommend 2. The items are few and harmless one by one, so a gate with an exception list would cost more than it saves. Before writing the script, check whether an existing cargo tool finds unused `pub` items in a workspace.

Best argument against it: this can also be left to the next cleanup review, which is how these were found.

Effort: medium.

## Relations

- Relates to: [Remove the code that only `#[allow(dead_code)]` keeps alive](01M8MJT4T2TVB1QS3KVK4AC97Q-remove-the-code-that-only-allow-dead-code-keeps-alive.md), which removes the items that carry the attribute
- Relates to: [Remove the bounded half of `SqlStorage` and keep the statement bounds with the gadget database](01MAT2912N88W7VTMB9AQB4PQ1-remove-the-bounded-half-of-sqlstorage-and-keep-the-statement-bounds.md), the largest case
