# app-torchsnap-awake

Keeps the Mac awake from the launcher.

## What it does

The gadget answers the keywords `awake` and `amphetamine` and lets the
user start or stop a session that prevents sleep. It drives Amphetamine
through AppleScript, so it loads on macOS only. Without Amphetamine
installed, it stays silent and adds no entries. It probes for the backend
once, when the gadget is enabled.

## What it uses

- Entry point: `src/lib.rs`, with `define_gadget!(AwakeGadget)`. The
  keyword matching is in `src/query.rs` and the Amphetamine backend in
  `src/backend/`.
- Permissions in `manifest.toml`: `app-icons` to show Amphetamine's own
  icon, read access to `/Applications/Amphetamine.app/Contents/Info.plist`
  for the availability probe, and one `command` rule that allows
  `osascript -e` with the three scripts the backend emits.
- Tests: `src/tests.rs` and `src/query_tests.rs`. The `manifest` module
  in `src/backend/amphetamine_tests.rs` checks that the command rule
  accepts exactly the scripts the backend emits.
