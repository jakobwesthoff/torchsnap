---
title: "Design the gadget UI as layout primitives in the host and components in the SDK"
kind: investigation
component: gadget-sdk
status: needs-discussion
impact: high
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Design the gadget UI as layout primitives in the host and components in the SDK

Jakob wants gadget views built from layout primitives the host renders
(flex stacks with grow, shrink, min and max, scroll containers, text,
images, the virtual list), with the higher components (a list entry with
title and subtitle, facts, a detail pane) in the SDK, built from those
primitives. Today the host fixes the arrangement of a view and renders
high-level kinds itself. Settled on 2026-11-24 to design this together
after refactor round 8; nothing is built before that talk.

## Principle for the primitives' layout (Jakob, 2026-11-25)

Each primitive does what a person would expect as the normal behaviour
without special rules, as in flexbox when no sizes are set. Every rule
that changes that behaviour (grow, shrink, minimum and maximum sizes,
overflow, alignment) can be set by the author, so an author, or the
SDK's components, can build whatever layout behaviour they want from
the primitives. Special rules of the host, such as today's "the list
keeps at least one row and the text above gives way" (point 11 below),
become settings a component chooses, not built-in behaviour. In Jakob's
words: "was ist das normale verhalten ohne sonderregeln, das sollten
die primitive dann tun bzgl. layout aber es ist wichtig, dass die
ganzen regeln dann vom user gesetzt werden können, damit er (oder
unsere sdk komponenten) daraus bauen können vom layout verhalten her,
was immer sie auch wollen".

## How it came up (2026-11-24, evening)

- The layout item (ADR 0132) found that a view without a split scrolled
  its whole column (display nodes, inline, list) as one block
  (`windows/launcher/gadget_view/mod.rs`, `.mt(px(-self.scroll))`), so a
  picture above the list had no definite-height ancestor and needed the
  window height as a cap. Jakob expected a flex column in which the list
  takes the rest and scrolls alone; that was decided for the round.
- He then asked whether a gadget could build such a view itself from
  base components, and reproduce the old behaviour by putting everything
  into a scroll container ("das alte Verhalten sollte sich theoretisch
  sogar abbilden lassen ... einen Scroll-Container nimmt und den ganzen
  Kram dann da reinsteckt"), with rules for what does not work, as in
  browser flexbox ("Potenziell funktionieren dann natürlich virtuelle
  Listen nicht ... aber da könnte man ja entsprechende Regeln für
  definieren").
- His direction (2026-11-24 22:44): "Wir bilden die Grundkomponenten ab
  und nicht diese High-Level-Komponenten. Und die High-Level-Komponenten,
  die ein Gadget zeichnen will, einfach nur es dem Autor leichter zu
  machen von Gadgets, weil sich ja die Strukturen durchaus wiederholen ...
  die packen wir ins SDK." Example: the list entry with title and
  subtitle "muss dann ja eigentlich unsere Gadget UI gar nicht mehr
  können, sondern das muss dann nur noch das SDK können und das kann es
  dann als inneres Element für zum Beispiel eine unserer virtuellen
  Listen benutzen". He expects views to become much more flexible
  without much more complexity, and parts of today's host code to move
  into the SDK.

## State today (2026-11-24)

- Layout vocabulary (`gadgets/gadget-ui`): `ts.stack` with axis, gap
  (0/4/8/16 pt) and cross-axis align; `ts.spacer` (drawn as `flex_1`);
  `ts.scroll` with exactly one child, placed as display content
  (`validate.rs`, the `ts.scroll` arm); `ts.split` with two children and
  a width share (third, two-fifths, half); image `fit`; text
  `max_lines`; code `wrap`. No grow, shrink, min or max on any node.
- A view's arrangement is fixed by the host: display nodes above, the
  inline, nodes between, the list, nodes below, the status line. At most
  one `ts.collection` per view, at view level or in a split's first pane;
  it cannot sit inside a `ts.scroll`.
- A list has one row height per list (`RowSize` classes,
  `gadgets/gadget-ui/src/geometry.rs`); SDK, core and launcher compute
  the window from it without measuring.

## Lead's assessment (asqr 01M87R9QTVFT, 2026-11-24)

- For: a smaller, more stable host; new components ship with the SDK and
  need no new host, which fits "an older gadget runs on a newer host";
  the host becomes a plain flex engine, matching ADR 0132; fewer node
  kinds shrink the repeated per-kind code the size review found.
- To settle in the design:
  1. Interaction stays in the host: selection by arrow keys, Return,
     actions, focus, hover and accessibility hang on high-level kinds
     today (`ts.item` is a stop with actions). Primitives need an
     explicit "selectable, with actions" primitive.
  2. Look only through tokens: primitives take named sizes and text
     styles, no points or colours, or every gadget looks different.
  3. Virtual list rows built from primitives still need a height known
     before layout; the list declares it and clips its rows (see the row
     height todo).
  4. Cost: a tree of primitives is larger than one of high-level nodes;
     the virtual list sends only its window, so this looks bearable, not
     measured.
  5. Migration: the bundled gadgets and the SDK; the gadget API level and
     the released-API check (`gadgets/released-api/`).

## Jakob's points on the assessment (2026-11-24 22:53)

- Cost: bearable; the wire spike measured JSON with much static data in
  microseconds.
- Row height: as he imagined it; a row may hold any content and is cut
  to the list's row height.
- Tokens: agreed, but more are needed: more text styles, possibly more
  text kinds such as monospace. Example he gave: in the clipboard view
  the titles in the list on the left are too large, so too little shows
  before they are cut and one can hardly tell what is selected; a list
  entry built from primitives with a smaller style would show more.
- Interaction: something like it is needed. Open whether a "selectable,
  with actions" primitive is the right cut, or whether selection hangs
  on the few components a user can select (the virtual list); then a
  gadget could never show a button. He also wants a button and an
  overlay that renders a dialog over the view. Perhaps the primitive is
  a selectable or actionable area, and a button is an SDK component: the
  area with a rounded, bordered rectangle and centred text.
- Interface: once a sensible set of primitives exists, the wire could be
  a fixed, typed interface again without losing extensibility, since new
  components only extend the SDK and new primitives are rarely needed.
  Look at this in the design; the typed serialisation being built now is
  a step towards it.
- Size: this must not bloat the code ("ich will nicht noch weitere
  40.000 Zeilen Code hinzufügen ... nur das jetzt hier zu erreichen").
  He expects the extra lines to stay small, since the refactor makes
  things more structured and cleaner.
- Order (2026-11-24 22:53): the round goes on as planned, including the
  strict JSON wire, the gadget-ui split and the platform duplications.
  They are groundwork: defined cuts, splits and types in one place make
  this change faster later, even if the UI tree's types change again.

## More points from Jakob (2026-11-24 23:03)

- A gadget's view should be able to use less than the full height, as the
  main result list does: in a list, a grid or any view. The area offers a
  maximum height; content that reaches it is cut there; content that is
  smaller makes the whole launcher smaller, as a flex layout in a web
  page that does not fill the height available to it. Note: refactor
  round 8 gives a view the card's fixed height with the view area as the
  flexible rest (decided 2026-11-24 22:23); this point changes that in
  the design.
- Whether `inline` should exist as a primitive outside a query's answer,
  where it is part of the normal launcher. Once a real view is active,
  the gadget renders what it wants there; it can show the same as the
  inline, perhaps through a small SDK wrapper, but not as a host
  primitive.

## Before anything is built

Jakob, 2026-11-24 23:03: every point of this todo is discussed and has
an agreed solution before implementation starts ("ansonsten machen wir
wieder Dinge, die hinterher wieder doch nicht gut sind"). The points:

1. The primitive set, its props and the rules that refuse what does not
   work (a virtual list inside a scroll container that grows with its
   content).
2. Interaction: an actionable area primitive (list rows as such areas,
   buttons as SDK components over it) or selection on specific
   components; a dialog overlay with focus handling in the host.
3. Tokens: the text styles (including monospace) and sizes; the
   clipboard list titles as the first test.
4. Row heights of virtual lists built from primitives (row height todo).
5. A view smaller than the area: content-sized up to the maximum.
6. The inline: primitive, or an SDK wrapper only.
7. The wire: a fixed typed interface again, and how it is versioned.
8. Which of today's kinds become SDK components.
9. The code size: count before and after; no large growth.
10. Migration of the bundled gadgets, the SDK and the released-API check.
11. Default sizing without special rules (Jakob, 2026-11-25, asqr
    01M88ZFENNXC4FTJ1MHG5MH9XY): today a view without a split keeps at
    least one list row and lets the text above give way, a rule of our
    own. Jakob asks what a person would expect from flexbox when no sizes
    are set, whether such special rules are needed at all, and wants the
    primitives to let an author set the sizing rules that the defaults
    do not give. For reference, CSS flexbox by default does not shrink an
    item below its content (`min-height: auto`), so a tall text would
    push the list out of a fixed-height column; giving way needs
    `min-height: 0` on the text and a minimum on the list.

## Open questions

- The primitive set and its props, and which rules refuse what (for
  example a virtual list directly inside a scroll container that grows
  with its content).
- Which of today's kinds become SDK components and which stay host
  primitives.
- How it lands relative to the strict JSON wire, the gadget-ui split and
  the platform duplications (see Relations).

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
- Relates to: [Decide whether a gadget may set its list row height in points](01M87QQADG6JK6EXT81DG9021W-decide-whether-a-gadget-may-set-its-list-row-height-in-points.md), the row height of a list built from primitives
- Relates to: [Send the gadget UI tree across WIT as strict JSON with one declaration per node kind](01M87AY71AY3WJG708SCF1XA0S-send-the-gadget-ui-tree-across-wit-as-strict-json-with-one-declaration.md), the kinds it would declare
- Relates to: ADR 0135, which splits gadget-ui into an author crate and a host crate and so draws the boundary
- Relates to: [Remove the duplications in the gadget platform crates](01M87AJKB830XKPQZZ6YBB93N1-remove-the-duplications-in-the-gadget-platform-crates.md), its builder and vocabulary parts
- Relates to: [Let a list row show more of its entry, up to a row the gadget lays out itself](01M854WZA8CM6QVBKXR93ABYKC-let-a-list-row-show-more-of-its-entry-up-to-a-row-the-gadget-lays-out.md), the clipboard list rows as the first example
