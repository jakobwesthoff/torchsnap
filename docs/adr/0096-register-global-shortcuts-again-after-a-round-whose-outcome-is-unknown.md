# 96. Register global shortcuts again after a round whose outcome is unknown

Date: 2026-11-17

## Status

Accepted

## Context

A global shortcut is a key combination that works in every application. The
one that opens the launcher is one, and gadgets can have their own. When
such a shortcut changes in Settings, Torchsnap registers all of them anew
with the operating system. Settings shows at each shortcut that does not
work why it doesn't, for example because the system refused it.

The gadget host, the part that runs the gadgets, decides what to register.
The registration itself happens on the main thread of the app. The host
waits there for an answer for at most 2 seconds (ADR 91). When the main
thread is busy for longer, no answer comes, and the host can't know what
happened. The system may have the old shortcuts or already the new ones.

Showing every shortcut as refused would be wrong then, as the old ones may
well still work.

## Decision

**When a registration gets no answer, the host registers once more by
itself.** It does this only once. When the second try gets no answer either,
the host waits for the next change of a shortcut.

**No answer is something else than a refusal.** `register_shortcuts`, the
call with which the host asks the app, returns the refused shortcuts when it
was carried out, and an error when its outcome is unknown.

**Until there is an answer, Settings shows for each shortcut what the host
knows about it:**

- A shortcut that is the same as in the last answered registration keeps
  the state it had.
- A new or changed one shows that the registration failed, as it may not
  work.
- A problem that the host finds without the system, such as a combination
  that another shortcut already has, is shown as always.

**Only one registration runs at a time.** It runs on the pool for blocking
work, as it may have to wait for the main thread. Changes that arrive
meanwhile lead to one more registration after it, and not to one for each.

## Consequences

- When the second try gets no answer either, Settings can show something
  else than what the system has, until the next change of a shortcut.
- A new implementation of `register_shortcuts` has to return an error when
  it does not know the outcome. If it reported refusals instead, shortcuts
  that work would show as broken.
