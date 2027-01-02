# 186. Start a crashed gadget again and turn it off at its fourth crash within an hour

Date: 2026-12-30

## Status

Accepted

## Context

A gadget is a WebAssembly component: compiled code that the host, the part
of Torchsnap that runs the gadgets, runs in a sandbox. It crashes, for
example, when its code panics or when a call into it runs past its time
limit (ADR 111). Torchsnap itself runs on.

The crash ends the gadget's instance, its running copy with its memory.
wasmtime, the library that runs the component, refuses every further call
into it. Nobody would notice at first: the gadget would still count as on,
but would be missing from every search.

Some faults happen only once. A gadget that stayed off after its first crash
would be gone because of such a fault until the user notices. It would stay
gone after a restart of Torchsnap too, if the crash also turned off its
switch in Settings.

## Decision

**The host starts a crashed gadget again by itself, at most three times
within an hour.** It drops the broken instance at once and starts a fresh
one. The gadget gets no `disable()` call before that, as this call would
fail too. Each crash counts for 60 minutes. Neither the launcher's notice
nor Settings report these crashes.

**The fourth crash within the hour turns the gadget off.** The launcher
shows the notice "`<name>` crashed". Settings show "`<name>` crashed.
Details in the log file." under the gadget's switch, with a **Retry**
button. The gadget stays off until the user clicks it, or until Torchsnap
starts again. After a **Retry** the count starts at zero. So it does when
the user turns the gadget off and on.

**A crash never changes the switch.** The setting `enabled.<id>` holds what
the user chose (ADR 23), and the user did not turn this gadget off. So a
fault that only one run of Torchsnap has does not keep the gadget away
after the next start.

**The restart runs on another thread than the crash.** The host learns of a
crash through a callback, the crash hook. The hook runs on a thread that is
still inside the gadget's call, and a start may have to wait for that call.
So the hook only asks for the restart, which then goes through the gadget's
queue of changes (ADR 25).

Until the restart is done, the gadget still counts as on. Its shortcuts
therefore stay registered.

All of this holds for every gadget, also for one the user can't turn off
(ADR 176).

## Consequences

- An open view of the gadget ends, and Torchsnap does not open it again by
  itself. Only after the fourth crash does the gadget's page in Settings
  open new views, once the gadget runs again.
- A shortcut pressed before the new instance is there does nothing but
  write to the log.
- A search gets no answer from the gadget until it has started. A search
  that arrives during the start runs again after it. A search behind one of
  the gadget's prefixes does not, as the host forgets the prefixes at the
  crash. The next key press reaches the gadget again.
- A restarted gadget counts as the one that started last. When another
  gadget claims the same prefix, that one may keep it (ADR 121).
- A restart that fails is a failed start (ADR 23). The host does not try
  again by itself.
- A gadget that crashes every time runs up to four times after each start
  of Torchsnap before the user hears of it.
- Releases from 0.17 to 0.19.0-beta.1 turned off the switch of a crashed
  gadget. Such a gadget stays off, as its setting does not say whether the
  user or a crash wrote it.
