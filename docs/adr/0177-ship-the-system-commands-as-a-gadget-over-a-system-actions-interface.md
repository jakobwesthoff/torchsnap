# 177. Ship the system commands as a gadget over a system-actions interface

Date: 2026-12-28

## Status

Accepted

## Context

System Commands puts actions of the computer into the launcher, such as
Lock Screen, Restart and Empty Trash. Like every gadget, it runs in a
sandbox. It reaches the computer only through interfaces of the host, the
part of Torchsnap that runs the gadgets (ADR 39).

A gadget may run programs (ADR 44), so it could carry out a restart with a
command line. That does not work well for these actions. A gadget can't
find out this way what the computer offers. And before a gadget is
installed, the user reviews its permissions. They would see command lines
there, where they need to read "restart the computer".

Some actions also have to wait for a person. macOS, for example, can ask
for consent first. A call into a gadget may run for 120 seconds at most
(ADR 111), which can be too short for that.

## Decision

The host offers the actions of the computer as an interface of their own,
`system-actions`. The gadget System Commands builds its entries on it. It
ships with the app and can be turned off in Settings like other gadgets.

**The gadget asks what there is.** The function `available` lists the
actions that this computer offers, whether the gadget may start them or
not. System Commands shows an entry only for those. Which actions Linux
offers depends on the desktop (ADR 178).

**An action is a request.** `start` begins one action and returns at once.
When the system has answered, the gadget gets an event and reads the
outcome with `take`. This is how HTTP requests work too (ADR 108), and no
call of the gadget has to wait for the user's consent.

The event still counts as part of the key press that started the action
(ADR 110). So the gadget can close the launcher then, or show why the
action failed.

**Each action is a permission.** The manifest, the file that describes a
gadget, names every action the gadget may start under `system-actions`. The
install review shows one line for each, such as "restart the computer". A
manifest with an unknown name is refused, and so is a start of an action
that the manifest does not name. The start also needs a user action in the
last 30 seconds (ADR 169).

Dark mode is not one of these actions. It has an interface of its own
(ADR 179), which System Commands uses for Toggle Dark / Light Mode.

## Consequences

- Any gadget can ask for the permission to restart the computer. The user
  has to read the install review, which names it.
- The host can't take back an action that it has started. When the user
  turns the gadget off, only the wait for the outcome ends. Quitting
  Torchsnap does not wait for an action either.
- While an action runs, the same gadget can't start it again.
