---
title: "Move the host's search and shortcut state out of `torchsnap-gadget-services`"
kind: refactor
component: gadget-host
origin: review
tags: [cleanup]
---
# Move the host's search and shortcut state out of `torchsnap-gadget-services`

The module `host_api` in `torchsnap-gadget-services` is the contract between the host and its gadgets. It also holds parts that only the host uses, which makes the contract look larger than it is. One reviewer in the cleanup review of 2026-12-26 found this. The users were found by searching each crate; it was not tried.

## Today

Only `torchsnap-gadget-host` uses these in production:

- `host_api/entry_store.rs` (207 lines): `EntryStore` and `InlineUnresolved`. The contract and the runtime need only `SearchOrder` and `SearchGeneration`.
- `host_api/inline_pool.rs` (58 lines)
- `host_api/shortcuts.rs` (116 lines): `ShortcutRequest`, `ShortcutPlan`, `plan_shortcuts`, `ShortcutProblems` and `LAUNCHER_SETTINGS_KEY`. The `HostServices` trait needs `Shortcut`, and the app reads `ShortcutProblem`.
- `gadget_source/discovery.rs` (158 lines), used by `gadget_loader.rs`

ADR 33 needs no change. Its table already gives the shortcuts and the search routing to `torchsnap-gadget-host` and names none of these files.

## Proposal

Move the four to `torchsnap-gadget-host` with their tests. `SearchOrder`, `SearchGeneration`, `Shortcut` and `ShortcutProblem` stay in `host_api`. Delete `SHORTCUT_PROBLEMS_CHANGED`, which nothing reads.

## Watch out for

- The number inside `SearchGeneration` is private, and `EntryStore` makes the next one. From another crate it needs a way to do so, such as `Default` and `fn next(self) -> Self`.
- One test in the runtime's `bridge_tests.rs` creates an `EntryStore` only to get a generation. It can use the same two functions.
- The README of `torchsnap-gadget-services` and `docs/gadget-host.md` name `discovery.rs` and its crate.

Done when the workspace builds and `host_api` holds nothing that only the host uses.

Against it: no line of code goes, and the split works as it is. It is best done just before the host's `lib.rs` is split, which gives these files their neighbours.

Effort: small.

## Relations

- Relates to: [Split the gadget host's lib.rs into one file per responsibility](01KR3AKQVMTXDN037M7XJKQ820-split-the-gadget-hosts-lib-rs-into-one-file-per-responsibility.md)
