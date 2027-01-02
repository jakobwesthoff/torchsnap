# 181. Check every tree of a gadget against fixed limits, with row limits per kind of list

Date: 2026-12-29

## Status

Accepted

## Context

What a gadget shows reaches the host, the part of Torchsnap that runs the
gadgets, as data: a tree of elements for a view (ADR 83), or a list of rows
for a search answer and for the gadget's catalog (ADR 120). The gadget's code
is untrusted (ADR 39), and without limits it could send data of any size.

How much is too much depends on what the data is for. A view lays out all
text of its tree in every frame. The launcher's result list draws only the
rows on screen, whatever their number. And a catalog, which is the list of
all entries a gadget offers for the search, has to hold a list as long as
that of all installed applications.

## Decision

**The host checks every tree against fixed limits and refuses one that
breaks any of them.** The limits are the same for every gadget, and no
gadget can raise them. The host doesn't shorten a tree that is too large. It
writes the limit to the gadget's console, so the author can fix the tree
where it is made.

**Each kind of list has a row limit of its own:**

| List | Most rows |
|---|---|
| List or grid of a view | 512 |
| Answer to a search | 1,024 |
| Catalog of a gadget | 20,000 |

The list of a view can be longer, as the gadget sends only an excerpt of it
(ADR 122).

**A view has at most 2,000 elements, called nodes in the code, and 512 KiB
of text.** The limit on the text comes from a measurement: a frame that lays
out this much takes about 8 ms, and one with 1 MiB took over 15 ms. The same
limits hold for an inline view and for the statistics on a gadget's settings
page.

**Answers and catalogs have larger limits for elements and text.** They are
chosen so that a list with the full number of ordinary rows passes.

There are more limits, for example on the depth of a tree and the length of
a key. All of them are in `gadgets/gadget-ui-host/src/report.rs`, in the
constants `Caps::HOST`, `Caps::ANSWER` and `Caps::CATALOG`, most of them
with their reason.

**Links are the one exception.** A tree can have 200 links in its Markdown
texts. From the next one on, a link stays as plain text, and the tree is
shown.

**The SDK helps the author to stay within the limits.** It sends only as
many rows of an answer or a catalog as the host takes, and writes a warning
to the console when it leaves some out. Its builders shorten a text that is
too long. In a gadget's tests it makes the same check as the host (ADR 129),
so the test fails where the host would refuse.

## Consequences

- One bad row costs the gadget the whole answer, not only that row. With a
  catalog, the host keeps the one it had before.
- The host compares every entry of every catalog with the query on each key
  press. The larger the catalogs are, the longer a key press takes.
- Whoever raises a limit on elements, text or lists also has to look at the
  limit for the JSON text as a whole, 16 MiB. It has to stay above what the
  other limits of a view and an answer allow. A test checks this.
