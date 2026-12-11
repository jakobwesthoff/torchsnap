---
title: "Decide how command confinement works on Linux and Windows"
kind: feature
component: gadget-host
status: needs-discussion
origin: implementation
tags: [security, capabilities, linux, windows]
---
# Decide how command confinement works on Linux and Windows

The confinement of gadget command grants (ADR 0021, implemented on macOS) is built from macOS-specific values. Linux and Windows need their own values, or a decision that the command capability is not offered there until they exist. Whether a port is worth doing at all, and how, is open; this todo records what has to be decided. Code comments at each macOS-specific place cite this todo: `crates/torchsnap-gadget-services/src/caps/command.rs` (`COMMAND_PATH`, the locale keys, the per-spawn directory), `crates/torchsnap-gadget-services/src/gadget_source/path_safety.rs` and `gadgets/gadget-manifest/src/permissions/command.rs`, and ADR 0021. ADR 0021 adds that a bare binary name is looked up on the fixed `PATH` at every spawn. Checked on 2026-11-20; R3 moved the command run into a request (`CommandCap::start`) and changed none of these values.

## What is macOS-specific

- The fixed `PATH` for spawned programs: `/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin` (Homebrew's prefix, the BSD layout).
- The inherited locale set, including `__CF_USER_TEXT_ENCODING`, which only exists on macOS.
- The hard-rejected env keys: `DYLD_*` is the macOS loader; Linux uses `LD_*` (also rejected), Windows has neither but has its own hijack paths (`PATHEXT`, DLL search order, `COMSPEC`).
- The per-spawn `HOME`, `TMPDIR` and cwd directory: its location, the 0700 permissions and the chmod-then-remove cleanup are POSIX; Windows uses ACLs, `USERPROFILE`, `TEMP` and `TMP` instead of `HOME` and `TMPDIR`.
- The area the gadget may write (the app data directory and its layout). On macOS it holds `settings.json`, which keeps values gadgets set; on Linux `settings.json` lies in `~/.config/app.torchsnap` (ADR 0077), outside that area.
- The path checks: `/` separators, case-insensitive APFS comparison, symlinks; Windows adds drive letters, UNC paths, `\\?\` prefixes, short 8.3 names and junctions.
- Binary resolution: a bare `binary` name is looked up on macOS paths; Windows also resolves extensions through `PATHEXT`. Since ADR 0021 the host resolves the program before each call and spawns the resolved file (`resolve_program` in `crates/torchsnap-gadget-services/src/caps/command.rs`). On Windows that lookup splits `COMMAND_PATH` at `:` and ignores `PATHEXT`, so no bare name resolves, and the child's argv[0] is the canonical `\\?\` path, since the rule's name is passed as argv[0] on Unix only.
- The opener refusal of ADR 0021 judges the resolved file by its name. On macOS the system kills a verbatim copy of `/usr/bin/open` at its start; on Linux and Windows nothing in the host stops a copy of an opener under another name.
- `path_tokens` splits list values at `:`, which would cut Windows drive letters (`C:\...`).
- `cfg(unix)` code: the uid check in the sweep of stale per-spawn directories, and `make_tree_removable`, which does nothing on other platforms.

## Open questions

- Port the confinement per platform, or leave the command capability unavailable on Linux and Windows until a port exists. The first Linux release is planned, so this has to be decided for Linux before it ships; Windows ships no release today.
- If ported: one platform module per OS behind a trait, or per-platform constants in the existing code.
- Which tests can run per platform in CI.
- Which of the seven bundled gadgets declare the `command` capability. Not checked.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
- Relates to: [Make the launcher display work on Linux](01KMH12N6QN7N3MTE2ABQP9ZQ9-make-the-launcher-display-work-on-linux.md), the other Linux port work
- Relates to: [Make the launcher display work on Windows](01KMH12N6R0MQ94RWAV32ECZDM-make-the-launcher-display-work-on-windows.md), the other Windows port work
