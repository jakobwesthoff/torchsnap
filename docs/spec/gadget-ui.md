# Gadget UI

This specification describes the gadget UI of gadget API 0.12: a small set
of layout primitives that the host renders, and components built from
them that host and gadgets share. ADR 0078 records the decision. Until
the steps of [the plan](gadget-ui-plan.md) are done, the code implements
the high-level node kinds of API 0.11.

## Structure

The GPUI-free crate `torchsnap-ui-kit` in `gadgets/ui-kit`, beside
`gadget-ui`, builds both natively and for WASM and holds the tree type
`Primitive<A>`, the props types of the primitives and the shared
components. A component is a function that returns a tree; host and
gadgets call the same components, so both look the same through the same
code.

```rust
pub fn list_entry<A>(entry: ListEntry<A>) -> Primitive<A> {
    // builds an actionable around icon, title and subtitle
}
```

`A` is what an actionable runs: the command string in a gadget's tree, an
action of the launcher in the host's own.

The props of the primitives are the wire types. A change to them is a
change of the gadget API.

One `macro_rules!` lists every primitive once, with its wire name, its
variant, its shape and its props type, and generates the tree type, the
enum of kinds, the wire names and a `From` for each props type. A `Leaf`
holds no primitive and stores its props in the tree; a `Boxed` primitive
holds primitives in its props, or props too large for every node, so the
tree boxes them:

```rust
primitive_list! {
    div => Div, Boxed: DivProps<Primitive<A>>;
    text => Text, Leaf: TextProps;
    time => Time, Leaf: TimeProps;
    actionable => Actionable, Boxed: ActionableProps<A, Primitive<A>>;
    // one line per further primitive
}
```

### The renderer

`torchsnap-ui` draws a tree with one renderer for gadget trees and for the
host's own. It walks the tree from the root down and passes a `Context`
along: the node's path, which names its element and its state, and the
state of the nearest actionable above it, which a look in a state depends
on. Each primitive has a module with one `render` function, and the
dispatch to them comes from the kit's list, so a primitive the renderer
does not draw fails to compile:

```rust
match primitive {
    Primitive::Div(props) => div::render(props, context, owner, window, cx),
    Primitive::Text(props) => text::render(props, context, owner, window, cx),
    // one arm per further primitive
}
```

What only the owner of a tree knows comes from a `TreeOwner`: running a
command, the state of an actionable (selected, focused, disabled), the
selected row or cell of a list or grid by index, the pixels of an image,
opening a link, the time. The renderer reports back what the owner needs
of each frame's layout: the bounds of each actionable, the columns and
the items in view of each list or grid, and the scroll handle of each
scrolling `div`. For a gadget's tree the
owner is the launcher, which sends a command to the gadget's session.

### State

- **What a gadget shows** lives in the gadget. The tree is a function of
  it.
- **State only an element needs**, such as a scroll offset or a focus
  handle, comes from `window.use_keyed_state(id, …)`. GPUI keeps it while
  the element is drawn in consecutive frames and drops it after. The id
  is the view session and the node's key path, the keys of its keyed
  ancestors and its own key (ADR 0106). A gadget gives every element with
  state (scrolling `div`, actionable, tab group) a key that stays the same
  from tree to tree.
- **State the owner reads**, which is the selection of each tab group and
  the active group, lives in the owner's `Render` entity. For a gadget view
  the owner is the launcher, which reads it for Return, the footer,
  `selection-changed` and the view stack.

A primitive gets an entity of its own only when it has long-lived state
with its own logic, such as a relative time that redraws as it ages, or
the text field.

## Layout

The layout is CSS flexbox as taffy implements it through GPUI, without
rules of the host's own.

- Defaults: grow 0, shrink 1, basis auto. An item does not shrink below
  its content (minimum size auto). A scroll container and a virtual list
  have the minimum size 0.
- Every rule that changes the default behaviour can be set by the author:
  grow, shrink, basis, minimum and maximum sizes, overflow, alignment.
  Behaviour such as "the list keeps at least one row" is a minimum size a
  component sets.
- An `aspect` (width over height) keeps a `div`'s proportion when one
  side comes from the layout, such as 4:3 for an image box that fills its
  row.
- Sizes (basis, min, max, width, height) are points, a fraction of the
  parent, or auto:

  ```rust
  pub enum Size { Auto, Points(f32), Fraction(f32) }
  ```

- Gap and padding are a `Space`, which is points or a fraction and never
  `Auto`; left out, they are no space. `row_gap` sets the space between
  rows apart from `gap`, as CSS's `row-gap`.
- A flex `div` can `wrap`: children that do not fit start a new line, as
  CSS's `flex-wrap: wrap`.

- A `div` lays out as flex or as grid. The grid has N equal columns or rows
  (`repeat(N, minmax(min, 1fr))`, where `min` is `zero` or `content`, the
  two minimums GPUI's grid offers), and a child can span cells and name
  its start line. Free track sizes are not offered.
- `overflow` is set per axis with CSS's values: `visible` (the content
  shows outside the `div`, the default), `hidden` (cut at the edge),
  `scroll` (scrolls, the scrollbar always shows) and `auto` (scrolls, the
  scrollbar shows when the content is larger). A `div` that scrolls is a
  scroll container and a tab stop, and the host draws its scrollbar.
- A view is as high as its content, at most as high as the area it is
  shown in, and the launcher's height follows. A view can ask for the full
  height at its root.

## Look

The look is set only through tokens. The host maps each token to the
theme.

### Text

| Axis | Values |
|---|---|
| Size | `2xs` 10 px, `xs` 11 px, `sm` 12 px, `md` 13 px, `base` 14 px, `lg` 16 px, `xl` 18 px, `2xl` 20 px, `3xl` 28 px |
| Weight | `regular`, `medium`, `semibold` |
| Family | `sans`, `mono` |
| Colour | a colour (see "Colours") |

The steps are all the text sizes of the theme. The text steps of
`torchsnap-ui` (`TextStep`) use the same scale.

### Colours

One `Color` serves text, icons, fills and borders. It is a role or a step
of a colour scale.

| Kind | Values |
|---|---|
| Role | `text`, `text_secondary`, `text_muted`, `surface`, `surface_subtle`, `hover`, `active`, `selection`, `border`, `divider`, `placeholder`, `clear` |
| Step | `{"<scale>": <step>}` with the scale `neutral`, `accent`, `danger`, `warning`, `success` or `info` and the step 1 to 12 |
| Contrast | `{"contrast": "<scale>"}`: text and icons on step 9 of the scale |

The host resolves a role for the light and the dark appearance, and may
give it different steps in each, such as the selected row's fill. A step
is the same step in both appearances; every scale has its own values per
appearance, so a step keeps its job in both. The jobs of
the steps: 1 and 2 backgrounds, 3 to 5 the fills of an element at rest,
under the pointer and pressed, 6 to 8 borders, 9 and 10 the solid colour
and its hover, 11 and 12 text. `clear` is no colour, but a border's room.
A step outside 1 to 12 does not decode.

### Divs

| Token | Values |
|---|---|
| Fill | `none` or a colour |
| Border, per side | `none` or a colour |
| Border width | points, 0 to 4, for every side that has a border; 1 when no look sets one |
| Radius | `none`, `sm` 4 px, `md` 6 px, `lg` 8 px, `xl` 12 px, `full` |

Lengths (sizes, gaps, padding, border widths) are points or a fraction.
The steps of the theme (text sizes, icon sizes, radii) take the names of
the text scale, `2xs` to `3xl`; each kind offers the steps its theme has.
The radii are all the radii of the theme. A `clear` border keeps an
edge's room in the states where it has no colour, so a selection edge
moves nothing.

GPUI draws one border colour per element, so sides with different border
tokens all take the colour of the first side that has one, in the order
top, right, bottom, left.

### States

A `div` can name a deviation of its look for each state: `hover`,
`selected`, `focused`, `pressed`, `disabled`. It takes the state from its
nearest actionable ancestor, so the text inside a row can change its colour
when the row is selected. The host decides which state applies; the
gadget decides how each state looks, the focus look included. A `text`,
`time` or `icon` names its colour per state in `color_in`.

```rust
pub struct Look {
    pub base: Style,
    pub hover: Option<Style>,
    pub selected: Option<Style>,
    pub focused: Option<Style>,
    pub pressed: Option<Style>,
    pub disabled: Option<Style>,
}

pub struct Style {
    pub fill: Option<Color>,
    pub border: Edges<Option<Color>>,
    pub border_width: Option<f32>,
    pub radius: Option<Radius>,
}
```

## Primitives

| Primitive | What it is |
|---|---|
| `div` | Flex or grid container with layout, look, state variants and overflow per axis |
| `text` | Text with size, weight, family, colour, a line limit, highlights, an alignment (`start`, `center`, `end`) and whether it wraps; a text that does not wrap keeps each line whole for a parent that clips or scrolls it |
| `time` | A point in time with a style (relative, date, date and time), which the host formats and keeps current with its clock; it takes the text props size, weight, family and colour |
| `icon` | An icon, `sm` 16 px, `md` 20 px or `lg` 28 px (an emoji at 80 % of that) |
| `image` | An image |
| `markdown` | Markdown with links; each link is a tab stop |
| `virtual_list` | A virtual list, `VirtualList` (see below) |
| `virtual_grid` | A virtual grid, `VirtualGrid` (see below) |
| `actionable` | Makes its subtree one entry that can be selected and clicked, with a key, actions and an accessibility label |
| `tabgroup` | Groups the actionables inside it into one tab stop |
| `overlay` | A modal dialog over the view |
| `animate` | Animates its one child: `pulse` (opacity, shown only after the host's loading wait of 150 ms), `slide` (moves the child within its parent), `spin` (rotation, only around an `icon`, since GPUI rotates only SVG) |

### Virtual collections

- A `virtual_list` declares `row_height` and `section_height` (the height of a
  section header, such as "Today" above the rows of today) in points, each
  from 16 to 400. A row is
  any tree of primitives, cut to the row height. The host computes the
  place of every row from the two heights and the order of rows and
  section headers, without measuring. With `scroll_x` its rows scroll
  sideways together instead of being cut at its edge; it is then as wide
  as the widest row it has drawn so far.
- A `virtual_grid` declares a minimum cell width and an aspect ratio. The host
  takes as many columns as cells of the minimum width fit, shares the
  width evenly between them and derives the cell height from the aspect
  ratio.
- Both draw only the rows in view and ask the gadget for windows of rows,
  as in API 0.11.
- Both take a `placeholder` tree, drawn for every row or cell the gadget
  has not sent yet.

## Interaction and keyboard

### Actionables

An `actionable` wraps any subtree, which then is one entry: an icon with
a title and a subtitle is selected as a whole and has its actions. It
carries a key, an accessibility label and actions in the slots `Primary`,
`Secondary`, `Copy`, `Reveal`, `Delete` and `OpenSettings`. The host
handles click, Return and focus. List rows and buttons are actionables.
Moving the pointer over an actionable in a group selects it.

### Tab stops

The tree is not changed for the keyboard. While drawing, one walk
collects the tab stops in tree order with one rule:

> When the walk meets an actionable, the actionable joins the stop of the
> tabgroup the walk is in. Outside any tabgroup it gets a stop of its own.

A stop with one member and a stop with several are the same type,
`TabStop`. Tab moves between stops. Inside a stop the arrows move the
selection between its members; a stop with one member has no neighbour.
Other stops in the same list:

- a `virtual_list` or `virtual_grid` is one stop, whose members come from its
  geometry;
- a scrolling `div` is a stop without members, and the arrows scroll it;
- every markdown link is a stop.

Rules for `tabgroup`:

- A tabgroup has no kind. Which arrows move its selection follows from
  where its members are: members in one column take up and down, members
  in one row take left and right, all others take all four arrows.
- A tabgroup without actionables is refused.
- A tabgroup inside a tabgroup is refused, and so is an actionable inside
  an actionable, whose click would run both.
- `active` marks the group that gets the search field's arrows. Without
  it, the first group in tree order is active.

### Neighbours

- Inside a tabgroup, the host finds the neighbour from the bounds of the
  members in the last frame, which each actionable reports after layout.
  Right is the member that overlaps vertically and has the nearest left
  edge to the right; down is the nearest member below, and on a tie the
  one with the nearest centre. Without one, the selection stays.
- In a virtual list or grid, the neighbour is index arithmetic from its
  geometry: right is `i + 1`, down is `i + columns`.

### The search field

While the search field has focus, the keys the active group takes go to
that group: its arrows, PageUp, PageDown and Return. The field keeps
everything else, the arrows the group does not take included. A
character typed while a group has focus goes back to the search field.

A scrolling `div` can mark itself `scroll_from_field`, at most one per
view. While the search field has focus, Ctrl+D and Ctrl+U scroll that
`div`. The split with detail marks its detail.

### Overlay

An `overlay` sits on view level. One is open at a time. The host draws the
scrim and the frame and keeps focus inside. Escape closes it and tells the
gadget. Its content is built from primitives, its buttons are
actionables. The host draws its own confirmation of destructive actions
with the same overlay component.

## Roots

| Root | What it holds |
|---|---|
| view | A tree of primitives |
| inline | A tree of primitives and a score. The host shows it above the search results in its inline frame, 56 to 140 pt high, as the first tab stop. |
| results, catalog | Data records of result rows: title, subtitle, icon, keywords, accessories, actions, and for results a score. The host merges and sorts the rows of all gadgets, marks the matches and draws every row with the shared `list_entry`. |
| stats | A tree of primitives that the stats item of the gadget's settings page shows; display only, without actionables |

The inline carries actions in the six slots as a whole and holds no
actionables of its own. A view has no inline kind. The SDK's `card` looks
like the inline frame, and the host draws its inline frame with the same
component.

## Shared components

Built from primitives in `torchsnap_ui_kit::components`, used by the SDK
and by the host: list entry, `card`, facts, badge, group, empty state,
status line, split with detail, button, divider, spacer, code, progress,
spinner, placeholders, dialog frame. Each is a function that returns a
`Primitive<A>`, sized as the host drew the kinds of API 0.11.

- **Code** is a `virtual_list` with one `mono` text line per row, so only
  the lines in view are drawn; a line keeps whole and the rows scroll
  sideways (`scroll_x`). It sends its first 512 lines (the row cap
  of a list) and the count of all; the host asks for the rest as the user
  scrolls. Wrapped code takes the room each line needs, which equal rows
  cannot, so it is one `text` in a scrolling `div`. For 5 000 lines in a 600 by 400 point pane,
  one `text` element took 6.4 ms a frame, the windowed code view 0.3 ms.
- **Progress** is a track `div` with an inner `div` whose width is a
  fraction. The indeterminate state uses `animate`.
- **Split with detail** keeps its facts as a footer at the bottom of the
  detail pane. An image in a row of the detail takes at most a third of
  the row and at most 240 points.
- **Placeholders** are `div`s with the `placeholder` fill in an `animate`
  `pulse`. Before a view's first tree arrives, the host draws the
  placeholder component with the renderer. Every placeholder shows after
  the same wait of 150 ms, the wait of a `pulse`. Under the system's Reduce
  Motion setting `animate` stands still, and the wait holds.
- The SDK exposes the heights of its components as constants, such as
  the row height of the list entry.

Outside the tree and owned by the host: the search field, the footer with
the action hints, and the confirmation of destructive actions.

## Wire format

Every props type implements `PrimitiveProps`:

```rust
pub trait PrimitiveProps: Serialize + DeserializeOwned + Clone {
    /// The primitive's name on the wire, such as "div".
    const KIND: &'static str;

    /// The key, when the primitive has one.
    fn key(&self) -> Option<&Key> {
        None
    }

    /// Checks what the type cannot express, such as bounds, lengths and
    /// fractions between 0 and 1, and reports each problem.
    fn check(&self, report: &mut Report);
}
```

The host reads a tree with `Primitive::from_wire(&tree, "view", &caps)`,
from the trait `FromWire` of `torchsnap-gadget-ui-host`; the second
argument names the root in a refusal. It repairs nothing: any problem
`check` reports, and any other broken rule, refuses the tree with the
node's path and the reason, so the author fixes the tree where it is
made.

Every text field of the props is a `Line` (a label, a title, an alt
text) or a `Block` (the text of `text`, the source of `markdown`), from
`torchsnap_ui_kit::text`. A line is at most 256 graphemes, a block at
most 128 000 characters, and neither holds control, bidi or invisible
characters; a block keeps line breaks and tabs. `Line::new` and
`Block::new` take a text that already fits and give the reason when it
does not. `Line::sanitized` and `Block::sanitized` make text from data,
such as a copied clip, fit: they clean it and cut it to the limit,
ending in an ellipsis. On the wire both are plain strings; reading one
checks it like `new`, so an unfit text fails the strict decode with the
field's path.

A node is an object with the primitive's name as its only key and the
props as its value. Fields left out take their defaults; a field without
one, such as the `child` of an actionable, is required. What a primitive
shows is a field of its props, such as the `text` of a `text`. A
primitive that holds primitives holds them in its props too, `children`
of a `div` or `child` of an actionable.

```json
{ "div": {
    "key": "clip-42",
    "layout": { "axis": "horizontal", "align": "center" },
    "look": { "selected": { "fill": "selection", "border": { "left": { "accent": 9 } } } },
    "children": [
      { "icon": { "icon": { "hero-icon": "clipboard" } } },
      { "text": { "text": "Hello world", "size": "base", "max_lines": 1 } }
    ]
} }
```

- Every wire type refuses unknown fields (`deny_unknown_fields`). A gadget
  for a newer API is already refused at load (ADR 0090), and dropping a
  field is a break the released-API check reports (ADR 0100).
- The types use no `#[serde(flatten)]` (ADR 0113).

## Versioning

The primitives are gadget API 0.12: both WIT packages, the SDK and
`api = "0.12"` in the manifest. The host refuses gadgets for 0.11 at
load.

The released-API check compares the WIT and the manifest schema with the
copy of the last release. The tree has no generated vocabulary and no
check against a released copy.

The copy in `gadgets/released-api/` was never released. When 0.12 is in
place, the copy becomes the live contract of 0.12 and
`accepted-breaks.toml` is emptied. The release check in
`just/release.just`, which falls back to the copy of the commit that
added the list when no earlier tag carries one, then falls back to the
commit of that reset instead. Until then no new entries are written.

## Planned after the conversion

- `input` (text field) and `slider` as primitives. Their state lives in
  the host; the gadget gets the value as an event. An `input` takes focus
  from the search field when Tab reaches it. How the value goes from the
  renderer through the tree's owner to the gadget is open and is
  discussed before `input` is built.
- Select as a shared component: an actionable that opens an overlay
  anchored to it, with a list. The overlay then also opens anchored to an
  element, not only as a dialog.
- A settings page item of the type `view`. The page of a gadget stays
  data (ADR 77), and a `view` item shows a tree of primitives at any place
  on it, with actionables for buttons.
