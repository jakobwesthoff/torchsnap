---
title: "Treat an import without its capability in one way"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [cleanup, simplification, capabilities, error-handling]
---
# Treat an import without its capability in one way

A WASM gadget cannot start when it imports a gated interface its manifest has no permission for. The host's imports nevertheless handle the missing capability again, and in five different ways. Two reviewers in the cleanup review of 2026-12-26 found this independently. It was read in the code and not tried.

## Today

`interface_gate.rs` in `crates/torchsnap-gadget-runtime/src` refuses such a gadget before any of its code runs (ADR 26). It names the eight gated interfaces twice, in the list `GATED` and in the match of `is_provisioned`, and a test keeps the two in step.

Behind the gate, in `src/runtime/host/`:

| Import | Without its capability |
|---|---|
| `opener`, `clipboard`, `path-resolver` | the accessor of `ProvisionedCaps` panics |
| `filesystem`: read, metadata, open a reader, pick a file | a console record and `Denied` |
| `filesystem`: `exists` | answers `false` without a word |
| `http`, `command`, start of `website-metadata` | `debug_assert!(false)`, a record and `Other` |
| `website-metadata`: `lookup` | a record and `Other`, without the assert |

So a reader cannot tell whether the case can happen. It cannot: a teardown releases the database and the open readers but does not take the `ProvisionedCaps` away.

## To decide

1. **The accessors everywhere (recommended).** The gate is the check; behind it the code says `caps.filesystem()` and a missing capability is a bug of the host. The branches, their constants (`NO_PERMISSION`, `NO_ORIGINS`, `NO_RULES`, `NOT_DECLARED`) and four tests that build an instance past the gate go. The five accessors that carry `#[allow(dead_code)]` get their callers.
   The price: if the gate ever had a gap, the import would panic. A panic inside an import poisons the gadget's store, and one in a direct search ends the search of all gadgets, until the two todos below are done.
2. **One error everywhere.** Each import records the case and answers its interface's error, through one helper. No panic, but branches that never run stay in every import, with their texts and tests.

I recommend 1, because one check that always runs is easier to trust than one repeated in every import. Do it after the panic todos if the price seems too high.

In both cases, write the gated interfaces once:

```rust
const GATED: &[(&str, fn(&ProvisionedCaps) -> bool)] = &[
    ("clipboard", |caps| caps.clipboard.is_some()),
    // ...
];
```

`classify` and `is_provisioned` read this table, and the test that compares the two lists goes.

## Watch out for

- `connection` in `runtime/host/sql.rs` is another case. The database opens when the gadget starts and can be gone, so its error stays.
- `settings` and `frecency` need no permission and always have their capability.
- The tests that pin the refusals are three in `fs_tests.rs` (`a_gadget_without_the_capability_is_denied_as_before...` and its neighbours) and `a_gadget_without_the_permission_is_denied_as_before...` in `website_metadata_tests.rs`. The tests of the gate in `interface_gate_tests.rs` are what must stay green.

Best argument against it: this is a security boundary, and a second refusal behind the first costs little.

Effort: small.

## Relations

- Relates to: [Remove the code that only `#[allow(dead_code)]` keeps alive](01M8MJT4T2TVB1QS3KVK4AC97Q-remove-the-code-that-only-allow-dead-code-keeps-alive.md), which would delete the five accessors that option 1 uses
- Relates to: [Mutex-poisoning `expect`s turn one panic into a permanent cascade](01KWFZ4KKAQ7SPWNM2NCKET1GE-mutex-poisoning-expect-s-turn-one-panic-into-a-permanent-cascade.md)
- Relates to: [Keep a panicking gadget from aborting the whole search and execute pipeline](01KWG1PH0QCDQTARA5JCW7ABYK-keep-a-panicking-gadget-from-aborting-the-whole-search-and-execute.md)
