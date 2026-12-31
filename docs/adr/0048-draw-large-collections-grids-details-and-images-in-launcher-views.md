# 48. Draw large collections, grids, details and images in launcher views

Date: 2026-11-23

## Status

Accepted

Amends [5. Run launcher views as gadget sessions](0005-run-launcher-views-as-gadget-sessions.md)

Amends [39. Cross threads through a main-thread queue, reach core through one port per model and run blocking calls on core's pools](0039-cross-threads-through-a-main-thread-queue-reach-core-through-one-port-per-model-and-run-blocking-calls-on-core-s-pools.md)

Amends [43. Rasterise untrusted SVG with host-owned options](0043-rasterise-untrusted-svg-with-host-owned-options.md)

Amended by [35. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results](0035-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk-and-show-one-inline-view-above-the-results.md): a view is a tree of layout primitives, such as `virtual_list` and `virtual_grid`, and shared components build on them.

Amended by [121. Show a stored blob as a picture](0121-show-a-stored-blob-as-a-picture.md): a view can show a picture that is stored as a blob in the gadget's database.

Amended by [123. Run every gadget as a WASM component](0123-run-every-gadget-as-a-wasm-component.md): only the SDK logs the node count of a tree the host refuses, as there are no native views.

## Context

ADR 5 runs launcher views as gadget sessions and draws their trees. A
view may also send lists longer than the host takes at once, grids of
cells, a list beside the detail of its selected item, images, markdown
and code, also inside an inline view.

## Decision

Excerpted lists:

- Every list and grid goes as an excerpt. `total` is a required `u32` of
  the tree, beside `offset`. A collection short enough is the excerpt from
  offset 0 that holds all its items.
- A collection the host has not asked about gets the excerpt from its top
  with as many items as the node budget holds, up to `MAX_EXCERPT_ITEMS`
  (512). After the first frame the launcher lays the list out over all of
  its places, asks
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
- The cut builds only the rows an excerpt sends. It builds one row, then
  as many as the rest of the budget holds at the nodes of the rows so far,
  and again until a row does not fit or the ask's `count` is reached. A
  source is therefore called for the rows sent and at most one more, the
  first that did not fit, in a few calls. An excerpt that would run past
  the end grows backwards from the last row the same way.
  `RowSource::into_window` and `RowWindow` give the cut this stepwise
  building; the gadget-facing `RowSource::new(total, build)` is the
  builder a gadget writes.
- The excerpt's node budget counts the collection only. A tree that
  still exceeds `limits::MAX_TREE_NODES` (2 000) goes as it is: the host
  refuses it, and the SDK and the native view host log its node count
  instead of running the view again with a smaller excerpt.

Caps the host keeps (`Caps::HOST`):

- At most 4 096 sections per collection, `Caps::HOST.sections()`. The
  cut leaves a list's sections alone, and the host refuses a list with
  more as `ListTooLong` at the list's path, as it refuses any other bound.
- At most 200 markdown links per tree, `Caps::HOST.markdown_links()`;
  later links keep their text without a target.
- At most 256 image sources per tree, 8 MiB per image and 32 MiB of image
  bytes live per session; the SDK sends new bytes only while they fit, and
  does not defer the rest to a later call.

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
  a console record; its end, or the gadget's start, clears it.

Node state:

- State the launcher keeps for a node, such as a scroll offset or a
  focused link, is keyed by the node's key path: the keys of its keyed
  ancestors and its own key.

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
- The scrolling `div` a view marks `scrolled_by_search_field`, such as the
  scroll area of a detail beside a list, or without one the view's first
  list of lines to read, scrolls from the field: while it holds more
  than it shows, Ctrl+D and Ctrl+U scroll it by half its height, and the
  footer shows "⌃D ⌃U Scroll". With the focus on a scrolling `div`, the
  arrows scroll it by a line and PageUp and PageDown by its height.
- A focused link's host shows in the footer: "Opens <host>".

## Consequences

- A gadget can send lists of any length and draw grids, details, images,
  markdown and code; the docs site's
  [Views](https://docs.torchsnap.app/development/gadget-ui/views/) page describes them.
- A list's places the gadget has not sent yet show the list's
  `placeholder` tree until their excerpt arrives.
- The first tree of a long collection is bounded by 1 000 nodes of rows,
  the tree's node cap and its text cap.
- A gadget's `RowSource` builder is called with ranges of any length down
  to one row, and for no row past the one that overflows the budget.
- A native or hand-built tree states its `total`. The kit's `list`,
  `grid`, `code` and `long_text` constructors set it to the rows given.
- One gadget can hold two of the image pool's three threads; two gadgets
  with slow decodes can make other pictures wait until a decode passes
  15 seconds.
- A gadget's own `files/` images wait for a capability that writes them.
