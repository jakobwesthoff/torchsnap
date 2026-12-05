# 106. Draw large collections, grids, details and images in launcher views

Date: 2026-11-23

## Status

Accepted

Amends [105. Run launcher views as gadget sessions](0105-run-launcher-views-as-gadget-sessions.md)
(focus moves among the card's controls; Escape first takes focus back to
the field; a long matcher list is filtered by the gadget's SDK; a view's
stops page through the list's geometry)

Amends [95. Run gadget, untrusted-input and opener calls of windows on core's blocking pools](0095-run-gadget-untrusted-input-and-opener-calls-of-windows-on-core-s-blocking-pools.md)
(the image pool runs three jobs at once; a gadget has two places)

Amends [97. Rasterise untrusted SVG with host-owned options](0097-rasterise-untrusted-svg-with-host-owned-options.md)
(the image pool is three threads wide)

Amended by [78. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results](0078-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk-and-show-one-inline-view-above-the-results.md)

## Context

ADR 105 runs launcher views as gadget sessions and draws their trees.
Step U5 of the GPUI rewrite draws the rest of the tree a view may send:
lists longer than the host takes at once, grids of cells, a list beside
the detail of its selected item, images, markdown and code, also inside
an inline view. The step's plan (`rw-u5-plan.md` sections 9 and 10)
records where the implementation leaves the architecture, and the lead
and the maintainer decided the open points while it was built.

## Decision

Excerpted lists:

- A view's list longer than `excerpt::WHOLE_ITEMS` (300) is sent in
  excerpts. The launcher lays the list out over all of its places, asks
  for the excerpt around what shows when the shown places come within
  half a page of an edge of what the tree holds, and shows the list's
  `placeholder` tree in a place the tree does not hold yet.
- After an excerpt that came back with fewer places than asked, though the
  list has them, the next ask starts at the first visible place with the
  same count, not at the first place the gadget did not send: a tree
  holds one excerpt, so an ask past the places sent would drop the
  visible ones among them.
- A selected item that the excerpt no longer holds stays selected by its
  key and its place in the whole list.
- The excerpt's node budget counts the collection only. A tree that
  still exceeds `limits::TREE_NODES` (2 000) goes as it is: the host
  refuses it, and the SDK and the native view host log its node count
  instead of running the view again with a smaller excerpt (75393cb25).

Caps the host keeps (`Caps::HOST`):

- At most 4 096 sections per collection, `Caps::HOST.sections()`:
  sections past it join the last one kept, with their items, through
  `merge_sections`, which the SDK runs before it sends a list; the host
  refuses a collection that still has more. A section table's two lists count
  only toward the tree's list elements, so the merge, not the per-list
  cap, applies (D20).
- At most 200 markdown links per tree, `Caps::HOST.markdown_links()`;
  later links keep their text without a target (D20).
- At most 256 image sources per tree (D19), 8 MiB per image and 32 MiB
  of image bytes live per session; the SDK sends new bytes only while
  they fit, and does not defer the rest to a later call (D17).

Images:

- Images come from bytes the view sends under a key or from the gadget's
  package files. Images from the gadget's own `files/` folder are not
  built until a capability writes gadget files (todo
  `01M7XKCARH8ASZE1RDR7XY3CEV-show-images-from-a-gadgets-own-files-once-a-capability-writes-them.md`).
- The shared image pool runs three jobs at once
  (`IMAGE_DECODE_THREADS`). A gadget has two places on it
  (`GADGET_PLACES`), a website one. A decode that has itself run for 15
  seconds counts as hung and gives its turn back, up to six replaced
  threads in all; it keeps its place until it ends. With both places
  hung, the gadget gets no pictures until one ends or the gadget starts
  again. A hung decode sets the gadget's `Pictures` host note and writes
  a console record; its end, or the gadget's start, clears it. This
  replaces the cooldown the step first built (maintainer, 2026-11-21).

Node state:

- State the launcher keeps for a node, such as a scroll offset or a
  focused link, is keyed by the node's key path: the keys of its keyed
  ancestors and its own key (FA9).

Keys and focus:

- Tab and Shift+Tab move among the card's controls: the search field, a
  notice's buttons and a view's tab stops in tree order (its tabgroups
  and lone actionables, lists and grids, scrolling `div`s and markdown
  links), kept inside the card. While a confirmation waits, Tab and the
  arrows walk only its two buttons.
- While Tab has put the focus on a tabgroup, list or grid, the arrows,
  Return and the footer go by that stop's selection, and a scrolling `div`
  with focus takes the arrows as scrolling. Escape then takes focus
  back to the field and does nothing else, and the Escape hints say
  "Back to search". On a confirmation's button Escape cancels the
  confirmation, and focus goes back to the field.
- The scrolling `div` a view marks `scroll_from_field`, such as the
  scroll area of a detail beside a list, or without one the view's first
  list of lines to read, scrolls from the field: while it holds more
  than it shows, Ctrl+D and Ctrl+U scroll it by half its height, and the
  footer shows "⌃D ⌃U Scroll". With the focus on a scrolling `div`, the
  arrows scroll it by a line and PageUp and PageDown by its height.
- A focused link's host shows in the footer: "Opens <host>".

## Consequences

- A gadget can send lists of any length and draw grids, details, images,
  markdown and code; the author guide (`docs/api/gadget-development.md`)
  describes them.
- A list's places the gadget has not sent yet show the list's
  `placeholder` tree until their excerpt arrives.
- One gadget can hold two of the image pool's three threads; two gadgets
  with slow decodes can make other pictures wait until a decode passes
  15 seconds.
- A gadget's own `files/` images wait for a capability that writes them.
