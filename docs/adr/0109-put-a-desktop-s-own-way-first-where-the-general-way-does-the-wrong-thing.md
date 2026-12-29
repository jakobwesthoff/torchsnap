# 109. Put a desktop's own way first where the general way does the wrong thing

Date: 2026-12-29

## Status

Accepted

Amends [68. Choose each Linux service's implementation from what the desktop session offers, once at start](0068-choose-each-linux-service-s-implementation-from-what-the-desktop-session-offers-once-at-start.md)

## Context

Several Linux services have one implementation for each mechanism, and
`linux::build` takes the first one the session offers. ADR 68 puts the
standard first and the ways of single desktops after it.

For two system commands the general way is there on a desktop and still does
the wrong thing:

- Locking the screen on XFCE: logind only asks the session to lock and
  reports success when nothing listens.
- Emptying the trash on KDE Plasma: `gio` is installed there too, and it
  fails.

## Decision

The general way stays the first choice. Where it does the wrong thing on a
desktop, that desktop's own way goes before it. A comment in the code says
what the general way gets wrong.

So `xflock4` comes before logind, and `ktrash6` before `gio trash`.

## Consequences

- The order in `linux::build` can differ from one command to the next.
- On other desktops nothing changes, as a desktop's own way is there only on
  that desktop.
