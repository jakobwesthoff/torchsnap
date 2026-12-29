# 102. End the session through logind and look for the optical drive when a command runs

Date: 2026-12-28

## Status

Accepted

Amends [101. Offer each system command on Linux where the session has a way for it](0101-offer-each-system-command-on-linux-where-the-session-has-a-way-for-it.md)

## Context

On Linux, System Commands left out Log Out on a desktop whose session
manager we do not know, and Eject Disc on a computer that had no optical
drive when Torchsnap started (ADR 101). A drive plugged in later was listed
only after the next start. On macOS, Eject Disc is always listed.

## Decision

Where no session manager we know runs, Log Out calls logind's
`TerminateSession`. It ends the session without a question, as Restart and
Shut Down through logind already do.

Eject Disc is offered wherever the `eject` tool is installed. The drive is
looked for when the command runs, and without one the command fails with
"This computer has no optical drive". `LinuxSession` no longer holds it.

## Consequences

- Eject Disc is listed on a computer without an optical drive.
- A drive plugged in while Torchsnap runs works at once.
- On a desktop we do not know, Log Out loses unsaved work without asking. A
  program that ignores the request to end keeps the session open until
  systemd's time limit for it has passed.
