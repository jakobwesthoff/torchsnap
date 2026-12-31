# 66. Decide the single instance by a lifetime lock and keep its sockets in one run directory

Date: 2026-12-10

## Status

Accepted

Amends [32. Drive the GPUI app over the control channel in an isolated test instance](0032-drive-the-gpui-app-over-the-control-channel-in-an-isolated-test-instance.md)

Amended by [75. Watch and write the clipboard of macOS and Linux through one platform service](0075-watch-and-write-the-clipboard-of-macos-and-linux-through-one-platform-service.md): `--trigger <gadget id>/<shortcut id>` runs a gadget's shortcut, as a fourth outcome of a launch.

## Context

The single instance guard ran on macOS only. On Linux a second start ran a second app.

On macOS, whoever bound the single-instance socket was the primary. A later start pinged the socket to learn whether its owner was alive, dead or silent, counted a refused connection as dead only after three refusals in a row, and took a silent owner's endpoint over after five seconds. A lock file was held only while the role was decided.

The sockets lived in the data directory while their paths fit a socket address, and otherwise in a hashed directory below the user's temporary directory or `/tmp`, which the app checked for owner, type and access (ADR 32). A test profile always used the hashed directory. macOS's `dirhelper` removes files older than three days from the user's temporary directory.

## Decision

The lock. The primary is the process that holds `instance.lock` (`File::try_lock`). It keeps the file open until it exits, and the kernel frees the lock when the process dies. A start that finds the lock free removes a leftover socket, binds and serves. A start that finds it held is a secondary: it connects, retrying for up to five seconds while the primary may still be about to bind, forwards its launch and exits 0. When that fails it says why on stderr and exits 1. The probe, the ping request, the three-refusal rule and the takeover of a silent primary are removed. A primary that quits stops serving, removes its socket and then frees the lock.

The run directory. `instance.lock`, the single-instance socket `instance.sock` and the control socket `control.sock` live in one directory:

- macOS: `~/Library/Application Support/app.torchsnap/run`.
- Linux: `$XDG_RUNTIME_DIR/app.torchsnap`. Without `XDG_RUNTIME_DIR` the macOS rule applies, `~/.local/share/app.torchsnap/run`.
- With `TORCHSNAP_PROFILE_DIR`: `<profile>/run`. A relative or empty profile path stops the start.

The guard creates the directory with mode 0700 and its missing parents with the usual mode. `ControlHost::prepare_socket_dir` is removed. The control crate still takes the socket path from `ControlHost::socket_path` (ADR 33).

No fallback. A socket path longer than a socket address holds (103 bytes on macOS, 107 on Linux) stops the start with a message on stderr that names the path and the limit. The user's temporary directory, `/tmp`, the hashed directories and the checks of a directory that someone else may own are removed.

The code. The guard lives in the `unix` module of `torchsnap-platform`, which macOS and Linux share. Its only per-system part is how it reads the user id of a connecting process: `getpeereid` on macOS, `SO_PEERCRED` on Linux, a private `cfg` pair with no trait of its own.

The launch. `route` reads a launch's arguments into one of three outcomes:

- Paths open as archives to install. Paths win over the flag.
- `--show-launcher` shows the launcher.
- Anything else toggles the launcher as the global shortcut does: on the welcome's last page it finishes the welcome, otherwise it toggles.

A forwarded launch does what `route` says. A first start hands its paths to the install queue, shows the launcher for `--show-launcher` in the start step after the welcome unless the welcome opened, and shows nothing for a plain start.

Not decided here: on macOS, relying on LaunchServices, which starts an app bundle once per user and hands opened files to the running copy, and dropping the forwarding for a second start of the bare binary. That stays a separate product decision.

## Consequences

- A second start next to a primary that holds the lock but does not answer exits 1 instead of starting a second instance on the same profile.
- On macOS, a user name of more than 36 bytes makes the single-instance socket path too long, and Torchsnap does not start.
- A start whose environment lacks `XDG_RUNTIME_DIR` while the running instance had it resolves another run directory and becomes a second primary.
- When the run directory or `$XDG_RUNTIME_DIR` is removed while Torchsnap runs, as at a logout that the process survives, the next start becomes a second primary.
- A build from before this decision keeps its sockets elsewhere, so it and a build from after do not see each other.
- A refused start reports only on stderr.
