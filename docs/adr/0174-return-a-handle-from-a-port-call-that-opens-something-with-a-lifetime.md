# 174. Return a handle from a port call that opens something with a lifetime

Date: 2026-12-27

## Status

Accepted

## Context

A model, the state behind a window, reaches the rest of Torchsnap through
its port. That is a trait whose calls take and return plain data (ADR 93).

Some calls open something that stays open. A search runs until every gadget
has answered or the search is cancelled. A view, the content that a gadget
shows in the launcher or on its settings page, lives until the window closes
it. In the meantime the window tells it about key presses and clicks.

With plain data alone, opening a view returns an id, and each later call has
to name the gadget and the id again. The launcher and the settings page both
show views, so both ports would need all of these calls.

## Decision

**A port call that opens something with a lifetime returns a handle.** The
methods of the handle act on what was opened, and dropping the handle ends
it. A search returns a `SearchHandle`, and a view returns a `ViewHandle`.

The launcher's port and the one of the settings page return the same
`ViewHandle`. So its calls exist once, `adapters/` implements them once over
the gadget host, and the tests have one fake for them.

What a view sends back does not come through the handle. The window gives a
function for these messages along when it opens the view.

## Consequences

- A window closes a view by dropping the handle. When the launcher goes from
  one view to another, it has to drop the old handle first, as the host
  refuses a second open view of the same gadget in the launcher.
- A handle may be dropped late, for example after the user turned the gadget
  off. That does no harm, as the host never gives an id of a gadget out
  twice.
- After a search is dropped, results that were already on their way can
  still arrive. The launcher has to ignore them.
