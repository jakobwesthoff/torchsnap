# 101. Offer each system command on Linux where the session has a way for it

Date: 2026-12-28

## Status

Accepted

Amends [68. Choose each Linux service's implementation from what the desktop session offers, once at start](0068-choose-each-linux-service-s-implementation-from-what-the-desktop-session-offers-once-at-start.md)

Amends [99. Ship the system commands as a gadget over a system-actions interface](0099-ship-the-system-commands-as-a-gadget-over-a-system-actions-interface.md)

Amended by [102. End the session through logind and look for the optical drive when a command runs](0102-end-the-session-through-logind-and-look-for-the-optical-drive-when-a-command-runs.md): Log Out goes through logind where no known session manager runs, and the optical drive is looked for when Eject Disc runs.

## Context

System Commands lists the actions the computer offers (ADR 99), and on
Linux it offered none. Linux has no single way to carry them out. logind,
systemd's login manager, locks and suspends on any desktop, while
restarting, logging out or switching to dark mode differs from desktop to
desktop, and a desktop can lack one of the commands.

Under ADR 68 no field of `Features` is set from the session.

## Decision

The five services `UserSession`, `DarkMode`, `Trash`, `ScreenSaver` and
`DiscDrive` stay. Each way a command can go is a file of its own in
`linux/system_actions/`, with a `from_session`. `linux::build` picks for
each command the first way that exists and turns the command's `Features`
flag on when there is one. So the flags differ from one session to the
next. No flag is set from a field of the session itself.

A way is picked by the names programs hold on the session bus and by the
tools on `PATH`, not by the desktop's name. `LinuxSession` also holds those
names, what logind answers to `CanSuspend`, `CanReboot` and `CanPowerOff`,
and the optical drive, all read once at start.

Restart and shut down go to the desktop's session manager. logind does them
only where no session manager we know runs, since it ends the session
without letting an app ask about unsaved work. A dialog of the desktop that
the user cancels is no error.

## Consequences

- A command whose service or tool appears while Torchsnap runs, such as a
  drive plugged in later, is listed after the next start.
- On a desktop without a session manager we know, restart and shut down
  give the apps no chance to ask, and there is no Log Out.
- A new desktop adds the files of its ways and picks them in `linux::build`.
