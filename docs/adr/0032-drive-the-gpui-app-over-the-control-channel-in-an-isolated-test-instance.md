# 32. Drive the GPUI app over the control channel in an isolated test instance

Date: 2026-10-23

## Status

Accepted

Amended by [33. Build the UI in GPUI and split the host into crates with a fixed layering](0033-build-the-ui-in-gpui-and-split-the-host-into-crates-with-a-fixed-layering.md)

Amended by [79. Decide the single instance by a lifetime lock and keep its sockets in one run directory](0079-decide-the-single-instance-by-a-lifetime-lock-and-keep-its-sockets-in-one-run-directory.md)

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
`status` gains `shown_count` (how often the launcher was shown since start),
and `window.open {id, params?}`, `window.close {id}`, `window.snapshot
{id}` and `window.screenshot {id, path}` address any window of the
registry by its label or lower-case name. `window.snapshot` for the
launcher and `snapshot` read the same function, the window's
`WindowSpec::snapshot_in_window`. A host adds methods of its own through
`ControlHost::command`, which the server asks for a name it does not know;
the update model registers `update.check`, `update.install` and
`update.status` that way. `ready` is `false` until the launcher window is
registered.

Errors. A control method that fails answers with a JSON-RPC error. The code is
`-1` when a precondition is not met (dismiss while already hidden), `-3` for an
internal failure and `-4` when the launcher did not answer in time, which a
retry can survive.

Isolation. `TORCHSNAP_PROFILE_DIR` (absolute) moves every directory of
`AppDirs` below it. With it set, the control and single-instance sockets
live in `ts-<hash>/` below the user's temporary directory (the system's
`_CS_DARWIN_USER_TEMP_DIR`), the hash being FNV-1a of the profile path.
The user's temporary directory is used only when it is a real directory
owned by the user that no one else can write to. Without the override
each socket stays in the data directory unless its path would exceed 103
bytes. For a user name over 33 bytes the endpoint moves; the control
socket moves for one over 41 bytes. A socket that moves goes to the
same kind of directory, hashed from the data directory path. The choice
between the user's temporary directory and `/tmp` is made once per
profile, from the longest socket, so a profile's short-directory sockets
share a directory. When the system names no usable temporary directory,
or its path leaves no room (more than 71 bytes with the trailing slash),
both sockets use `/tmp/torchsnap-<uid>-<hash>/`; the app logs a warning
then. Another account can create that name first, and the app then fails
to start with an error. The platform crate owns the rule for both
sockets.

A short directory that exists is used only when it is a real directory,
not a symbolic link, owned by the user, with no group or other access.
A process that forwards a launch to the primary
sends nothing when the primary's user is not its own, and says so. On
the probe at start, a socket of another user counts as silent, so a
second start takes the endpoint over after the retry window like one
whose owner stays silent. `TORCHSNAP_TEST_INSTANCE` turns the control
channel on and registers no global shortcut, and the app refuses it
without a profile override before it opens the settings.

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
enables it, `crates/torchsnap-architecture/tests/architecture/manifests.rs` checks that, and only the
`test-control` recipe builds with it. The documentation's screenshots are
taken from such a build.

Integration test. `crates/torchsnap-app/tests/control.rs` runs the built
binary on a temporary profile. Its tests are `#[ignore]`d and run through
`just test-control`, which holds a lock on a file in the per-user
temporary directory so that one machine runs one at a time.

## Consequences

- Test instances show a launcher panel and a status item on the real
  screen when a test opens them. They take no global shortcut.
- The binary of `just test-control` is not the release binary: it contains
  GPUI's test platform code.
- `docs/control-api.md` documents the methods, the variables and the
  socket takeover.
