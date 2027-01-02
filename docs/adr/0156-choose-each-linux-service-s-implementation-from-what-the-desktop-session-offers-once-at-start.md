# 156. Choose each Linux service's implementation from what the desktop session offers, once at start

Date: 2026-12-11

## Status

Accepted

## Context

Torchsnap reaches the operating system through services. One opens files,
another shows the launcher window, a third locks the screen. Each service is
a trait in the crate `torchsnap-platform`, and macOS and Linux have
implementations of their own.

On Linux one implementation is often not enough, as desktops do the same
thing in different ways. GNOME, KDE Plasma and XFCE each have a session
manager of their own that restarts the computer, for example. If every
service found out by itself what it runs on, such checks would spread
through the code.

## Decision

One function, `linux::build`, chooses the implementation of every Linux
service, once when Torchsnap starts. It goes by what the desktop session
offers and not by the name of the desktop.

What the session offers is collected in a `LinuxSession` just before that.
It holds facts, such as the display server, the programs on `PATH` and the
names that running programs hold on D-Bus, through which desktop programs
call each other. It never holds a verdict like "can restart". Only
`LinuxSession` reads the environment variables of the session.

An implementation that depends on the session has a function
`from_session`. It returns the implementation if the session has what it
needs, and nothing otherwise. All checks of the session belong there.

**A difference between desktops is handled in one of three ways:**

- **Value.** Only data differs, such as a path. `linux::build` works it out
  once and hands it to the one implementation.
- **Split.** The behaviour differs. Each way of doing it is an
  implementation of its own, and `linux::build` takes the first one whose
  `from_session` returns something. If none does, the service refuses its
  calls.
- **Chain.** Whether a way works shows only when it is tried. The method
  then tries a second way after the first, and never more than two. The list
  of programs that the crate `open` tries for a link or a file, such as
  `xdg-open` and `gio`, counts as one way.

**In a split the general way comes first**, such as a freedesktop standard.
The ways of single desktops follow. Sometimes the general way is there on a
desktop and still does the wrong thing. Then that desktop's own way goes
before it, and a comment says what the general way gets wrong. So on KDE
Plasma `ktrash6` empties the trash and not `gio trash`, which is installed
there too but fails.

**Two things never appear in this code:**

- a branch on the desktop's name, except where a specification asks for the
  name, as the one for `.desktop` files does, and in log messages;
- a trait whose implementations copy a method that does not differ between
  them.

**What the app offers follows from the choice.** `Features` tells the app
which functions the system has, so that it shows only those. A feature is on
because `linux::build` found a way for it, and never because of a field of
the session.

**An answer of the desktop portal is not waited for.** The portal is a D-Bus
service that tells programs the settings of the desktop, among other things.
A value from it starts with a default, and a background thread fills it in
when the portal answers. The icon theme is read this way.

## Consequences

- A program or a service that appears while Torchsnap runs does not change
  the choice before the next start.
- Whoever supports another desktop adds an implementation with
  `from_session` and picks it in `linux::build`.
- The module comment of a service names its way, and `docs/development.md`
  has a table of the services under "Linux desktops".
- The order of the ways can differ from one service to the next.
- A chain that would need a third step, a value that would need code and an
  implementation that would copy another one's method are signs that the way
  no longer fits. The design is looked at again before such a change lands.
