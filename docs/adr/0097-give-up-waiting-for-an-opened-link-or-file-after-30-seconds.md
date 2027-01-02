# 97. Give up waiting for an opened link or file after 30 seconds

Date: 2026-11-17

## Status

Accepted

## Context

Windows of Torchsnap open links, and they show files such as the log in the
file manager. The operating system does the work. Torchsnap usually starts a
small program for it, such as `open` on macOS or `xdg-open` on Linux, and
waits until it ends, to learn whether it worked.

Nothing documents how long that takes. A path on a network drive that does
not answer, for example, can hold the program without an end. Until then it
holds a thread of the pool for blocking work (ADR 94), and each further
click on the link holds another one.

## Decision

**Torchsnap waits at most 30 seconds for an open that one of its windows
asked for.** The time counts from the moment a thread takes the job, so the
time it waited for a thread does not count. The limit is `OPEN_TIMEOUT` in
`host_api/host.rs` of `torchsnap-gadget-services`.

What happens to the program then depends on the system. On macOS Torchsnap
ends it, as `open` only waits for the system, which goes on without it. On
Linux Torchsnap leaves the program running. It may still be handing the link
over, and ending it would lose the open.

**A failure goes to the log, and no window shows a message for it.** One
warning names the link or the file and the reason, for an open that took too
long as for one that failed.

An open that a gadget asks for has the time limit of the gadget's call
instead (ADR 111). A link in a gadget's view that the user clicks is opened
outside of such a call, and Torchsnap waits 10 seconds for it.

## Consequences

- A link can still open after the warning, when the system already has it.
- A second click while the first open waits starts another open, with 30
  seconds of its own.
- When the system itself holds the program, as with the network drive, even
  ending it can take long. Torchsnap does not wait for that on the pool.
