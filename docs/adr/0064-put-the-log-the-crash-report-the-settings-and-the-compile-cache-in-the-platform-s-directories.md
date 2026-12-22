# 64. Put the log, the crash report, the settings and the compile cache in the platform's directories

Date: 2026-12-10

## Status

Accepted

Amends [9. Make the gadget id the one identifier of a gadget and share the manifest rules between the host and the SDK's test harness](0009-make-the-gadget-id-the-one-identifier-of-a-gadget-and-share-the-manifest-rules-between-the-host-and-the-sdk-s-test-harness.md)

Amends [17. Compile gadgets with Cranelift into a file-backed cache and instantiate them only while enabled](0017-compile-gadgets-with-cranelift-into-a-file-backed-cache-and-instantiate-them-only-while-enabled.md)

Amends [18. Distribute gadgets as archives, bundled or installed through a review queue](0018-distribute-gadgets-as-archives-bundled-or-installed-through-a-review-queue.md)

Amends [40. Write records at the chosen level to a log file in release builds](0040-write-records-at-the-chosen-level-to-a-log-file-in-release-builds.md)

## Context

`AppDirs` (`crates/torchsnap-base/src/app_dirs.rs`) takes the home,
config, data and cache directories from the `dirs` crate, which gives
the XDG directories on Linux and the macOS ones on macOS. Four files did
not follow it:

- The log directory was `~/Library/Logs/Torchsnap` on every system
  (ADR 40), so Linux wrote into a `Library` folder in the home
  directory. `dirs` has no log directory.
- `settings.json` lay in the app data directory, which on Linux is
  `~/.local/share/app.torchsnap`, not the config directory. On macOS
  both are Application Support.
- The compiled gadget code lay in `gadget-home/<id>/compile-cache` in the
  app data directory (ADR 9, ADR 17), though it is rebuilt from the
  gadget's WASM when missing.
- `crash.log` and its marker `crash.seen` lay in the app data directory.

The survey of what a first Linux release lacks
(`docs/linux-port/release-gap.md`) found these on 2026-12-10.

## Decision

- The folder below every XDG directory is `app.torchsnap`, the
  identifier the macOS directories use.
- The log directory is `~/Library/Logs/Torchsnap` on macOS and
  `<state dir>/app.torchsnap` elsewhere (`dirs::state_dir()`,
  `~/.local/state/app.torchsnap` by default on Linux). It is one
  `cfg` inside `AppDirs`.
- `settings.json` lies in the new `AppDirs::app_config_dir`,
  `<config dir>/app.torchsnap`. On macOS that is the directory the file
  was in before.
- `crash.log` and `crash.seen` lie in the log directory on every system.
- The compiled code of a gadget lies in
  `<app cache dir>/compile-cache/<id>/`
  (`torchsnap_base::app_dirs::compile_cache_dir`). The start that
  finishes an uninstall removes it together with `gadget-home/<id>/`; a
  failure keeps the uninstall marker, so the next start tries again.
- A throw-away profile (`TORCHSNAP_PROFILE_DIR`) keeps `settings.json`
  in `<profile>/config/app.torchsnap`, the log, `crash.log` and
  `crash.seen` in `<profile>/logs`, and the compiled code in
  `<profile>/cache/app.torchsnap/compile-cache`.
- No code moves old files. The CHANGELOG names the old paths a user may
  delete.

## Consequences

- On macOS, `crash.log` lies next to the log file. A `crash.log` and
  `crash.seen` an earlier version wrote, and the `compile-cache` folders
  in `gadget-home/<id>/`, stay where they are until the user deletes
  them. The first run after the update compiles the gadgets again.
- On Linux, a build from before this change kept `settings.json` in
  `~/.local/share/app.torchsnap`. That file is no longer read, so such an
  install starts on the default settings. No Linux release had shipped.
- On Linux, `settings.json` lies outside the app data directory that the
  command capability keeps a gadget's rules out of. ADR 21 records this
  for the command capability on Linux.
- On a system without a state directory (Windows), `AppDirs::resolve`
  fails. Windows is not a target.
- Tools and tests that seed a profile write `settings.json` to
  `<profile>/config/app.torchsnap`.
