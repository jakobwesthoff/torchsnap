---
title: "Decide how command confinement works on Windows"
kind: feature
component: gadget-host
status: needs-discussion
horizon: someday
origin: discussion
tags: [security, capabilities, windows]
---
# Decide how command confinement works on Windows

The confinement of gadget command grants (ADR 0021, implemented on macOS) is built from macOS-specific values. Windows needs its own, or a decision that the `command` capability is not offered there until they exist. The maintainer split this from the Linux todo on 2026-12-11 and parked it until Windows support starts. Code comments at the macOS-specific places cite the Linux todo: `crates/torchsnap-gadget-services/src/caps/command.rs`, `crates/torchsnap-gadget-services/src/gadget_source/path_safety.rs` and `gadgets/gadget-manifest/src/permissions/command.rs`. Read in the code on 2026-12-11.

## What is macOS-specific, for Windows

- The hard-rejected env keys: `DYLD_*` and `LD_*` mean nothing on Windows, which has its own hijack paths (`PATHEXT`, DLL search order, `COMSPEC`).
- The per-spawn `HOME`, `TMPDIR` and cwd directory: the 0700 permissions and the chmod-then-remove cleanup are POSIX. Windows uses ACLs, and `USERPROFILE`, `TEMP` and `TMP` instead of `HOME` and `TMPDIR`.
- The path checks: `/` separators and a case-insensitive APFS comparison. Windows adds drive letters, UNC paths, `\\?\` prefixes, short 8.3 names and junctions.
- Binary resolution: since ADR 0021 the host resolves the program before each call (`resolve_program` in `crates/torchsnap-gadget-services/src/caps/command.rs`). On Windows that lookup splits `COMMAND_PATH` at `:` and ignores `PATHEXT`, so no bare name resolves, and the child's argv[0] is the canonical `\\?\` path, since the rule's name is passed as argv[0] on Unix only.
- `path_tokens` splits list values at `:`, which cuts a drive letter off its path (`C:\...`).
- The opener refusal of ADR 0021 judges the resolved file by its name. Nothing in the host stops a copy of an opener under another name.
- `cfg(unix)` code: the uid check in the sweep of stale per-spawn directories, and `make_tree_removable`, which does nothing on other platforms.

## Decisions

- 2026-12-11, maintainer: no OS sandbox such as bubblewrap or Landlock is wanted on either system, because the user sees and accepts what a gadget may do.

## Open questions

- Port the confinement, or leave the command capability unavailable on Windows until a port exists. The Linux todo records the first Linux release's choice.
- If ported: one platform module per OS behind a trait, or per-platform constants in the existing code.
- Which tests can run on Windows in CI.

## Revisit when

When Windows support starts.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
