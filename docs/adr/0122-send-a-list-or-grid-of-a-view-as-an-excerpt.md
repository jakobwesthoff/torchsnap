# 122. Send a list or grid of a view as an excerpt

Date: 2026-11-23

## Status

Accepted

## Context

A view of a gadget shows its content as a tree that the gadget sends and the
host draws (ADR 83). The host is the part of Torchsnap that runs the
gadgets. The tree can hold lists and grids, and some are long: the clipboard
history can have more than a hundred thousand entries.

Such a list can't be in the tree as a whole. The host takes at most 2,000
nodes in a tree and 512 rows in a list (ADR 181), and a node is a single
element, such as an icon or a text. The user sees only a few rows at a time
anyway, but wants to scroll through all of them.

## Decision

**A gadget sends every list and grid as an excerpt.** An excerpt is a run of
neighbouring rows, or of cells in a grid. With it come the number of the
first one (`offset`) and the number of rows in the whole list (`total`). A
short list is sent the same way. Its excerpt starts at 0 and holds all rows,
so the host knows only one form.

**The launcher asks for the rows the user scrolls to.** It lays the list out
for all its rows from the beginning, so the scrollbar is right at once. When
the visible rows come within half a page of either end of the excerpt, it
asks the gadget for the rows around them. Until they arrive, it draws a
placeholder in their place, which the gadget sends along with the list.

**The selection doesn't depend on the excerpt.** When the selected row is no
longer in it, the row stays selected by its key and its place in the whole
list.

**The SDK cuts the excerpt, not the gadget.** The gadget gives it the whole
list, or a `RowSource`: the number of rows and a function that builds the
rows of a given range. With a `RowSource`, the SDK builds little more than
the rows it sends. Only when it has to find a row by its key does it also
build the rows before it.

An excerpt has at most 512 rows, and its rows have at most 1,000 nodes
together. How many nodes a row has is known only once it is built. So the
SDK builds one row first, works out from it how many more should fit, and
goes on until a row doesn't fit. Without a request from the launcher, as in
the first tree of a view, the excerpt starts at the top.

**After a short excerpt the launcher asks differently.** When rows are
large, fewer of them come back than the launcher asked for. Normally it asks
for a page above the visible rows as well. Here that page would take the
place of the visible rows, because a tree holds only one excerpt of a list.
So the next request starts at the first visible row.

## Consequences

- A list can have any number of rows, up to the height the host can scroll.
- The user can see placeholders for a moment when they scroll fast.
- A `RowSource` has to be able to build any range, down to a single row.
- A row with more than 1,000 nodes is never sent.
- The limit of 1,000 nodes covers the rows only. When the rest of the tree
  is so large that the whole tree has more than 2,000 nodes, the host
  refuses it. The SDK doesn't try again with a smaller excerpt. It writes
  the number of nodes to the gadget's console.
- The sections of a list, such as "Today" above the entries of a day, are
  not cut. They are all in every tree.
- Whoever sends a tree without the SDK has to set `total` themselves, as the
  host refuses a list without it.
