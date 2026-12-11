# 81. Draw one title bar for the auxiliary windows

Date: 2026-12-10

## Status

Accepted

Amends [2. Open windows through a registry that presents, fades and closes them by kind](0002-open-windows-through-a-registry-that-presents-fades-and-closes-them-by-kind.md)

Amends [38. Accessibility is best effort and every gap becomes a tagged todo](0038-accessibility-is-best-effort-and-every-gap-becomes-a-tagged-todo.md)

## Context

On GNOME the Settings, Welcome, Developer Tools and Software Update
windows opened without a title bar, border or shadow, so they could not
be moved, resized or closed with the mouse. GNOME's compositor Mutter
does not offer the Wayland protocol `xdg-decoration`, through which a
window asks the compositor to draw its frame, so every Wayland window
there draws its own. KDE Plasma offers the protocol.

GPUI asks for server-side decorations when the compositor offers
`xdg-decoration` and falls back to client-side ones. It reports per
window which of the two it got (`Window::window_decorations`) and has the
calls a drawn frame needs: `start_window_move`, `start_window_resize`,
`show_window_menu`, `set_client_inset`, `window_controls` and the
desktop's button layout (`App::button_layout`). On macOS it always
reports server-side decorations.

Before this decision Settings and Welcome let their content run under a
transparent macOS title bar, and Console and Update had the system's
standard bar (ADR 2). Nothing registered GPUI's should-close callback,
although ADR 2 says it goes through `registry::close`, so on Wayland
Alt+F4 or the window menu closed a Welcome that had not finished.

## Decision

The four auxiliary windows draw one title bar on every platform, in
Torchsnap's own look:

- `WindowChrome` in `torchsnap-ui` is the only frame component a window
  uses. It asks GPUI per window who draws the frame, and draws a 32 point
  bar with the window's title centred. Settings has no title; its bar
  floats over the content.
- Where the system draws the frame (macOS always), the bar has no
  buttons and no input handlers. The native traffic lights stay and sit
  in the bar, and AppKit keeps the drag and the double click. Console and
  Update get the transparent title bar that Settings and Welcome have.
- Where the app draws the frame, the bar draws close, minimize and
  maximize as `Button::icon` with the Heroicons `x-mark`, `minus`,
  `arrows-pointing-out` and `arrows-pointing-in`, placed as the desktop's
  button layout says and only as the window's controls allow. They have
  no fill at rest and a grey icon (neutral step 11); under the pointer
  they take the accent's step 4 behind an icon in its step 11. A press
  and move on the bar moves the window, a double click maximizes it and a
  right click opens the window menu. The frame adds a resize border and a
  shadow through `set_client_inset`, with no inset, radius, shadow or
  resize border on tiled edges.
- On Linux every auxiliary window asks for client-side decorations, on
  KDE as well.
- The drawn close button, the system's close button, Alt+F4 and the
  window menu's Close go through `registry::close`, so `may_close` holds
  for all of them. The registry registers the should-close callback for
  every window it opens: the callback refuses the close and calls
  `registry::close` on the next turn. The Welcome draws no close button
  until it has finished.
- The Settings page keeps the top strip free, so a drawn button never
  sits over its content.
- The drawn window buttons are not tab stops. This is an exception to
  ADR 38's rule that every interactive component is a tab stop; the
  buttons keep their role and their labels Close, Minimize, Maximize and
  Restore.
- The windows' own title bar no longer comes from the system, so the
  docs screenshot tool draws no title bar of its own.

## Consequences

A Linux window that ends up with server-side decorations anyway (a
compositor that refuses the client-side ones, X11 without a compositor)
shows the system's frame with Torchsnap's titled bar under it.

On macOS the titles of Console and Update stand in the middle of their
bar, and their content starts below a 32 point bar inside the window's
size.

Minimizing, maximizing, moving, the window menu and resizing cannot be
run in GPUI's test platform, which panics on them, so they are checked in
the Linux test VM.
