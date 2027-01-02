# 207. Hand the gadget host its directories as a value and its services as two traits

Date: 2026-12-31

## Status

Accepted

## Context

The gadget host is the part of Torchsnap that loads and runs the gadgets. It
is a library, and the app is one program that embeds it. Two kinds of things
it can only get from that program.

One is directories, such as the one for the data of the gadgets. They are
fixed from the start. The other is services, which do something outside the
host when it asks, such as opening a link or showing the Settings window.

If one trait answers for all of this, each part of the host that needs one
call gets every other call with it. The code that writes to the clipboard
could then also quit the app. And a method that returns a directory can
fail, so loading a gadget would need an answer for a failure that the app
never has.

## Decision

**The directories are a value, `AppDirs`.** The app builds it once at the
start and hands it over in the `ProvisioningContext`, the collection of
what the host needs to give a gadget its capabilities. The directories that
the rules of a gadget can name are made from it, and the app gives the same
ones to the install review. So the review checks the rules against the
directories that hold later.

**The services are two traits:**

- `SystemServices` is what the host asks of the operating system, such as
  opening links or reading the clipboard.
- `ShellServices` is what the host asks of the app around it, for example
  its windows, the launcher and the global shortcuts.

A new method goes to `ShellServices` when it needs a window, the main thread
or the user's interactions. Otherwise it goes to `SystemServices`.

**The host gets both traits once, in `GadgetHost::new`.** No other public
method takes them. A capability, the code behind one permission of a gadget,
gets only the trait it calls.

## Consequences

- A program that embeds the host has to know every directory before it
  registers the first gadget.
- A program with one type for both traits passes it twice.
