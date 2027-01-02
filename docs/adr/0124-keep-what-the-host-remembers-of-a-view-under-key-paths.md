# 124. Keep what the host remembers of a view under key paths

Date: 2026-11-23

## Status

Accepted

## Context

A view of a gadget is a tree of simple elements that the gadget sends and
the host draws (ADR 83). The host is the part of Torchsnap that runs the
gadgets. When something in the view changes, the gadget sends a whole new
tree.

Some things about a view are known only to the host, such as how far the
user has scrolled a list, which row is selected and where the focus is. They
have to survive a new tree. For that, the host must find the same list in
the new tree again. Its place among the other elements is not reliable: when
a banner appears above the list, the list moves down by one.

## Decision

**The host keeps the state of an element under its key path.** A gadget can
give an element a key, a name that stays the same from tree to tree. The key
path consists of the keys of the elements around it, from the outside in,
and its own key at the end. For a list `entries` in a `div` with the key
`history`, the path is `history/entries`. Elements without a key don't
count, so a new banner or another wrapper changes nothing.

This holds for lists, grids, scrolling `div`s and tab groups, which are
groups of entries that the arrow keys move through (ADR 125). Inside such an
element, the selection follows the key of the selected entry.

**Single buttons and links are an exception.** Two cards may each have a
button with the key `open`, so a key path need not be unique there. The host
finds them by their full path, which also counts the places of the elements
without a key. Their only state is the focus.

## Consequences

- A gadget has to give a scrolling element a key and keep that key the same.
  With a new key, the list starts at the top again.
- Two lists, grids, scrolling `div`s or tab groups can't have the same key
  path. The host refuses such a tree.
- The host also names a list by its key path when it asks the gadget for
  more of its rows (ADR 122).
