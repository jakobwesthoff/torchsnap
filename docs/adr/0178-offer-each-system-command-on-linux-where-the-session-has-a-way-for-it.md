# 178. Offer each system command on Linux where the session has a way for it

Date: 2026-12-28

## Status

Accepted

## Context

System Commands lists the actions that the computer offers, such as Lock
Screen or Restart (ADR 177). On Linux, no single service carries them all
out. logind, the login manager of systemd, can put the computer to sleep on
any desktop. But dark mode, for example, is switched differently from
desktop to desktop, and a desktop can lack a command altogether.

Restarting is special. logind restarts the computer at once, and a text
editor with unsaved text has no chance to ask. GNOME's session manager, the
program that starts and ends the desktop, does let apps ask first.

## Decision

Torchsnap looks for a way for each command on its own, and offers a command
when it finds one. So the list can differ from one Linux desktop to the
next.

Each way is a file of its own in `linux/system_actions/` of
`torchsnap-platform`. At start, `linux::build` picks for each command the
first way that the session offers (ADR 156). It also turns on the command's
flag in `Features`, the list of what the platform can do. A command without
a way keeps its flag off and does not appear.

**What runs decides, not the desktop's name.** Linux programs talk to each
other over a message bus, D-Bus, and a service that runs has a name there.
Whether a way exists follows from these names and from the tools on `PATH`.
Dark mode on GNOME, for example, needs GNOME's shell on the bus and the
tool `gsettings`. logind also says itself whether this computer can sleep,
restart and shut down.

**The session manager comes before logind.** Restart, Shut Down and Log Out
go to the desktop's session manager, so that apps can ask about unsaved
work where the desktop allows it. Only where no session manager runs that
Torchsnap knows do the three go through logind. When the user cancels a
dialog of the desktop, that is not an error.

**Eject Disc looks for the drive when it runs.** It is offered wherever the
tool `eject` is installed, also on a computer without an optical drive. So
a drive that is plugged in later works at once. Without a drive the command
fails and says so.

## Consequences

- On a desktop whose session manager Torchsnap does not know, Restart, Shut
  Down and Log Out lose unsaved work without asking.
- There, a program that ignores the request to end keeps the session open
  after Log Out, until the time limit of systemd has passed.
- A service or a tool that appears while Torchsnap runs is not noticed. Its
  command is listed after the next start.
- To support a new desktop, add a file for each of its ways and pick them
  in `linux::build`.
