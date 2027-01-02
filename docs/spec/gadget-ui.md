# Gadget UI

This specification describes the gadget UI: a small set of layout
primitives that the host renders, and components built from them that
host and gadgets share. ADR 0035 records the decision. The host, the SDK
and the bundled gadgets implement it.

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
on, and the corners of a rounded `div` that the node stands in (see
"Divs"). Each primitive has a module with one `render` function, and the
dispatch to them comes from the kit's list, so a primitive the renderer
does not draw fails to compile:

```rust
match primitive {
    Primitive::Div(props) => div::render(props, context, owner, window, cx),
    Primitive::Text(props) => text::render(props, context, owner, window, cx),
    // one arm per further primitive
}
```

What only the owner of a tree knows comes from a `TreeOwner`: running an
actionable's action, closing an overlay with its `dismiss` command, the
state of an actionable (selected, focused), the selected row or
cell of a list or grid by index, the picture of an image or a picture
icon (ready, on its way, or failed), the parsed document of a markdown,
opening a link, the pointer moving over an actionable, the time, and the
area an overlay darkens. Whether an actionable is disabled is the
tree's own flag, not the owner's. Only the actionable state and the time
have no default in the trait; every other call does nothing, or answers
with no selection, no document and a failed picture, so the owner of a
tree that only shows overrides what it serves. The renderer reports back in a `FrameReport`
what the owner needs of each frame: the bounds of each actionable, the
columns and the items in view of each list or grid, the scroll handle of
each scrolling `div`, list and grid, the box of each image, the focus
handle of each tab stop and the markdown link that has focus. A hook
tells the owner when the frame is laid out and the report is whole.

The owner of a view's tree is built anew for each frame from what the
launcher holds and hands what the user does to the launcher, which sends
a command to the gadget's session. The host runs the action its own table
holds for the actionable's path, not the command in the tree drawn. An
inline view's owner only shows: the launcher runs the inline's actions
from its own keys and clicks. Both hand an image the picture of the
source the tree drawn names, decoded for the box the frame before gave
the image, never the picture another source left at the same path; a
picture the launcher already holds for a new box or path draws in the
next frame.

### State

- **What a gadget shows** lives in the gadget. The tree is a function of
  it.
- **State only an element needs**, such as a scroll offset or a focus
  handle, comes from `window.use_keyed_state(id, …)`. GPUI keeps it while
  the element is drawn in consecutive frames and drops it after. For a
  scrolling `div`, a list, a grid and a tab group the id is the view
  session and the node's key path, the keys of its keyed ancestors and
  its own key (ADR 0048): a new tree that moves unkeyed nodes around one,
  such as a banner that appears above it, keeps its scroll offset, its
  focus and, for a list or grid, the rest it scrolled to and the width of
  its widest row. The host refuses two scrolling `div`s, tab groups,
  lists or grids with one key path, across the whole tree, the overlay
  included. A lone actionable's key path need not be unique (two cards
  may each hold a button keyed `open`), so its focus goes by its path, as does the state of an `overlay`, an
  `animate`, a `time` and an `image`, which have no key. A gadget gives every element with state (scrolling
  `div`, actionable, tab group) a key that stays the same from tree to
  tree.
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
  have the minimum size 0, a `text` that wraps the minimum width 0. In a
  row, a wrapping text shrinks to the room its neighbours leave, down to
  nothing, and wraps there; a short label does too and then breaks
  mid-word. A label that must stay whole goes in a `div` with
  `shrink: 0`.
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
  its start line. Free track sizes are not offered. A child's `span` and
  `start` count along the grid's tracks only, columns or rows: `span: 2`
  in a grid of columns takes two columns of one row, and `start: 3` the
  third column of the row it lands in. Under a flex parent they do
  nothing.
- An `actionable` and a pulsing `animate` draw an element of their own
  around their child, which takes over the child's sizing in the parent:
  its span and start, grow, shrink, basis, sizes, minimum and maximum
  sizes and aspect, as the child would have them there, and the child
  fills it. A `div` that clips or scrolls on an axis gives that element
  the minimum size 0 there unless it names one. So a `div` with `grow`
  under an actionable takes the free room of its flex row, and a spanning
  `div` makes the actionable span. In a row or cell of a list or grid,
  which places nothing, the actionable is the cell, and its child sizes
  itself in it as it would in the cell. A sliding `animate` fills its parent, since its child moves
  across the parent: it takes only the child's span and start, and the
  child keeps its sizes against the parent. A `spin` and a tabgroup draw
  no element of their own.
- `overflow` is set per axis with CSS's values: `visible` (the content
  shows outside the `div`, the default), `hidden` (cut at the edge),
  `scroll` (scrolls, the scrollbar and its track always show, in every
  window) and `auto` (scrolls, with a scrollbar when the content is
  larger, which shows as a list's does, see "Virtual collections").
  Where a bar always shows, which includes every `scroll` axis, the
  content ends before its 12 point strip, beside the bar of a vertical
  axis and above the bar of a horizontal one. A `div` that scrolls is a scroll container and a tab
  stop, and the host draws its scrollbar. The clip is a rectangle: it
  does not follow the `div`'s rounded corners, see "Divs".
- A view is as high as its content, at most as high as the area it is
  shown in, and the launcher's height follows. In the launcher a view gets
  the whole area when its root `div` sets `min.height` to `Fraction(1.0)`,
  and while a dialog is open over it.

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

The steps are all the text sizes of the theme. `torchsnap-ui` draws text
with the same type (`TextSize`).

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
| Border | `none` or one colour |
| Border sides | the sides that have the border: any of top, right, bottom, left; all four when a look sets a colour and no sides |
| Border width | points, 0 to 4, for every side that has a border; 1 when no look sets one |
| Radius | `none`, `sm` 4 px, `md` 6 px, `lg` 8 px, `xl` 12 px, `2xl` 16 px, `full` |

A size is `auto`, points or a fraction. A gap and a padding are points or a
fraction. A border width is points.
The steps of the theme (text sizes, icon sizes, radii) take the names of
the text scale, `2xs` to `3xl`; each kind offers the steps its theme has.
The radii are all the radii of the theme. A `clear` border keeps an
edge's room in the states where it has no colour, so a selection edge
moves nothing.

GPUI draws one border colour per element, so a look has one border
colour and a set of sides, not a colour per side. A state that sets a
colour without sides keeps the sides of the look under it, and a state
that sets sides without a colour keeps its colour. A tree that names a
colour per side is refused when it is read.

GPUI clips the content of a `div` with a rectangle, so a child that fills
a rounded `div` at a corner would paint square over the curve. The host
rounds that child's own corners instead. A `div` with a radius hands the
children at its corners a curve per corner: its radius, or the curve it
received itself if that is larger, less the border on the two sides at the
corner. The first and the last child of the axis take the corners at their
end, a lone child all four, a middle child none. A child takes a corner
only if:

- the `div` is a flex line with `align` `stretch` that does not wrap, and
  has no padding on the two sides at that corner;
- the child fills the `div` across the axis: a `div` whose size and maximum
  there are `auto` or a share of 1 or more, an `actionable`, a `tabgroup`
  or a pulsing `animate` whose child does, or an `image`.

A grid `div` hands none on, and a scroll container neither takes nor hands
on any. A text, time, icon, markdown, virtual list or grid, sliding
`animate` and `overlay` takes none.

The host does not know the free room along the axis before layout. With a
`justify` other than `start`, or a `div` taller than its children, the
last child still gets the end corners of the `div`. A hover or pressed look
with a radius of its own replaces all four corners of the `div` it is on.
Plain containers of the host, such as the launcher's card, hand down
nothing.

### States

A `div` can name a deviation of its look for each state: `hover`,
`selected`, `focused`, `pressed`, `disabled`. It takes the state from its
nearest actionable ancestor, so the text inside a row can change its colour
when the row is selected. The host decides which state applies; the
gadget decides how each state looks, the focus look included. A `text`,
`time` or `icon` names its colour per state in `color_in`, the same five
states. Of `selected`, `focused` and `disabled`, the last that applies
wins, in that order; `hover` goes on top while the pointer is over the
actionable and `pressed` on top of that while it is pressed, a `pressed`
look or colour with or without a `hover` one. A disabled actionable runs
nothing: the host ignores the `hover` and `pressed` looks and colours of
everything inside it, which keeps the look or colour of its state. A
spinning icon takes no `pressed` colour: GPUI cannot rotate an icon that
tracks the pressed state.

Only an actionable is pressed, so the host refuses a `div` with a
`pressed` look outside every actionable, such as in a row without an
actionable at its root or in an inline view's content. A `hover` look
stands on any `div`; outside an actionable nothing shows it.

With `focus_ring` the host draws its focus ring round the `div` while the
actionable above is focused and not disabled: 2 points wide, 2 points
outside the `div`'s border, its corners grown by as much, in the theme's
focus ring colour. The ring takes no room, so nothing moves when it
shows; a clipping ancestor closer than 4 points cuts it. `check` refuses
it on a `div` that clips or scrolls.

```rust
pub struct Look {
    pub base: Style,
    pub hover: Option<Style>,
    pub selected: Option<Style>,
    pub focused: Option<Style>,
    pub pressed: Option<Style>,
    pub disabled: Option<Style>,
    pub focus_ring: bool,
}

pub struct BorderSides {
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
    pub left: bool,
}

pub struct Style {
    pub fill: Option<Color>,
    pub border: Option<Color>,
    pub border_sides: Option<BorderSides>,
    pub border_width: Option<f32>,
    pub radius: Option<Radius>,
}
```

## Primitives

| Primitive | What it is |
|---|---|
| `div` | Flex or grid container with layout, look, state variants and overflow per axis |
| `text` | Text with size, weight, family, colour, a line limit, highlights, an alignment (`start`, `center`, `end`) and whether it wraps; a text that wraps has the minimum width 0, so in a row it shrinks and wraps in the room left to it (see "Layout"), and a text that does not wrap keeps each line whole for a parent that clips or scrolls it. The highlights are UTF-16 offsets into the text, strictly ascending, without a cap on their count; the host refuses others as a bad value, and the renderer walks them in one pass with the characters |
| `time` | A point in time with a style (relative, date, date and time), which the host formats and keeps current with its clock; it takes the text props size, weight, family and colour |
| `icon` | An icon, `sm` 16 px, `md` 20 px, `lg` 28 px or `xl` 36 px; an emoji takes 80 % of a `sm` or `md` side, 24 px at `lg` and the whole side at `xl`, and its box clips it. An emoji is one grapheme cluster of clean text, not blank; a Heroicons name is 1 to 64 characters of `a-z`, `0-9` and `-`. The host refuses others as a bad value, and draws a fallback glyph for a well-formed name its set lacks |
| `image` | An image. While its picture is on its way, its box shows the placeholder fill, rounded, which pulses after the loading wait; a picture that does not come, such as one whose bytes the gadget never sent or that does not decode, keeps it, still, with the Heroicon `photo` in the muted text colour in its middle: two fifths of the box's height, 48 points at most, and only in a box at least 48 points wide and high. A picture `icon` does the same in its icon box, which is too small for the glyph. A key's picture is the newest bytes sent under it: when a call sends other bytes under a key the host holds, the new bytes replace the old ones and the view shows the new picture, and the host writes one `gadget.ui` warn record naming the key, once per key and session. The record says that the picture was replaced and that a new key for each picture is better practice, as a key whose picture changes is decoded again. Bytes equal to the held ones are the normal resend and write nothing |
| `markdown` | Markdown with links; each link is a tab stop, except inside an actionable and in a row or cell of a list or grid, where it is clicked only |
| `virtual_list` | A virtual list, `VirtualList` (see below) |
| `virtual_grid` | A virtual grid, `VirtualGrid` (see below) |
| `actionable` | Makes its subtree one entry that can be selected and clicked, with a key, actions and an accessibility label |
| `tabgroup` | Groups the actionables inside it into one tab stop, which starts on its `initial` member |
| `overlay` | A modal dialog over the view |
| `animate` | Animates its one child: `pulse` (opacity, shown only after the host's loading wait of 150 ms), `slide` (moves the child within its parent), `spin` (rotation, only around an `icon` whose source is `hero`, since the renderer turns only a Heroicon) |

### Virtual collections

- A `virtual_list` declares `row_height` and `section_height` (the height of a
  section header, such as "Today" above the rows of today) in points, each
  from 16 to 400. A row is
  any tree of primitives, cut to the row height. The host computes the
  place of every row from the two heights and the order of rows and
  section headers, without measuring. With `scroll_x` its rows scroll
  sideways together instead of being cut at its edge: each row keeps the
  whole width of its content, and the list is as wide as the widest row
  it has drawn so far, widening in the frame after a wider row comes into
  view. With `reading` its rows are
  lines to read, such as code, not items to choose: the list is a stop of
  Tab but never the active stop, it scrolls by pixels instead of by whole
  rows, and Ctrl+D and Ctrl+U scroll it (see "The search field"). With `active` a list takes the search field's keys
  (see "Tab stops"); a list marked `reading` and `active` is refused.
- A `virtual_grid` declares a minimum cell width, from 16 to 400 points,
  and an aspect ratio, from 0.25 to 4. The host takes as many columns as
  cells of the minimum width fit, at least one, shares the width evenly
  between them and derives the cell height from the aspect ratio. It
  takes `active` as a list does.
- The bounds keep every size of a collection above 0: the host refuses a
  row height or section height outside 16 to 400 points, a minimum cell
  width outside 16 to 400 points and an aspect outside 0.25 to 4, and so
  each of them at 0. A grid laid out at a width of 0, in a `div` of
  width 0, draws no cell; a grid draws none in the frame before it knows
  its width either.
- A list or grid is at most 2^24 (16 777 216) points high, as GPUI's
  scroll offsets are `f32` points, which hit every whole point up to
  2^24 and miss them beyond. A list's height is its rows times its row
  height plus its section headers times their height, so 1 048 576 rows
  of 16 points or 299 593 of 56 pass and one more is refused. A grid's
  height counts each cell as `2 × min_cell_width / aspect` points high:
  every column is narrower than twice the minimum cell width, in a pane
  of any width, and a grid has at most a row per cell.
- A list without `reading` and a grid scroll by whole rows (a grid by its
  rows), and a section header counts as a row. A list marked `reading`
  scrolls by pixels: the wheel and the trackpad move it by their own
  deltas, a dragged scrollbar rests where it is dropped, Ctrl+D and
  Ctrl+U move it by half its height, and it remembers no rest. The rest
  of this bullet is about the lists and grids that snap. A wheel moves one row per line; a trackpad's motion
  adds up until it makes a row, so a slow swipe still scrolls and a fast
  one moves several rows. Where the list rests depends on the way it
  moved. Scrolled down, by the wheel, the trackpad, PageDown, Ctrl+D or
  a selection moving down, it rests with the bottom row or header whole
  and flush with the bottom edge; the top one may be cut. Scrolled up, it
  rests with the top row or header whole and flush with the top edge;
  the bottom one may be cut. So the last row ends flush with the bottom
  at the end of the list, and no room is left below it. A step from a
  cut edge first makes that row whole. A selected row that comes in from
  above brings its section's header with it when it is the section's
  first row. A row taller than the list rests with its top at the top,
  and on the next step down with its bottom at the bottom. A dragged
  scrollbar, a list of another height and a new tree let the list go to
  the nearest row top, never past the end.
- The scrollbar of a list or grid lies over its right edge. In the
  launcher it shows only while the pointer is in the 12 point strip along
  that edge or drags the thumb, not while the list scrolls, and it fades
  once the pointer has left. It does so whatever the system's setting
  says, so a mouse that is attached or not changes nothing, and it takes
  no strip. The launcher's result list and a scrolling `div` of a view in
  the launcher show their bars the same way, except the `div` with
  overflow `scroll`, whose bar always shows. A gadget cannot choose how
  the bar of its lists, grids and scrolling `div`s shows (todo
  `01M8XSVA1EHQ2PDZ4HD0T6N9CE-let-a-gadget-choose-how-the-scrollbar-of-its-scroll-views-shows.md`).
  In the host's other windows, such as the settings pages (a view on a
  gadget's page included), their sidebar, select menus and the update
  notes, a bar follows the system. On a system that hides idle bars it
  shows as in the launcher. A system set to show scrollbars always shows
  it always, and then each bar of a list that scrolls has a 12 point
  strip of its own beside the rows, or under them for the bar along the
  bottom edge. At both ends of its track a bar leaves a gap of 2 points,
  so the thumb's rounded end does not touch the edge of the area.
- Both draw only the rows in view, and compute where a row lies from its
  index, the row height and the section headers above it: what a frame
  costs grows with the rows in view and the sections, not with `total`. A view's `view`
  returns every row of
  its lists and grids, built or as a `RowSource` that builds the rows of
  a range, and the SDK, which calls `view`, cuts the finished tree with
  `torchsnap_gadget_ui::excerpt` before it sends it. Every list or grid
  goes as an excerpt, the one the host asked for at its key path: at most
  512 items and 1 000 nodes. It always carries the count of all its items
  as `total` (the tree is refused without it) and the index of its first
  sent item as `offset`. An excerpt of a short collection is the whole
  collection from offset 0. The host asks for other excerpts as the user
  scrolls. On the wire a source is the list of the rows sent, as built
  rows are.
- The cut builds only the rows an excerpt sends. A node budget is spent
  by the nodes of each row, and a source tells them only by building the
  row, so the cut asks the source for one row first, then for as many
  rows as the rest of the budget holds at that row's size, and so on
  until a row does not fit or the ask's `count` is reached. A source is
  built for the rows sent plus the one that did not fit. When an excerpt
  would run past the end, it grows backwards from the last row up to
  `count` items. To find the key an excerpt centres on, the cut builds
  the rows before that key, 256 at a time.
- An excerpt centres on the key of a `select` effect, in the collection
  the effect names or else in the first collection in tree order that
  holds it; else it starts at the top after
  a query change; else, as the view opens, it centres on the item the
  host remembered; else it starts where the host asked. A collection the
  host has not asked about sends the items from the top that the node
  budget holds, at most 512: all of a short one.
- Each excerpt takes up to 1 000 nodes. A tree that still holds more than
  the 2 000 nodes the host takes goes as it is; the host refuses it, and
  the SDK logs its node count. An excerpt whose first wanted row alone is
  over the 1 000 nodes sends no row, and the SDK logs the row's node count
  and the budget: a row stays under the budget.
  A list or grid higher than the host scrolls is logged the same way
  before the host refuses it.
- A row or cell has one action. A selectable row or cell is an
  `actionable` at its root, and its key is the item's key: selection,
  `select`, the item remembered for the way back and frecency all go by
  it. The row's further actions run through its slots (the slot keys and
  the footer). The host refuses an actionable anywhere else in a row or
  cell: inside its `div`, behind an `animate` or as a second one. A row
  without an actionable shows no selection and runs nothing.
- Both take a `placeholder` tree, drawn for every row or cell the gadget
  has not sent yet. While the selection rests on an item not sent yet,
  its placeholder is drawn in the selected state.

## Interaction and keyboard

### Actionables

An `actionable` wraps any subtree, which then is one entry: an icon with
a title and a subtitle is selected as a whole and has its actions. It
carries a key, an accessibility label and actions in the slots `Primary`,
`Secondary`, `Copy`, `Reveal`, `Delete` and `OpenSettings`. The host
handles click, Return and focus. List rows and buttons are actionables.
In a list or grid an actionable stands only at the root of a row or cell,
which it makes selectable (see "Virtual collections"). Moving the pointer
over an actionable in a group selects it.

A `disabled` actionable runs nothing: the host's tables keep it, but no
click, Return, slot key or activation runs one of its actions, and the
footer names none. The stop walk passes it: it is no stop of its own and
no member of a tabgroup, so Tab and the arrows skip it, and a tabgroup
whose actionables are all disabled is no stop. The rules that refuse a
tree count it as any actionable, so a tree stays valid while its buttons
turn disabled. A disabled row of a list or grid stays selectable, as the
arrows walk the rows by index, and runs nothing.

An actionable's optional `query_preview` is one line of text (`Line`, so a
newline is refused) that the launcher's search field shows in place of the
user's query, with the cursor at its end, while three things hold: the user
moved the selection onto the entry since the query last changed (a key or
the pointer; the entry a new query selects by itself does not count), the
tree on screen answers the query that stands, and the field still holds
exactly the search the list shows. The view hears nothing while the preview
shows, and its highlights follow the query. The first edit makes the shown
text the field's text and sends one `query-changed` with the edited text; a
cursor key adopts it without a search. Escape dismisses the preview until the
selection moves. The host keeps it in the `actionables` table next to the
label. A disabled entry shows none, and a blank preview is refused by the
check.

### Tab stops

The tree is not changed for the keyboard. One walk, the kit's
`torchsnap_ui_kit::stops`, decides the tab stops in tree order, naming
each by the path the renderer names its element by. The host's check
refuses a tree with the first placement this walk refuses, and the
renderer builds its stops and hands out its focus handles by what the
walk yields, so a tree the host accepts behaves as the check read it.
The walk has one rule for actionables:

> When the walk meets an actionable, the actionable joins the stop of the
> tabgroup the walk is in. Outside any tabgroup it gets a stop of its own.

The walk goes down through `div`s, `animate`s, tabgroups and the overlay.
An actionable's child and the rows, cells and placeholder of a list or
grid are leaves: nothing there is a stop, and the renderer gives nothing
there a focus handle. A markdown link in a leaf is opened with the
pointer or by assistive technology, and Tab passes it. What only works as
a stop is refused in a leaf: a tabgroup, a scrolling `div` (and so the
`div` marked `scrolled_by_search_field`), a list, a grid and an overlay; inside
an actionable, an actionable too, and in a row or cell every actionable
but the one at its root.

A lone actionable and a tabgroup are the same kind of stop, the kit's
`Stop::Group`. Inside a stop the arrows move the selection between its
members; a stop with one member has no neighbour. Other stops in the same
list:

- a `virtual_list` or `virtual_grid` is one stop, whose members are its
  rows or cells, with neighbours from its geometry; the actionables of its
  rows are no stops of their own;
- a scrolling `div` is a stop without members, and while it has focus the
  arrows scroll it by a line and PageUp and PageDown by its height;
- every markdown link outside a leaf is a stop.

While the tree shows an overlay, Tab and the search field reach only the
overlay's stops. The stops behind it stay known, hidden: they keep their
selections through the trees the overlay shows in, so once the overlay
goes the view is where it was. An excerpt asked for meanwhile and the
item remembered for the way back go by those hidden selections, the
latter by the hidden stop that takes the field's keys once the overlay
goes.

The renderer gives every stop a focus handle that Tab stops at, so Tab
and Shift+Tab move between the stops in the order GPUI keeps for them,
inside the launcher card's focus trap. GPUI's Tab visits every handle of
the window, so while the tree shows an overlay the stops behind it take
none. A tree drawn without stops, as an inline view is, takes no focus
handle, and the focus stays in the search field. Real focus is the only
source of which stop counts: it is read live from the handles, and the
focused element carries the key context that routes the keys. The host
keeps no second record of a current stop; whether one is needed is
decided with the design of a text `input` primitive.

A selection lives under its stop's key path, the keys of the stop's keyed
ancestors and its own, so it survives a new tree that moves unkeyed nodes
around the stop. Inside the stop it follows its member's key; when that
key is gone it keeps its place, clamped to the members left. While Tab
has put the focus on a tabgroup, list or grid, everything that reads the
selection goes by that stop's, and else by the active stop's: the
arrows, Return, the slot keys and which of them are enabled, Left and
Right of a grid, the footer, the view's `selection-changed`, the dwell
and the item remembered for the way back. Tab, Shift+Tab or a click that
puts the focus on a stop, also on its empty area or frame, whose
selection differs from the one that counted is the user's move of
the selection, as an arrow is: the view's `selection-changed` carries the
move's stamp, and the entry's `query_preview` shows in the search field
as it does after an arrow. The focus going back to the field, as when the next tree no longer
holds the focused stop, tells the view the active stop's selection.

A key is unique only among its siblings, so the view's
`selection-changed` carries the key path of the stop the selection rests
in beside the key, and a `select` effect may name the stop's key path.
A `select` without one selects in the first stop in tree order that
holds the key.

A selection that moves by key scrolls into view: a list's or grid's row
or cell into the list or grid, and a tabgroup's member into the nearest
scrolling `div` around the group. By key means an arrow or page key, a
`select` effect, the item remembered for a view that opens again, the
first members a new query selects, and a new tree that holds the
selected key at another place. The pointer selects without scrolling,
so pointing at a row the edge cuts selects it where it is. A list or
grid shows its selection in the first frame it is laid out in; a
tabgroup leaves the scroll area where it is until its selection moves
by key.

Rules for `tabgroup`:

- A tabgroup has no kind. Which arrows move its selection follows from
  where its members are: members in one column take up and down, members
  in one row take left and right, all others take all four arrows.
- A tabgroup without actionables is refused; disabled ones count.
- A tabgroup holds actionables and the `div`s, `animate`s and markdown
  around them. A tabgroup, a list, a grid or an overlay inside it is
  refused: each keeps stops of its own, so the group would hold none of
  what stands in it. An actionable inside an actionable is refused too,
  as its click would run both.
- A scrolling `div` as the tabgroup's child, directly or through
  `animate`s, is refused: the `div` is a stop of its own and cannot be the
  group's element too. A `div` around it makes the group's element, and
  the scrolling `div` inside is the next stop.
- `active` marks the stop that gets the search field's keys: a tabgroup,
  a list or a grid, such as the second of two lists (the `active` field
  of the kit's `List` and `Grid`). Without a marked stop, the first tabgroup, list or grid in
  tree order is active; a list marked `reading` is never active.
- `initial` names the key of the member a group selects when it first
  appears and when the host starts its selection over, as after a query
  change. Without it, the first member is selected. A key that names no
  member of the group is refused.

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
that group: its arrows, PageUp, PageDown and Return. A tabgroup takes the
arrows its members' places give it (see "Tab stops"), a list Up and Down,
and a grid all four while it has more than one column. The field keeps
everything else, the arrows the group does not take included. PageDown
and PageUp move a list's or grid's selection by the rows in view, and a
tabgroup's to its last or first member. A character typed while a stop
of the view has focus goes back to the search field: the field takes the
focus and the character. Shortcuts, whitespace (Space presses the focused
control) and keys typed under an overlay stay where they are. The host
puts that first character into the field itself, so it cannot start a
dead-key or IME composition; the composition starts with the next key.

A vertically scrolling `div` can be marked `scrolled_by_search_field`. Only
the view's author sets the mark. No component and no primitive carries it,
the kit's scroll area and `list_with_detail` included, so a view may hold
several scroll areas. At most one `div` per layer is
marked, one in the view's base layer and one inside each overlay, and the
host refuses a second in the same layer. While the search field has focus,
Ctrl+D and Ctrl+U scroll the marked `div` by half its height. The
clipboard history marks the scroll area of its detail. A view without a
marked `div` scrolls its first list marked `reading` from the field instead, such as
code that does not wrap. Such a list moves by half its height in
points, as a scrolling `div` does. A scroll area nobody marks gets no
Ctrl+D or Ctrl+U. While the tree shows an overlay, only the marked
`div` or list inside the overlay counts, as the scrim covers the rest.
The footer names Ctrl+D and Ctrl+U while what they scroll holds more than
it shows.

### Overlay

An `overlay` sits on view level. One is open at a time. An overlay inside
an actionable, a tabgroup, or a row or cell of a list or grid is refused:
the stop walk does not take the overlay's stops from there, so nothing
would keep Tab inside it. The host draws the
scrim and the frame and keeps focus inside. The scrim darkens the
launcher's whole card, search row and footer included, wherever the
overlay sits in the tree, and the dialog stands centred on it. While an
overlay is open, the host's confirmation or a view's, the card is hidden
from assistive technology and only the dialog is reachable; the dialog
stands beside the card in the accessibility tree. Escape closes it and
sends its `dismiss` command wherever the focus is, also on the search
field or after the focused button left the tree; the search field then
takes the focus. Its content is built from
primitives, its buttons are actionables. Under an overlay the footer's
Escape hint names the label of the overlay's first button whose primary
command is the `dismiss` command, and else says "Cancel". The host draws
its own confirmation of destructive actions as the kit's dialog through
the same renderer, with messages of its own: in the danger tone, with the
warning icon `exclamation-triangle`, `<label>: <title>?` as its title and
no message, the action's label on the confirm button and Cancel beside
it. Its two buttons are one tabgroup; Tab and the arrows move between
them.

## Roots

| Root | What it holds |
|---|---|
| view | A tree of primitives |
| inline | A tree of primitives and a score. The host shows it above the search results in the kit's `card`, 56 to 140 pt high, as the first entry of the results' selection; the focus stays in the search field. |
| results, catalog | Data records of result rows: title, subtitle, icon, keywords, actions, and for results a score. The host merges and sorts the rows of all gadgets, marks the matches and draws every row with the shared `list_entry`. |
| stats | A tree of primitives that the stats item of the gadget's settings page shows; display only, without actionables |
| settings view | A tree of primitives that a `view` item of the gadget's settings page shows. The rules of a view's tree apply, and the tree holds no `virtual_list`, `virtual_grid`, scrolling `div` or `overlay`. |

The inline carries actions in the six slots as a whole and holds no
actionables of its own. A view has no inline kind. The host draws the
inline as the SDK's `card` around the tree, inside an actionable without
actions that shows the selection on the card. The card centres a short
child at its least height and grows with a taller one; a child that does
not fit 140 pt keeps its start, and the card cuts its end.

## Shared components

Built from primitives in `torchsnap_ui_kit::components`, used by the SDK
and by the host: list entry, `card`, facts, badge, group, empty state,
status line, list with detail, button, horizontal and vertical
divider, spacer, column, scroll area, code, long text, progress, spinner,
placeholders, dialog. Each is a function that returns a `Primitive<A>`.
A component with more than two inputs takes a struct with a `new` of
what it needs (`List`, `Grid`, `Code`, `LongText`, `Column`, `ListWithDetail`,
`ListEntry`, `Facts`, `Button`, `EmptyState`, `Dialog`); a text input converts
into a `Line` or `Block`, and lengths are `f32` points. The heights a
gadget lays out by are constants of `torchsnap_ui_kit::components`, in
points.

- **Code** has no label. Unwrapped, it is a `virtual_list` with one
  `mono` text line per row, so only the lines in view are drawn; a line keeps whole and the rows scroll
  sideways (`scroll_x`). The list is marked `reading`, so the field's
  arrows and Return pass it by, and Ctrl+D and Ctrl+U scroll it unless
  the view marks a `div` for them. It holds every line, and the excerpt cut sends a
  long one like any other list. Wrapped code takes the room each line needs, which equal rows
  cannot, so it is one `text` in a `div` as tall as its lines, which scrolls with what holds
  it, such as the scroll area of a detail. For 5 000 lines in a 600 by 400 point pane,
  one `text` element took 6.4 ms a frame, a virtualized list of lines 0.3 ms.
- **Long text** is the same list of lines in either font: a `LongText` has
  a key, its `lines` and a `family`, the normal font unless set. It has no
  label and does not wrap, as a list has rows of one height. Each line is
  a row of 20 points (`CODE_LINE_HEIGHT`) holding one text without wrap, in
  `base` (line height 20) for the normal font and `sm` (line height 16)
  for `mono`; the list is `reading` and has `scroll_x`, as the list of
  `code`. `LongText::new(key, text)` splits a `Block` at its line breaks,
  so it holds at most `MAX_BLOCK_CHARS` characters. `LongText::from_lines(key,
  lines)` takes one string a line, built lines or a `RowSource` that
  builds the lines of the range it is asked for: the whole text is never
  held, so the text has no bound but the excerpt the SDK sends. The 512 KiB
  of a tree's texts apply to that excerpt. A line break inside a string is
  drawn as a space. Wrapped long text has no component.
- **Progress** is a track `div` with an inner `div` whose width is a
  fraction. The indeterminate state uses `animate`.
- **List entry** sets its title in `base` and its subtitle in `sm`; with
  `EntryText::Small` they are one step smaller, `sm` and `xs`. Its icon,
  of any kind, is `xl` in `text_secondary` and fills the 36 point icon
  box. The subtitle is a text or a relative time (`Subtitle::Time`). An
  entry is 56 points high with one line of subtitle, 20 more for each
  further line, and 44 as `EntrySize::Compact`.
- **List with detail** puts a `List`, with its excerpt, sections and
  entry size, at its share of the width (a third, two fifths or a half)
  and gives the rest of the width and the whole height to the detail of
  the selected row. The detail pane has the divider to the list as its
  left border and no padding of its own. It clips, and it stretches the
  one primitive the gadget sends as the detail across its width. The
  gadget lays the detail out itself: the pane keeps the `grow` and
  `min.height` of the detail's root. The clipboard history's detail
  takes the pane's whole height (`grow` 1, `min.height` 0). It puts its
  content in a scroll area, `DETAIL_PADDING` from the pane's edges, and
  under it, out of the scrolling, a divider and its facts in cells. Its
  image takes the content's full width and the height of its aspect.
  Without a detail, while it is on its way or nothing is selected, the
  pane shows the detail placeholder.
- **Scroll area** is a keyed column that takes the free height of its
  parent and scrolls vertically. It is not marked `scrolled_by_search_field`:
  a view marks the one area Ctrl+D and Ctrl+U scroll from the search
  field, and a view may hold several.
- **Column** stacks its children, each as wide as the column, with a gap
  between them inside its padding.
- **Placeholders** are `div`s with the `placeholder` fill in an `animate`
  `pulse`. The entry placeholder, which a list draws for the rows it has
  not been sent, holds its shapes in a row that takes a selected entry's
  look, the selection fill and the accent edge, while the selection rests
  on it; that look stands outside the pulse, so it shows at once and
  stays still. Before a view's first tree arrives, the host draws one entry
  placeholder in its place, `placeholder_rows` with a count of 1. A first
  tree the host refuses leaves the view empty under the footer's reason.
  Every placeholder shows after the same wait of 150 ms, the wait of a
  `pulse`. Under the system's Reduce Motion setting `animate` stands still,
  and the wait holds.
- **Button** is an actionable around its label, and an optional `sm`
  icon, 32 points high or 24 as `ButtonSize::Small`. Its kind decides
  its look: quiet without a fill until the pointer is on it, outline with
  a border, filled with step 9 of a scale (`Filled(Accent)` for the one
  action a view suggests, `Filled(Danger)` for one that cannot be undone),
  or tinted on the pale steps of a scale for a second action beside a
  filled one (`Tinted`: step 3 as fill, 7 as border, 11 as text). While it is focused the
  host's focus ring surrounds it (`focus_ring`, see "Look"); its own
  look stays as it is.
- **Dialog** is an `overlay` whose frame the host draws. It takes a
  `tone` (a scale: neutral, accent, danger, warning, success or info), an
  optional icon, a title, an optional message and two actions, `confirm`
  and an optional `cancel`, each a label and a message. The icon is `lg`
  in step 9 of the tone, on the left; the title (`md`, semibold) and the
  message (`sm`, secondary text) stand to its right and wrap. Beside a
  title and a message the icon stands at the top, beside a title alone
  the title stands at the icon's middle. Below them, right-aligned,
  Cancel is an outline button and the confirm button is filled with step 9
  of the tone, its label in the tone's contrast colour. The buttons are
  one active tabgroup whose `initial` is the confirm button, so Return
  runs it. Escape sends the cancel message, or without a cancel, when the
  dialog only informs, the confirm message.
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

The host reads a tree with `from_wire(&tree, root, &caps)`, from the
trait `FromWire` of `torchsnap-gadget-ui-host`. `Root::View`,
`Root::SettingsView` and `Root::Stats` read a `Primitive`; `Root::Inline`
reads an `InlineTree`, the inline view's key, title, score, actions and content. A refusal
names the root. The host repairs nothing: any problem `check` reports,
and any other broken rule, refuses the tree with the node's path and the
reason, so the author fixes the tree where it is made.

Every frame lays out all the text a view's tree shows, so the strings
of one tree hold at most 512 KiB together (`Caps::tree_text_bytes`): every
string of every node (keys, labels, texts, markdown sources, alt texts,
image keys, icon values, section titles, action labels and commands)
and, for an inline view, its key and title. A tree with more is
refused (`RefusalKind::TooMuchText`). The cap is the most text a frame
lays out in about 8 ms; markdown of many short paragraphs costs more per
byte than other text.

The rows that answer a query and the entries of a catalog are checked
with caps of their own (`Caps::ANSWER`, `Caps::CATALOG`), which are
larger, as the result list draws only the rows on screen.

Stats, an inline view's content and the placeholder of a list or grid
are display only: they hold no actionable, tab group, overlay, virtual
list, virtual grid or scrolling `div`. An inline view's key is usable,
its title is not blank and its score is at most 1 000. Every action
command, and an overlay's dismiss command, stays within the cap on an
action's payload, and an action's label is one line of text, not blank.

The host and the renderer name a node by the same path
(`torchsnap_ui_kit::path`): its parent's path, a `/`, and the node's key,
or `#` and its position among its siblings for a node without one. A
key's `%`, `/` and `#` are written `%25`, `%2F` and `%23`, so no key
spells the path of another node. A row or cell of a list or grid takes
its index in the whole collection as its position. A list's or grid's
key path is the escaped keys of its keyed ancestors and its own, joined
by `/`; the host asks for each collection's excerpt by it, and the
renderer keeps the state of a scrolling `div`, tab group, list or grid
under it. Two of them with the same key path refuse the tree
(`RefusalKind::DuplicateKey`), whatever their kinds; two lone
actionables may share one.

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
    "look": { "selected": { "fill": "selection", "border": { "accent": 9 } } },
    "children": [
      { "icon": { "icon": { "hero": "clipboard" } } },
      { "text": { "text": "Hello world", "size": "base", "max_lines": 1 } }
    ]
} }
```

- Every name on the wire is snake_case: the primitives, their props, the
  tokens, the slots of an action set (`open_settings`) and the kinds of an
  icon (`hero`, `emoji`, `asset`, `favicon`, `app`, `data`,
  `launchable`), in a tree as in rows. Only a row draws a `launchable`
  icon. Anywhere else the host leaves it out and logs a warning.
- Every wire type refuses unknown fields (`deny_unknown_fields`). A row
  of a search answer or a catalog ignores a field it does not know, but
  its actions refuse one, as an actionable's do. A gadget
  for a newer API is already refused at load (ADR 0026), and dropping a
  field is a break the released-API check reports (ADR 0026).
- The types use no `#[serde(flatten)]` (ADR 0050).

## Versioning

The primitives are part of the gadget API and carry its version: both
WIT packages, the SDK and `api` in the manifest (ADR 0026). The host
refuses a gadget built for another minor version at load.

The released-API check compares the WIT and the manifest schema with the
copy of the last release in `gadgets/released-api/`; its README explains
the rules. The tree has no generated vocabulary and no check against a
released copy.

Before 1.0 a new minor is a hard cut (ADR 0026): across it the check asks
for no entries in `accepted-breaks.toml`.

## Planned

- `input` (text field) and `slider` as primitives. Their state lives in
  the host; the gadget gets the value as an event. An `input` takes focus
  from the search field when Tab reaches it. How the value goes from the
  renderer through the tree's owner to the gadget is open and is
  discussed before `input` is built.
- Select as a shared component: an actionable that opens an overlay
  anchored to it, with a list. The overlay then also opens anchored to an
  element, not only as a dialog.
- `input`, `slider` and the select component inside a settings view.
