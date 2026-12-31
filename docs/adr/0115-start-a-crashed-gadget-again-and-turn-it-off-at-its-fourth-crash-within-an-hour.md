# 115. Start a crashed gadget again and turn it off at its fourth crash within an hour

Date: 2026-12-30

## Status

Accepted

Amends [12. Let the host own a gadget's enable state, show a failed start and turn a crashed gadget off](0012-let-the-host-own-a-gadget-s-enable-state-show-a-failed-start-and-turn-a-crashed-gadget-off.md)

Amends [100. Keep the gadget with the app's commands always on](0100-keep-the-gadget-with-the-app-s-commands-always-on.md)

Amends [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

Amended by [129. Keep the user's switch when a gadget crashes](0129-keep-the-user-s-switch-when-a-gadget-crashes.md): the fourth crash turns the gadget off without writing its switch, so the next start of Torchsnap tries it again.

## Context

A gadget crashes when a call into it traps or runs past one of its limits.
Its instance, the running copy of the gadget with its memory, can't be used
after that, and the host drops it (ADR 12).

ADR 12 turns the gadget off at its first crash. It stays off until the user
turns it on again, and ADR 100 keeps that for the always-on gadgets. So a
fault that happens only once already takes the gadget away from the user.

## Decision

The host starts a crashed gadget again by itself, at most three times within
an hour. The fourth crash within that hour turns the gadget off as ADR 12
describes: the switch is written and saved, and the launcher notice and
Settings show the cause. The launcher notice and the gadget's status don't
report an earlier crash. This holds for every gadget.

The hour is a sliding one: a crash counts for 60 minutes. The count is kept
in memory, and it starts at zero when the user turns the gadget on again. A
Retry after a failed restart starts it at zero too.

Until it has started again, the gadget stays active, so its shortcuts stay
registered. The host learns of a crash through a callback, the crash hook.
The hook runs on a thread that is still inside the gadget's call, so it only
asks for the restart. The start then goes through the gadget's queue of
changes (ADR 13) on a blocking thread, as at launch.

## Consequences

- An open view of a crashed gadget ends and is not opened again.
- A shortcut pressed before the new instance is there only writes to the log.
- A search of the gadget gets no answer before the new instance is there. A
  search that arrives while the gadget starts runs again after the start.
  A search behind one of the gadget's prefixes does not: the crash clears the
  prefixes, so the gadget is not asked. The next key press after the start
  reaches it.
- A restarted gadget takes a new place in the start order, so another gadget
  that claims the same prefix may keep it.
- A restart that fails is a failed start as ADR 12 describes it, with a
  Retry button, and no further restart follows.
- A gadget that crashes over and over is started three times before the
  launcher notice says so.
