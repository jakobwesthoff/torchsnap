# 82. Keep command rules out of all of Torchsnap's own directories

Date: 2026-12-11

## Status

Accepted

Amends [21. Run commands only as the manifest rules grant, bind them to what the install review shows and resolve the program at each call](0021-run-commands-only-as-the-manifest-rules-grant-bind-them-to-what-the-install-review-shows-and-resolve-the-program-at-each-call.md)

Amended by [87. Run gadget programs on Linux with a per-system command profile](0087-run-gadget-programs-on-linux-with-a-per-system-command-profile.md)

## Context

ADR 21 keeps a command rule, and every path a call passes, away from
the areas a gadget can write: the app data directory and the gadget's
own package. The app data directory is not the only directory that
holds files gadgets decide. The cache directory holds the icon cache
that gadgets write into, and the log directory holds the log file, to
which a release build writes gadget records. On macOS these are
`~/Library/Caches/app.torchsnap` and `~/Library/Logs/Torchsnap`, both
outside `~/Library/Application Support/app.torchsnap`, so the check of
ADR 21 did not cover them.

## Decision

**The areas a gadget can write are all of Torchsnap's own directories
and the gadget's own package.** `AppDirs::own_dirs` in `torchsnap-base`
lists the own directories: the app data directory, the app cache
directory and the log directory. `settings.json` lies in the app data
directory, so it needs no entry of its own. `config_dir` and `data_dir`
are not in the list: they are the system's roots, which every app
shares.

| | macOS | With `TORCHSNAP_PROFILE_DIR` |
| --- | --- | --- |
| Data | `~/Library/Application Support/app.torchsnap` | `<profile>/data/app.torchsnap` |
| Cache | `~/Library/Caches/app.torchsnap` | `<profile>/cache/app.torchsnap` |
| Logs | `~/Library/Logs/Torchsnap` | `<profile>/logs` |

The command capability takes the list from the host and no longer
derives the app data directory from the gadget's data directory. When a
gadget loads, the list comes from `HostServices::own_dirs`; for the
install review, from `QueueContext::own_dirs`. Both are
`AppDirs::own_dirs` in the app.

Every check of ADR 21 runs against each own directory. A rule's `cwd`
root, its `path-under` roots and the absolute paths in its fixed values
may not lie in one. A call's working directory and the paths it passes
for `path-under` arguments and environment values may neither lie in
one nor contain one.

The exception for the gadget's own package stays as ADR 21 has it,
wherever the package lies: an argument may name a file of the package,
a working directory or an environment value may not.

A refusal names the area by what it holds: "Torchsnap's data folder",
"Torchsnap's cache folder" or "Torchsnap's log folder", followed by its
path, or the gadget's package.

## Consequences

- On macOS, `~/Library/Caches` and `~/Library/Logs` contain an own
  directory, so neither can be a call's working directory or a
  `path-under` value, in addition to the directories ADR 21 lists.
- A gadget whose rule points into the cache or log directory is refused
  in the install review, and an installed one fails to load.
- A directory added to `AppDirs::own_dirs` is covered by every command
  check without a change to the checks. A new kind of own directory
  needs a name in `describe_area_near`, whose match over the kinds of
  `OwnDir` does not compile without one.
- Every implementation of `HostServices` answers `own_dirs`.
