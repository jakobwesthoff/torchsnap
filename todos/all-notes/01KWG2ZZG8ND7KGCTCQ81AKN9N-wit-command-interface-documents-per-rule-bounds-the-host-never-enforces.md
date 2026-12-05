---
title: "WIT command interface documents per-rule bounds the host never enforces"
kind: docs
component: gadget-sdk
status: blocked
---
# WIT command interface documents per-rule bounds the host never enforces

The `command-options` record in the WIT contract, which gadget authors read, promises per-rule limits that the host does not enforce. The docs for `stdin`, `timeout-ms` and `max-output-bytes` each claim a per-rule override the host ignores. Per the host-side todo, the per-rule fields are parsed and then dropped at rule compilation. The docs must match whichever way that host todo is resolved, so this one waits for it.

## Problem

The record lives in the type-only `command-types` interface of `torchsnap:host` (`gadgets/gadget-sdk/wit/deps/host/host.wit`). Step R3 removes the blocking `command.run` beside it, and `requests.start-command` takes the record from then on. Its field docs (checked 2026-11-20 on R3's branch `rw-r3async`):

- `stdin`: "Bounded by the host `max-stdin-bytes` ceiling and the per-rule `max-stdin-bytes` override if declared."
- `timeout-ms`: "Bounded by the host default and the per-rule `timeout-ms-max` override if declared."
- `max-output-bytes`: "Bounded by the host default and per-rule `max-output-bytes`."

The host todo in Relations establishes that the per-rule `timeout-ms-max`, `max-output-bytes` and `max-stdin-bytes` are parsed but dropped, that only the global ceilings apply (`MAX_COMMAND_TIMEOUT_MS` 60 s and `MAX_COMMAND_OUTPUT_BYTES` 64 MiB in `crates/torchsnap-core/src/caps/command.rs`), and that the host has no `max-stdin-bytes` ceiling of that name at all.

The WIT file is the contract gadget authors read (it also feeds the SDK's rustdoc via wit-bindgen), so the inaccuracy propagates further than the manifest-parser comments the host todo covers.

Verified-accurate claims in the same doc block (no action needed): the default cwd is an empty directory created per call (`SpawnDirs` in `crates/torchsnap-core/src/caps/command.rs`), and manifest-time rule overlap rejection exists (`detect_command_rule_overlap` in `crates/torchsnap-core/src/wasm/manifest/permissions/command.rs`).

## Suggested fix

Whichever way the host todo is resolved (enforce the per-rule fields or delete them), update the three field docs here in the same change. If enforcement is chosen, also document the global ceilings in the WIT so the contract is complete in one place.

## Relations

- Depends on: [Per-rule command limits for timeout, output and stdin are parsed but never enforced](01KWG1AJRVFSMXYJMM7BVCS04B-per-rule-command-limits-for-timeout-output-and-stdin-are-parsed-but.md), the host side, whose choice between enforcing and deleting the fields sets the wording here
