---
title: "A bounds test may pass on a guest out-of-memory abort instead of the hostcall fuel it names"
kind: bug
component: gadget-host
origin: implementation
tags: [gpui-rewrite, testing]
---
# A bounds test may pass on a guest out-of-memory abort instead of the hostcall fuel it names

Found while investigating the SIGABRT of the full `wasm::` test run of torchsnap-core (2026-11-20). Every full `cargo test -p torchsnap-core --lib 'wasm::'` run that day printed `memory allocation of 208000000 bytes failed` once, in passing and aborting runs alike, right before `wasm::runtime::bounds_tests::a_million_aliased_titles_are_past_the_hostcall_fuel ... ok`. The line is unrelated to the abort, and its source is not traced. If the hypothesis below holds, that test passes without reaching the bound its name claims to test.

## Problem

The line is a guest's message: gadget stderr is inherited (`crates/torchsnap-core/src/wasm/engine.rs`, around lines 211-214).

Hypothesis, not verified: the `alias` query of the `bounds-gadget` fixture (`crates/torchsnap-core/tests/fixtures/bounds-gadget/src/lib.rs`, `aliased_results(1_000_000, 64 * 1024)`) collects a million result records into one `Vec`. At about 208 bytes each that is 208,000,000 bytes, which the guest's allocator cannot get under the 256 MiB memory limit (`crates/torchsnap-core/src/wasm/runtime/limits.rs`, `memory_bytes`), so the guest aborts before it returns. The test (`crates/torchsnap-core/src/wasm/runtime/bounds_tests.rs`, around 130-136) asserts only `is_guest_call_failure`, so it passes on that abort and never reaches the host's refusal to lift more than 48 MiB, which its name and its `expect_err` message ("64 GiB lifted is past 48 MiB") claim to test.

## Reproduce

    cargo test -p torchsnap-core --lib wasm::runtime::bounds_tests::a_million_aliased_titles_are_past_the_hostcall_fuel -- --exact --nocapture

Check that the line appears and which root cause the error chain names: a memory bound or an `unreachable` trap instead of the hostcall fuel.

## Suggested fix

Fewer records, so the `Vec` fits in guest memory, with the same aliased lift size, and an assertion on the hostcall-fuel cause instead of any guest call failure. Step U3 of the gadget UI plan rewrites this fixture (`aliased_titles` with `rows(...)`, still `1_000_000` titles of `64 * 1024` bytes), so check the record size on the merged fixture first.

## Done when

- The test asserts the hostcall-fuel cause and fails when the fuel check is removed.
- A full `wasm::` run no longer prints the 208000000-byte line.
