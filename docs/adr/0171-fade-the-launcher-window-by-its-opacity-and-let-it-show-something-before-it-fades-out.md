# 171. Fade the launcher window by its opacity and let it show something before it fades out

Date: 2026-12-27

## Status

Accepted

## Context

The launcher window fades in when it opens and fades out when it closes.
The fade has to work on every system, so it can't use the window functions
of macOS. It also must not delay the first picture or the moment from which
the user can type.

On closing, the launcher sometimes has something to show before it fades:
in winter, a thick cover of snow can slide off first (ADR 170). So closing
needs a place where the window can ask for that time. And since a closing
launcher is still on the screen for a moment, the user may press a key or
open it again meanwhile.

## Decision

The launcher fades by the opacity of everything drawn in its window, which
GPUI, the UI framework, can do on every system. It takes about 80 ms to
fade in and 100 ms to fade out. A window gets a fade by declaring these two
times in `WindowSpec::FADE`, and `fade::close_faded` closes it.

**The fade-in starts when the window is on the screen.** Creating the
window and bringing it to the front takes about 30 ms. A fade that started
earlier would spend that time where nobody sees it. So the window is built
fully transparent, and the clock starts with the first frame that the
display asks for. The launcher has the keyboard already.

**A closing window takes no input.** It gives up its keyboard focus, and a
layer over the whole window catches the mouse. So a second key press can't
run an action twice. The registry of windows (ADR 2) reports the window as
closed from this moment.

**The window says what it still shows.** The function
`WindowSpec::before_fade_out` runs when the window starts to close, and
returns how long the fade-out waits. By default it does not wait. After the
wait the window fades out and is removed.

**Opening wins over closing.** When the user opens the launcher during a
fade-out, the old window is removed at once and a new one is built. So there
are never two launcher windows.

**Some closes skip all this.** The window goes at once when the app quits,
when a program closes it with the control method `window.close`, and when
the system is set to reduce motion. Nothing asks the window then what it
still has to show.

## Consequences

- A closing launcher is on the screen until its wait and its fade are over.
  Until then the system sends it the keys and the clicks on its area, and
  it drops them.
  Handing them to the app below is not built. On Wayland it would take
  another kind of window, as a visible window there can't give the keyboard
  back.
- The fading launcher still draws the gadget view it had open. Its session,
  the connection to the gadget behind the view, ends only when the window is
  removed. This happens in `WindowSpec::before_remove`, so that it is over
  before a new launcher opens a session of its own.
- GPUI draws the window of an inactive app at about 30 frames a second,
  which is too few for such a short fade. The launcher turns this limit off.
- GPUI makes each shape transparent on its own and not the window as a
  whole. Shapes that overlap show through each other during the fade.
- Only a transparent window without a frame can fade this way. With a title
  bar, the content would fade while the bar stayed.
