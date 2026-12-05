---
title: "Add an SDK helper that lists the frecency keys of a view"
kind: improvement
component: gadget-sdk
origin: implementation
tags: [api-design]
---
# Add an SDK helper that lists the frecency keys of a view

A gadget that wants its own frecency history for a view has to know the key format the host writes. With `RECORD_FRECENCY` the host records a view item under `view:<view>:<key>` (`crates/torchsnap-core/src/gadget_host.rs`, `view_frecency_key`), not under the bare item key. The emoji picker in part D1 of step U5 of the GPUI rewrite (on its own branch, not yet on `gpui-rewrite`) hard-codes `view:picker:<emoji>`, maps that form and bare `<emoji>` ids (history from the older search rows) to the emoji, sums their scores, and pins the format with a test. Found in the review of the D1 plan (finding S1, 2026-11-21).

## Problem

Architecture section 12.3 of the gadget UI rebuild (the run's `plans/gadget-ui2/architecture.md`, not in this repository) says "the host records the cell's key". That is wrong on the format: the recorded key is `view:<view>:<key>`. Every gadget that reads its history back would copy the picker's parsing, and a change of the host's format would break each of them silently.

## Goal

A helper in `gadgets/gadget-sdk/` that returns a view's frecency entries by item key, so a gadget never builds or parses `view:<view>:` itself. The emoji picker then drops its own parsing and the test that pins the host's format.

## Done when

- The helper exists with tests, including the legacy bare-key entries the picker handles today.
- The emoji picker uses it.
- Architecture 12.3 states the recorded key format, or points at the helper.
