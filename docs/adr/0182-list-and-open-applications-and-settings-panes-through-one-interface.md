# 182. List and open applications and settings panes through one interface

Date: 2026-12-29

## Status

Accepted

## Context

The launcher finds the applications on the computer and the pages of the
system settings, called settings panes here, such as the one for the
network. Two gadgets that ship with Torchsnap provide these entries. A
gadget runs in a sandbox, so it can neither look for installed applications
nor open one by itself. The host, the part of Torchsnap that runs the
gadgets, has to do both for it.

## Decision

One interface, `launchables`, lists and opens both. A gadget says which
kind it means, `application` or `settings-pane`.

**Listing is a request.** Each list reads the system again, which can take
seconds. So `start-list` returns at once, and the gadget gets an event when
the list is ready and reads it with `take-list` (ADR 108).

**The gadget opens by id.** Each entry has an id that the host made from
the system's own name for it. The host keeps what the ids of the last list
of each kind stand for and refuses any other, so a gadget can't make the
host open something that no list named.

Opening needs a user action in the last 30 seconds, like other actions on
the system (ADR 169). The call waits until the system has opened the entry,
but not past the time limit of the gadget's call (ADR 111).

**The host draws the icon.** An entry carries a reference to its icon, not
the picture. The gadget puts the reference into a row of its results, and
the host shows the picture there. Until the picture is drawn, the row shows
a glyph, a simple symbol for the kind.

**Each kind is a permission.** The gadget's manifest names the kinds under
`[permissions] launchables`. The host checks the kind on every call, and
the install review shows one line for each.

## Consequences

- A gadget with the permission can see what is installed. The install
  review says so.
- The host does not keep a list for the gadget to search in. A gadget has
  to keep what it got and decide when to ask again. It must not ask for
  every search.
- The icon of an application or a settings pane appears in rows only. A
  gadget can't draw it in a view of its own or in the inline view above the
  results.
