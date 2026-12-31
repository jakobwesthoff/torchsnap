# 136. Split the host's services into the system and the shell

Date: 2026-12-31

## Status

Accepted

Amends [90. Hand the gadget host its directories as a value and its services once](0090-hand-the-gadget-host-its-directories-as-a-value-and-its-services-once.md)

## Context

The gadget host asks the program that embeds it for what it cannot do
itself, such as opening a URL, showing Settings or quitting. All of it
stood in one trait, `HostServices`. Every capability that needed one of
its methods held all of them.

## Decision

Two traits take its place.

- `SystemServices` is what the host asks of the operating system, such as
  opening URLs and paths, the clipboard and dark mode. None of its methods
  needs a window or the main thread.
- `ShellServices` is what the host asks of the app around it: the windows,
  the file panel, the launcher, the global shortcuts and the user's
  interactions.

A new method goes to `ShellServices` when it needs a window, the main thread
or the user's interactions, and to `SystemServices` otherwise.

A capability takes only the trait it calls. `GadgetHost::new` takes both.

## Consequences

- The capability that writes the clipboard holds nothing that quits the app.
- A program with one type that implements both traits passes it twice.
