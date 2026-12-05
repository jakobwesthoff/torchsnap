---
title: "A failed gadget search writes the raw user query to the console record"
kind: bug
component: gadget-host
impact: low
origin: review
tags: [privacy]
---
# A failed gadget search writes the raw user query to the console record

When a gadget's `search` call fails, the host writes an Error record that holds the full launcher input as the field `query`. A successful search writes no record, so only failures expose the text. The record sits in the console buffer while the dev console is enabled, where file names, contact names or pasted tokens typed into the launcher can end up readable.

The first version of this todo covered the per-keystroke search span of the Tauri build. Spans are gone (ADR 0084), and a read of the logging paths on 2026-11-16 left this one record as the only place that holds the query.

## Problem

Read in the code on 2026-11-16, not reproduced. `WasmGadgetInstance::search` (`crates/torchsnap-gadget-runtime/src/runtime/instance.rs`) starts an operation with `op.field("query", query)`. It discards the operation on success and on a superseded search, so those write nothing (`a_successful_search_writes_no_record_and_a_task_writes_one_with_its_name` in `crates/torchsnap-gadget-runtime/src/runtime/mod.rs`, and `docs/api/logging-system.md`: "A successful search writes no record"). On an error it ends with `op.fail(format!("{} failed to answer a search", ...), &error)`. That Error record, target `gadget.search`, carries the query in its fields. Rechecked on R3's branch `rw-r3async` (2026-11-20).

Two parts of the original finding are fixed since `ec4515ea`: the message no longer quotes the query, and the log file never sees it, since `query` is one of the hidden field names (`is_hidden` in `crates/torchsnap-console/src/file_fields.rs`) whose value the file gets as `<hidden>`. The console ring still keeps the field's text.

Checked and without the query: the other host records of `gadget.search` (the dropped `CustomUI` and `InlineUI` warnings in `crates/torchsnap-gadget-host/src/lib.rs`, the asset-icon warnings in `crates/torchsnap-gadget-runtime/src/bridge.rs`), the `log` crate calls in core, and the log file, which hides the `query` field as above.

## Impact

The record exists only while the dev console is enabled (ADR 0084), lives in the in-memory buffer and is readable in the console window. In prefix mode the host strips the prefix, so a search for a gadget that handles secrets, passwords or URLs with tokens records exactly the typed payload on failure. Impact is low: opt-in console, in-memory, failure only.

## Suggested fix

Drop the `query` field from the operation, and record the length instead (`query_len`); or hide the field in the console record as the file does. Do not hash the query, since launcher fragments are low-entropy and a hash adds neither privacy nor debugging value. Update `docs/api/logging-system.md`, which lists the `gadget.search` Error row without saying what it carries.

Write the regression test first: a gadget whose `search` fails, a collector with the console on, and an assertion that no record's message or fields in the ring contain the query.

## Done when

- A failing search writes an Error record without the query text.
- The test above exists, fails without the change and passes with it.
