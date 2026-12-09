# 75. Take GPUI from its crates.io releases and open windows on a later turn

Date: 2026-12-09

## Status

Accepted

Amends [2. Open windows through a registry that presents, fades and closes them by kind](0002-open-windows-through-a-registry-that-presents-fades-and-closes-them-by-kind.md)

Amends [33. Build the UI in GPUI and split the host into crates with a fixed layering](0033-build-the-ui-in-gpui-and-split-the-host-into-crates-with-a-fixed-layering.md)

## Context

Torchsnap took GPUI from a git revision of Zed's repository. On
2026-12-09 GPUI moved to a repository of its own,
`zed-industries/gpui`, and published release 0.3.0 of all its crates to
crates.io under Apache-2.0. The crates pin each other with `=0.3.0`.
Several were renamed: `gpui_apple` is `gpui_platform_apple`, `gpui_wgpu`
is `gpui_renderer_wgpu`.

Since Zed PR #66285, which 0.3.0 contains, window creation is
asynchronous. `App::open_window` returns a
`Task<Result<WindowHandle<V>>>` and takes a `'static` build closure. The
task runs on a later turn of the foreground executor. Dropping it before
it runs creates no window; once it has run, no drop removes the window.
GPUI has no helper for a window of which at most one may exist: a caller
that opens it again while it is being created gets a second window.

The registry of ADR 2 inserted the window, presented it and returned
from `registry::open` within the call.

## Decision

The GPUI crates come from their crates.io releases, all at one version,
listed once in `[workspace.dependencies]` of the root `Cargo.toml`. A
fix that only GPUI's `main` branch has goes in through
`[patch.crates-io]` for all GPUI crates together. GPUI is not patched or
forked to open windows synchronously.

The registry keeps a third state per window id beside the open and the
closing window: the opening one, at most one per id.

- `registry::open` of a window that does not exist asks GPUI for it and
  returns once the request is taken. Errors known at once
  (`NotRegistered`, `Unavailable`, `WrongRequest`) are returned. A
  failure later on is logged.
- The build closure puts the window into the registry in the update that
  creates it, so no window exists that the registry does not know.
- The presentation (activating, the panel show, the counts) runs in a
  continuation after the creation, as long as the window is still the
  open one of its id.
- An open of an id that is opening creates no second window. The latest
  such request wins and is applied to the window through `open` once it
  exists.
- A close of an id that is opening drops GPUI's creation task before it
  runs, so no window appears. A close between the creation and the
  continuation closes the window and drops the pending request.
- `registry::open_then` calls back with the outcome once the window is
  shown or the open failed. The control command `window.open` answers
  through it, for every window: once the window is shown, `-1` when it
  was closed before it existed, `-3` when GPUI could not create it or
  the launcher's show was refused.

What this amends:

- ADR 2: `registry::open` no longer answers once the show is scheduled,
  and `window.open` for the launcher no longer answers before the show.
- ADR 33: GPUI is not pinned to a Zed git revision. Its version, set
  once in the root `Cargo.toml`, follows GPUI's crates.io releases.

## Consequences

- `Cargo.lock` holds no git source; wgpu and naga come as 31.0.1 from
  crates.io.
- `registry::open` returns before the window exists. Code that needs the
  window waits through `open_then`, such as the shortcut view the
  launcher opens.
- Tests open windows through `shell::testing::open`, which runs the
  executor until it parks.
- The control thread waits for `window.open` through
  `MainThread::ask_deferred`. After its 2 s timeout it answers `-4`,
  and the window may still open.
- While the launcher is being created it is not visible to the session:
  a hide or dismiss in that turn does nothing and the launcher appears,
  and a second hotkey press shows it instead of toggling it off.
- When the welcome window's creation fails after `welcome::maybe_open`
  got `Ok`, the welcome stays pending, and the first automatic update
  check waits until the next start.
