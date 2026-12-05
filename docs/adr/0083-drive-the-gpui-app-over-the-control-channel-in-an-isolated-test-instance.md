# 83. Drive the GPUI app over the control channel in an isolated test instance

Date: 2026-11-15

## Status

Accepted

Amends [69. Ask the launcher frontend for its state through the control channel](0069-ask-the-launcher-frontend-for-its-state-through-the-control-channel.md)

## Context

The benches and the integration tests of the GPUI build need to start the
binary, show windows, read their state and take pictures of them, with no
person at the keyboard and without touching the profile of the person
running them. Today's control methods (`status`, `show`, `hide`, `toggle`,
`dismiss`, `query`, `snapshot`, `windows`, `info`) only know the launcher.
The profile directory has no override, the control socket sits in the data
directory, and a Unix socket path holds 104 bytes while a temporary profile
path is longer. Two instances of an update restart can overlap, and the
older one removed the socket path on quit whatever file lay there.

GPUI renders a window to an image only in a build with its `test-support`
feature. The window it renders is the window's own, not a capture of the
screen.

## Decision

Control methods. The list of the architecture (section 9.1) is the
contract: the launcher methods keep their names and reply shapes,
`status` gains `shownCount` (how often the launcher was shown since start),
and `window.open {id, params?}`, `window.close {id}`, `window.snapshot
{id}` and `window.screenshot {id, path}` address any window of the
registry by its label or lower-case name. `window.snapshot` for the
launcher and `snapshot` read the same function, the window's
`WindowSpec::snapshot_in_window`. A host adds methods of its own through
`ControlHost::command`, which the server asks for a name it does not know;
the update model registers `update.check`, `update.install` and
`update.status` that way. `ready` is `false` until the launcher window is
registered.

Isolation. `TORCHSNAP_PROFILE_DIR` (absolute) moves every directory of
`AppDirs` below it. With it set, the control and single-instance sockets
live in `ts-<hash>/` below the user's temporary directory (the system's
`_CS_DARWIN_USER_TEMP_DIR`, which only that user can enter), the hash
being FNV-1a of the profile path. Without it they stay in the data
directory unless that path plus the control server's private directory
would exceed 103 bytes; then they move to the same kind of directory,
hashed from the data directory path. One profile's sockets share the
temporary-directory choice: it is made once, from the longest socket. When
the system names no user temporary directory, or its path leaves no room,
both sockets use `/tmp/torchsnap-<uid>-<hash>/`. The platform crate owns
the rule for both sockets. A short directory that exists is used only when
it is a real directory, not a symbolic link, owned by the user, with no
group or other access. The control server prepares its directory again
before it binds a socket file that went missing. A process that forwards a
launch to the primary sends nothing when the primary's user is not its
own. `TORCHSNAP_TEST_INSTANCE` turns the control channel on and registers
no global shortcut, and the app refuses it without a profile override
before it opens the settings.

Socket lifetime. A starting server binds over a socket that still answers,
since the single-instance guard has already made this process the primary.
A server removes its socket file on stop only if the file is still the one
it bound (device and inode). A running server checks every two seconds
that the file exists and binds it again when it is missing. A file that is
there but is not its own is left alone. A bind failure is logged as an
error.

Screenshots. The app has a Cargo feature `window-screenshot` that turns on
`gpui/test-support` and `gpui_platform/test-support`. Only a build with it
answers `window.screenshot`; every other build answers error `-1` naming
the feature. No default feature and no normal dependency of any crate
enables it, `tests/architecture.rs` checks that, and only the
`test-control` recipe builds with it. The documentation's screenshots are
taken from such a build.

Integration test. `crates/torchsnap-app/tests/control.rs` runs the built
binary on a temporary profile. Its tests are `#[ignore]`d and run through
`just test-control`, which holds a lock directory in `/tmp` so that one
machine runs one at a time.

## Consequences

- Test instances show a launcher panel and a status item on the real
  screen when a test opens them. They take no global shortcut.
- The binary of `just test-control` is not the release binary: it contains
  GPUI's test platform code.
- `docs/control-api.md` documents the methods, the variables and the
  socket takeover.
- The Tauri host implements `ControlHost` itself and keeps the trait's
  defaults for the `window.*` methods, so it answers them with an error,
  and it reports no `shownCount`.
