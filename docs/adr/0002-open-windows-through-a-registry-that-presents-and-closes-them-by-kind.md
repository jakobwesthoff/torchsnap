# 2. Open windows through a registry that presents and closes them by kind

Date: 2026-03-24

## Status

Accepted

## Context

Torchsnap has the launcher and a few auxiliary windows, such as the
settings and the developer tools. Many parts of the app open them: the menu
bar icon, the app's commands, a gadget, a program on the control channel
(ADR 74). None of these should have to know how a window is built.

GPUI, the UI framework, leaves two things to the app. It does not keep a
window from being opened twice. It creates a window a moment after the
request, so a second request in between would create a second window. It
also closes a window by itself only for the close button of the system.
Cmd+W, the control channel and the quit need a way of their own, and some
windows must not close yet: the welcome window stays until it is finished.
And on every system but macOS it quits the app when the last window closes.
Torchsnap must go on then, as it waits for the next time it is called.

The windows also come to the front differently. An auxiliary window gets
the keyboard only after the app was activated. The launcher must get it
without that, so that the app the user came from stays active.

## Decision

All windows open and close through one registry,
`crates/torchsnap-app/src/shell/registry.rs`. Each kind of window describes
itself through the trait `WindowSpec` and registers once at the start. A
caller hands the registry an `OpenRequest`, which names the kind and carries
its parameters, such as the page of the settings to show.

**At most one window of each kind exists, and only while it is shown.** A
request for an open window brings that one forward. A request for a window
that is still being created is kept and applied to it once it exists. When
a window closes or the launcher hides, the registry removes the window,
which also frees its graphics memory.

**An open returns before the window exists.** It reports at once only what
it knows at once, such as a kind that is not registered. A later failure is
logged. A caller that needs the window itself uses `open_then`, which calls
back when the window is shown or could not be opened.

**The kind decides how a window comes to the front.** An auxiliary window
is centred on the screen under the cursor, and the app is activated. The
launcher is a panel: the system-specific code places and shows it
(ADR 157), and on macOS the app stays inactive. A panel that can't be placed
or shown is removed again, and the open fails.

**A window is asked before it closes.** Its `may_close` can refuse. Cmd+W,
the control channel and the system's own close all ask it. GPUI reports the
last one before it acts on it. The registry refuses it there and then closes
the window itself, if the window agrees. Two closes do not ask: a forced
one, such as at the quit, and hiding the launcher (ADR 171).

**Torchsnap runs on without a window.** It sets GPUI's quit mode to
`Explicit`, so it quits only when it is asked to.

## Consequences

- A new kind of window needs a `WindowSpec` and its registration. The
  registry and its callers' way to open a window stay as they are.
- No other code may call GPUI's `remove_window`, as the registry would then
  list a window that is gone. Clippy refuses the call in the rest of the
  app.
- A window whose answer to `may_close` changes calls
  `registry::sync_close_button`, so that the close button of the system
  follows.
- The calls that place and show the panel must run outside any update of
  GPUI's state. AppKit, the macOS framework for windows, calls back into
  GPUI while it carries them out. Inside an update these callbacks fail and
  their work is lost.
- A test that opens a window has to let GPUI's executor run before it looks
  at the window. `shell::testing::open` does both.
