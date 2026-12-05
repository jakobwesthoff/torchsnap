# Gadget UI

This specification describes the gadget UI of gadget API 0.12: a small set
of layout primitives that the host renders, and components built from
them that host and gadgets share. ADR 0078 records the decision. Until
the steps of [the plan](gadget-ui-plan.md) are done, the code implements
the high-level node kinds of API 0.11.

## Structure

A new GPUI-free crate under `gadgets/`, beside `gadget-ui`, builds both
natively and for WASM and holds three things:

- the props types of the primitives,
- a trait `Ui` with one method per primitive,
- the shared components, each a generic function over `Ui`.

```rust
pub trait Ui {
    /// What a primitive builds: a GPUI element in the host, a wire node in
    /// the SDK.
    type Node;
    /// What an actionable triggers.
    type Action: Clone;

    fn boxed(&mut self, props: BoxProps, children: Vec<Self::Node>) -> Self::Node;
    fn text(&mut self, props: TextProps, text: &str) -> Self::Node;
    fn actionable(&mut self, props: ActionableProps<Self::Action>, child: Self::Node)
        -> Self::Node;
    // one method for each further primitive
}

pub fn list_entry<U: Ui>(ui: &mut U, entry: ListEntry<U::Action>) -> U::Node {
    // builds icon, title and subtitle from primitives
}
```

Two backends implement `Ui`:

| Backend | `Node` | `Action` |
|---|---|---|
| `torchsnap-ui` (GPUI) | `AnyElement` | `WireCommand` when it renders a gadget tree, a launcher action in the host's own UI |
| the SDK | a node of the wire tree | `WireCommand` |

The host's own UI and the gadgets call the same components, so both look
the same through the same code. The GPUI backend hands a triggered action
to a `sink`: for a gadget tree the sink sends the command to the gadget
session, for the host's own UI it runs the launcher action.

The props of the primitives are the wire types. A change to them is a
change of the gadget API. What only the host needs lives in host
components outside the trait. No macros generate either side.

### The bridge

The host decodes and validates a gadget's tree, then renders it with one
function that has one match arm per primitive and passes the props to the
GPUI backend unchanged:

```rust
pub fn render_node(ui: &mut GpuiUi<'_, WireCommand>, node: &ValidNode) -> AnyElement {
    match &node.kind {
        Kind::Box(b) => {
            let children = b.children.iter().map(|c| render_node(ui, c)).collect();
            ui.boxed(b.props.clone(), children)
        }
        Kind::Text(t) => ui.text(t.props.clone(), &t.text),
        // one arm per further primitive
    }
}
```

### State

- **What a gadget shows** lives in the gadget. The tree is a function of
  it.
- **State only an element needs**, such as a scroll offset or a focus
  handle, comes from `window.use_keyed_state(id, …)`. GPUI keeps it while
  the element is drawn in consecutive frames and drops it after. The id
  is the view session and the node's key path, the keys of its keyed
  ancestors and its own key (ADR 0106). A gadget gives every element with
  state (scrolling box, actionable, tab group) a key that stays the same
  from tree to tree.
- **State the owner reads**, which is the selection of each tab group and
  the active group, lives in the owner's `Render` entity. For a gadget view
  the owner is the launcher, which reads it for Return, the footer,
  `selection-changed` and the view stack.

Most primitives are functions of the GPUI backend that return a styled
`div()`. List, grid, overlay and the scrolling box are `RenderOnce`
elements. A primitive gets an entity of its own only when it has
long-lived state with its own logic, such as the text field.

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
- Sizes (basis, min, max, width, height) are points, a fraction of the
  parent, or auto:

  ```rust
  pub enum Size { Auto, Points(f32), Fraction(f32) }
  ```

- A box lays out as flex or as grid. The grid has N equal columns or rows
  (`repeat(N, minmax(min, 1fr))`), and a child can span cells and name its
  start line. Free track sizes are not offered.
- `overflow` is set per axis: `visible`, `clip` or `scroll`. A box that
  scrolls is a scroll container, the host draws its scrollbar, and it is a
  tab stop.
- A view is as high as its content, at most as high as the area it is
  shown in, and the launcher's height follows. A view can ask for the full
  height at its root.

## Look

The look is set only through tokens. The host maps each token to the
theme.

### Text

| Axis | Values |
|---|---|
| Size | `2xs` 10 px, `xs` 11 px, `sm` 12 px, `base` 14 px, `lg` 16 px, `xl` 20 px, `2xl` 28 px |
| Weight | `regular`, `medium`, `semibold` |
| Family | `sans`, `mono` |
| Tone | `normal`, `muted`, `accent`, `success`, `warning`, `danger` |

The theme's 13 px and 18 px sizes stay internal. The text steps of
`torchsnap-ui` (`TextStep`) use the same scale.

### Boxes

| Token | Values |
|---|---|
| Fill | `none`, `subtle`, `raised`, `accent`, `selection`, a muted fill per tone |
| Border, per side | `none`, `subtle`, `strong`, `accent` |
| Radius | `none`, `small`, `medium`, `full` |
| Gap and padding | `none` 0, `xs` 4, `sm` 8, `md` 12, `lg` 16, `xl` 20, `2xl` 24 pt |

### States

A box can name a deviation of its look for each state: `hover`,
`selected`, `focused`, `pressed`, `disabled`. It takes the state from its
nearest actionable ancestor, so the text inside a row can change its tone
when the row is selected. The host decides which state applies; the
gadget decides how each state looks, the focus look included.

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
    pub fill: Option<Fill>,
    pub border: Edges<Option<Border>>,
    pub radius: Option<Radius>,
}
```

## Primitives

| Primitive | What it is |
|---|---|
| `box` | Flex or grid container with layout, look, state variants and overflow per axis |
| `text` | Text with size, weight, family, tone, a line limit and highlights |
| `time` | A point in time with a style (relative, date, date and time), which the host formats and keeps current with its clock; it takes the text props size, weight, family and tone |
| `icon` | An icon |
| `image` | An image |
| `markdown` | Markdown with links; each link is a tab stop |
| `list` | A virtual list (see below) |
| `grid` | A virtual grid (see below) |
| `actionable` | Makes its subtree one entry that can be selected and clicked, with a key, actions and an accessibility label |
| `tabgroup` | Groups the actionables inside it into one tab stop |
| `overlay` | A modal dialog over the view |
| `animate` | Animates its one child: `pulse` (opacity), `slide` (moves the child within its parent), `spin` (rotation, only around an `icon`, since GPUI rotates only SVG) |

### Virtual collections

- A `list` declares `row_height` and `section_height` (the height of a
  section header, such as "Today" above the rows of today) in points, each
  from 16 to 400. A row is
  any tree of primitives, cut to the row height. The host computes the
  place of every row from the two heights and the order of rows and
  section headers, without measuring.
- A `grid` declares a minimum cell width and an aspect ratio. The host
  takes as many columns as cells of the minimum width fit, shares the
  width evenly between them and derives the cell height from the aspect
  ratio.
- Both draw only the rows in view and ask the gadget for windows of rows,
  as in API 0.11.
- A `list` takes a `placeholder` tree, drawn for every row the gadget has
  not sent yet.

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

- a virtual `list` or `grid` is one stop, whose members come from its
  geometry;
- a scrolling box is a stop without members, and the arrows scroll it;
- every markdown link is a stop.

Rules for `tabgroup`:

- A tabgroup has no kind. Which arrows move its selection follows from
  where its members are: members in one column take up and down, members
  in one row take left and right, all others take all four arrows.
- A tabgroup without actionables is a diagnostic, and its wrapper is
  ignored.
- A tabgroup inside a tabgroup is refused.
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

A scrolling box can mark itself `scroll_from_field`, at most one per
view. While the search field has focus, Ctrl+D and Ctrl+U scroll that
box. The split with detail marks its detail.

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
| stats | Label and value pairs, drawn with the shared facts component |
| content | A tree of primitives |

The inline carries actions in the six slots as a whole and holds no
actionables of its own. A view has no inline kind. The SDK's `card` looks
like the inline frame, and the host draws its inline frame with the same
component.

## Shared components

Built from primitives, in the GPUI-free crate, used by the SDK and by the
host: list entry, `card`, facts, badge, group, empty state, status line,
split with detail, button, divider, spacer, code, progress, spinner,
placeholders, dialog frame.

- **Code** is a box with `overflow: scroll` and `mono` text. Before it
  replaces the windowed code view, a long text in one `text` element is
  measured. If it is too slow, `text` itself draws only the lines in
  view.
- **Progress** is a track box with an inner box whose width is a
  fraction. The indeterminate state uses `animate`.
- **Split with detail** keeps its facts as a footer at the bottom of the
  detail pane. An image in a row of the detail takes at most a third of
  the row and at most 240 points.
- **Placeholders** are boxes with a muted fill in an `animate` `pulse`.
  Before a view's first tree arrives, the host draws the placeholder
  component through the GPUI backend. Every placeholder shows after the
  same wait of 150 ms. Under the system's Reduce Motion setting `animate`
  stands still.
- The SDK exposes the heights of its components as constants, such as
  the row height of the list entry.

Outside the tree and owned by the host: the search field, the footer with
the action hints, and the confirmation of destructive actions.

## Wire format

Every props type implements `Primitive`:

```rust
pub trait Primitive:
    Serialize + DeserializeOwned + JsonSchema + Default + Clone
{
    /// The primitive's name on the wire, such as "box".
    const KIND: &'static str;

    /// The key, when the primitive has one.
    fn key(&self) -> Option<&Key>;

    /// Checks what the type cannot express, such as bounds, lengths and
    /// fractions between 0 and 1, and reports problems as diagnostics.
    fn check(&self, report: &mut Report);
}
```

A node is an object with the primitive's name as its only key and the
props as its value. Fields left out take their defaults.

```json
{ "box": {
    "key": "clip-42",
    "layout": { "axis": "horizontal", "align": "center" },
    "look": { "selected": { "fill": "selection", "border": { "left": "accent" } } },
    "children": [
      { "icon": { "icon": { "hero": "clipboard" } } },
      { "text": { "text": "Hello world", "size": "base", "max_lines": 1 } }
    ]
} }
```

- Every wire type refuses unknown fields (`deny_unknown_fields`). A gadget
  for a newer API is already refused at load (ADR 0090), and dropping a
  field is a break the released-API check reports (ADR 0100).
- The types use no `#[serde(flatten)]` (ADR 0113).
- `vocabulary.json` is generated from the types, as in API 0.11.

## Versioning

The primitives are gadget API 0.12: both WIT packages, the SDK and
`api = "0.12"` in the manifest. The host refuses gadgets for 0.11 at
load.

The copy in `gadgets/released-api/` was never released. When 0.12 is in
place, the copy becomes the live contract of 0.12 and
`accepted-breaks.toml` is emptied. The release check in
`just/release.just`, which falls back to the copy of the commit that
added the list when no earlier tag carries one, then falls back to the
commit of that reset instead. Until then no new entries are written.

## Planned after the conversion

- `input` (text field) and `slider` as primitives. Their state lives in
  the host; the gadget gets the value as an event. An `input` takes focus
  from the search field when Tab reaches it.
- Select as a shared component: an actionable that opens an overlay
  anchored to it, with a list. The overlay then also opens anchored to an
  element, not only as a dialog.

## Not yet decided

- The name of the GPUI-free crate, and the names of the trait methods,
  the props types and their fields. The examples above use working names.
- Whether the spacing steps also get a `2xs` below `xs`.
- The text sizes of the list entry's title and subtitle, which are to be
  one step smaller than the 14 px and 12 px of today's list rows.
