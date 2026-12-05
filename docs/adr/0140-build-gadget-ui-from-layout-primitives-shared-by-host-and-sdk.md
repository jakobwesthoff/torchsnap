# 140. Build gadget UI from layout primitives shared by host and SDK

Date: 2026-11-27

## Status

Accepted

Amends [114. Describe gadget UI as a declarative tree of generic host
components](0114-describe-gadget-ui-as-a-declarative-tree-of-generic-host-components.md)
(the generic host components are layout primitives; a gadget names layout
sizes in points; a view holds no inline block)

Amends [120. Show one gadget-drawn inline view above the
results](0120-show-one-gadget-drawn-inline-view-above-the-results.md)
(an inline view is a tree of primitives)

Amends [125. Draw large collections, grids, details and images in
launcher views](0125-draw-large-collections-grids-details-and-images-in-launcher-views.md)
(a list's missing rows show the gadget's placeholder; a grid names its
cell width and aspect as numbers)

Amends [129. Show a detail's facts at the bottom of its pane and its
loading state after a debounce](0129-show-a-detail-s-facts-at-the-bottom-of-its-pane-and-its-loading-state-after-a-debounce.md)
(the host no longer lays a detail out by its shape)

Amends [136. Send the gadget UI tree as strict JSON](0136-send-the-gadget-ui-tree-as-strict-json.md)
(a node is `{"<primitive>": {…}}`; unknown fields are refused)

## Context

In gadget API 0.11 a tree has 20 node kinds, many of them high-level: a
group, facts, a badge, an empty state, a status line, a split, a detail,
an inline block and a collection whose items have fixed fields. The host
fixes how a view is arranged: display nodes, the inline, nodes between,
the list, nodes below and the status line, with at most one list, one
split and one inline. No node has grow, shrink, a minimum or a maximum
size. Only list rows, grid cells, the inline and the empty state can be
selected, and a gadget has no button and no dialog. The host keeps rules
of its own, such as "a view without a split keeps at least one list row
and the text above gives way" and the detail and image rules of ADR 129.

The primitives follow one principle: each does what one expects without
special rules, as flexbox does when no sizes are set, and every rule that
changes that behaviour can be set by the author, so authors and the SDK's
components build any layout from them. The host's special rules become
settings a component chooses.

## Decision

[The gadget UI specification](../spec/gadget-ui.md) holds the details.
In short:

**The host renders primitives; components are shared.** The primitives
are `box`, `text`, `time`, `icon`, `image`, `markdown`, `list`, `grid`,
`actionable`, `tabgroup`, `overlay` and `animate`. Everything above them,
such as the list entry, `card`, facts, badge, group, empty state, status
line, split with detail, button, code, progress and placeholders, is a
component written once as a generic function over a trait `Ui` in a
GPUI-free crate. `torchsnap-ui` implements `Ui` with GPUI elements, the
SDK with wire nodes, so the host's own UI and the gadgets draw the same
components with the same code. The host renders a gadget's tree through
one match arm per primitive. The props of the primitives are the wire
types.

**Layout is CSS flexbox without host rules.** taffy's defaults apply
through GPUI, with no rules of the host's own. Sizes are points,
fractions of the parent or auto. A box lays out as flex or as a grid of
equal columns, and sets overflow per axis. A view is as high as its
content, at most the area. The look is tokens only: text size on seven
steps with `base` at 14 px, weight, family and tone; fill, border per
side and radius for boxes; and a deviation per state (hover, selected,
focused, pressed, disabled) that the gadget sets for every state, focus
included.

**Keyboard through tab stops.** An `actionable` makes its subtree one
entry with a key, actions and an accessibility label. One walk over the
tree collects the tab stops: an actionable joins the stop of the
`tabgroup` it is in, or gets a stop of its own. Inside a stop the arrows
move the selection, by the members' bounds in a tabgroup and by index in
a virtual list or grid. While the search field has focus, the keys the
active group takes go to the group, and the field keeps the rest. A
modal `overlay` holds focus until Escape; the host draws its own
confirmation of destructive actions with the same component.

**Collections and roots.** A `list` names `row_height` and
`section_height` in points; a row is any tree, cut to that height, and a
`placeholder` tree stands for rows not sent yet. A `grid` names a
minimum cell width and an aspect ratio. The inline above the results is
a root of the search answer, a tree of primitives with a score. Result
and catalog rows stay data records drawn with the shared list entry, and
stats rows stay label and value pairs.

**Wire and version.** Every props type implements a trait `Primitive`
(serde, schemars, `Default`, its wire name, its key and a check of what
its type cannot express). A node is an object with the primitive's name
as its only key, without the `kind` wrapper and the `ts.` prefix. Every
wire type refuses unknown fields. This is gadget API 0.12. The released-API
check compares it against 0.11 with the switch in `accepted-breaks.toml`.
The change lands step by step on the branch: the new types, the trait,
the GPUI backend and the bridge beside the old kinds, then the host's own
UI, the clipboard and each bundled gadget, then the old kinds go.

Changes to the ADRs this one amends:

- ADR 114: a gadget names layout sizes in points, and a view has no
  inline block; the rest stands, the host owning keys, focus, selection,
  scroll and colours.
- ADR 120: an inline view holds primitives instead of display nodes.
- ADR 125: the rows a window does not hold yet show the list's
  `placeholder` tree; a grid's `CellSize` and `Aspect` classes become a
  minimum width and an aspect ratio as numbers. The windowing, the caps,
  the images and the key paths of node state stand.
- ADR 129: the host does not split a detail by its shape and does not
  size images by the stacks they stand in. Which of these looks the
  shared components keep is open.
- ADR 136: the node format and the refusal of unknown fields above
  replace its node format and its rule that unknown fields are ignored.
  The serde types, the strict decode, the `flatten` ban and the
  generated vocabulary stand.

## Consequences

Until the migration is done, the code implements the node kinds of API
0.11 and the ADRs above describe it. The specification lists what is not
yet decided.
