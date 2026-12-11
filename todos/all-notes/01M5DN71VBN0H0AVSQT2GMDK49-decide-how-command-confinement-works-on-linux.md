---
title: "Decide how command confinement works on Linux"
kind: feature
component: gadget-host
status: needs-discussion
origin: implementation
tags: [security, capabilities, linux]
---
# Decide how command confinement works on Linux

The confinement of gadget command grants (ADR 0021, implemented on macOS) is built from macOS-specific values. Linux needs its own values, or the command capability stays unavailable there. The first Linux release takes the second way (see Decisions), and the port of the rules follows soon after with its own design discussion; this todo records what that discussion has to settle. The Windows part moved to its own todo on 2026-12-11. Code comments at each macOS-specific place cite this todo: `crates/torchsnap-gadget-services/src/caps/command.rs` (`COMMAND_PATH`, the locale keys, the per-spawn directory), `crates/torchsnap-gadget-services/src/gadget_source/path_safety.rs` and `gadgets/gadget-manifest/src/permissions/command.rs`, and ADR 0021. ADR 0021 adds that a bare binary name is looked up on the fixed `PATH` at every spawn. Checked on 2026-11-20; R3 moved the command run into a request (`CommandCap::start`) and changed none of these values.

## Decisions

- 2026-12-11, maintainer: the first Linux release turns the `command` capability off on Linux and rejects a gadget with command rules, with a clear reason shown to the user.
- 2026-12-11, maintainer: porting the rules to Linux follows soon after that release and gets its own design discussion.
- 2026-12-11, maintainer: no OS sandbox such as bubblewrap or Landlock is wanted, on either system, because the user sees and accepts what a gadget may do.

## What is macOS-specific, for Linux

- The fixed `PATH` for spawned programs: `/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin` (Homebrew's prefix, the BSD layout).
- The inherited locale set, including `__CF_USER_TEXT_ENCODING`, which only exists on macOS.
- The hard-rejected env keys already cover `LD_*` next to `DYLD_*`.
- The area the gadget may write (the app data directory and its layout). On macOS it holds `settings.json`, which keeps values gadgets set; on Linux `settings.json` lies in `~/.config/app.torchsnap` (ADR 0077), outside that area.
- The path checks compare case-insensitively, as APFS does; a Linux file system is case-sensitive.
- Binary resolution: a bare `binary` name is looked up on the macOS paths. Since ADR 0021 the host resolves the program before each call and spawns the resolved file (`resolve_program` in `crates/torchsnap-gadget-services/src/caps/command.rs`).
- The opener refusal of ADR 0021 judges the resolved file by its name. On macOS the system kills a verbatim copy of `/usr/bin/open` at its start; on Linux nothing in the host stops a copy of an opener under another name.

## Open questions

- Which rules the Linux port needs, and whether it is one platform module per OS behind a trait or per-platform constants in the existing code.
- Which tests can run per platform in CI.
- Which of the seven bundled gadgets declare the `command` capability. Not checked.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
- Relates to: [Make the launcher display work on Linux](01KMH12N6QN7N3MTE2ABQP9ZQ9-make-the-launcher-display-work-on-linux.md), the other Linux port work
