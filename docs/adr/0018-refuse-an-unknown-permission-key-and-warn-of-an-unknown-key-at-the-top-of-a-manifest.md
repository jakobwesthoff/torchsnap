# 18. Refuse an unknown permission key and warn of an unknown key at the top of a manifest

Date: 2026-03-27

## Status

Accepted

## Context

Every gadget has a file `manifest.toml` that describes it in TOML, as keys
and tables. The table `[gadget]` has its id and its version, for example,
and the table `[permissions]` lists what the gadget may do on the system.

An author can misspell a key in this file. If Torchsnap ignored every key it
does not know, nobody would notice. A misspelt permission would mean that
the gadget simply does not have it.

## Decision

**An unknown key in `[permissions]` refuses the manifest**, and so the
gadget does not load. The error names the key. This also holds for the
tables inside `[permissions]` and for the rules that allow a gadget to run a
command.

**An unknown key at the top of the manifest or in `[gadget]` only causes a
warning.** The gadget loads, and the host, the part of Torchsnap that runs
the gadgets, ignores the key. It writes one warning for each such key to the
gadget's records in the developer console. The test harness of the gadget
SDK prints the same warnings, so an author sees them in a test run too.

Some of these keys refuse the manifest as well, such as the tables
`[schedules]` and `[[tasks]]`. They look like a way to declare work at
regular times, which a gadget can only start from its code (ADR 137). With
only a warning, such a gadget would load and never do that work.

**A manifest for another version of the gadget API is not checked for
unknown keys.** It may use tables that this Torchsnap can't know. So the
host reads only its `[gadget]` table, which is enough to tell the user that
the versions don't fit (ADR 64).

## Consequences

- An installed gadget with an unknown permission key no longer loads. The
  Gadgets page of the settings then shows what is wrong and offers to
  uninstall the gadget. A user who installs a corrected version over it
  instead keeps the gadget's data.
- Neither rule covers every table. A misspelt key in `[storage]`, for
  example, is ignored without a word, while `[query]` and `[settings-page]`
  refuse one.
