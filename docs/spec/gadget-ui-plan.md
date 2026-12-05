# Gadget UI: plan

The order in which [the gadget UI specification](gadget-ui.md) is built,
as gadget API 0.12. The three phases and their order are fixed: the new
layer is built beside the API 0.11 node kinds, then the host's own UI,
the clipboard and the bundled gadgets switch over one at a time, then
the old kinds go. Each step is one task: its tests while it is built,
the changed crates' tests and clippy per commit, the full gates once
before it lands.

## Phase 0: before the new layer

All points of the specification are decided. One cleanup comes first:
`gadgets/gadget-ui-host/vocabulary.json`, the `contract_tests` that keep
it equal to the types, its copy and the tree corpus in
`gadgets/released-api/`, and the rules V1 to V4 of the released-API check
are removed. The check keeps the WIT (R1 to R6) and the manifest schema
(M1 to M4). The ADRs that describe the vocabulary are updated with it.

## Phase 1: the new layer beside the old kinds

### 1.1 Count and measure

- Count the code with one method: non-blank lines, without `*_tests.rs`,
  `tests.rs`, `test_support.rs` and `tests/` directories, comments
  included and also counted without comments. The places:
  `gadgets/gadget-ui/src`, `gadgets/gadget-ui-host/src`,
  `crates/torchsnap-app/src/windows/launcher/gadget_view/`, the launcher
  files that handle gadget trees (`view.rs`, `view_stops.rs`,
  `view_panel.rs`, `view_stack.rs`, `inline_view.rs`, `confirm.rs`), and
  the `torchsnap-ui` parts the primitives and shared components replace
  (`list/list_row.rs`, `controls/badge.rs`, `overlay/modal.rs`,
  `loading/`, `scroll/scroll_view.rs`, `text/code_view.rs`). The counting
  script goes into `tools/` so phase 3 runs the same one.
- Measure a long text, 128 000 characters in several thousand lines, in
  one GPUI text element inside a scrolling `div`, against the windowed
  code view. The numbers go to Jakob, who decides whether `text` needs
  windowing for the code component.

### 1.2 The crate `torchsnap-ui-kit`

- The props types of every primitive, each implementing `Primitive`:
  serde, schemars, `Default`, `deny_unknown_fields`, the wire name, the
  key and `check`.
- The `Ui` trait and the SDK backend, whose `Node` is the wire node.
- Tests: every primitive round-trips through JSON in the
  `{"div": {…}}` format; an unknown field and an unknown primitive are
  refused; `check` reports values outside their bounds.

### 1.3 The GPUI backend in `torchsnap-ui`

- One function per primitive that returns a styled `div()`, and
  `RenderOnce` elements for `VirtualList`, `VirtualGrid`, overlay and the
  scrolling `div`.
- The state variants (hover, selected, focused, pressed, disabled) from
  the nearest actionable ancestor.
- `animate` with `pulse`, `slide` and `spin`.
- `TextStep` on the scale `2xs` to `2xl` with `base` at 14 px, with every
  caller in `torchsnap-ui` and `torchsnap-app` moved to the new names.
- Tests: GPUI tests of the layout defaults (an item does not shrink below
  its content, a scroll container does) and of the token mapping. The
  screenshot harness runs on macOS only until todo
  `01M8AC4Q09H5QT3HCNJJA67E5C-run-the-screenshot-harness-and-its-tests-on-linux.md`
  is done.

### 1.4 Decoding, checking and the bridge

- `gadgets/gadget-ui-host` decodes and checks trees of primitives:
  strict decode, the limits of `Caps::HOST`, `check` of each type, the
  `tabgroup` rules (an empty one is a diagnostic, a nested one is
  refused) and `spin` only around an icon.
- The bridge `render_node` in the launcher, one match arm per primitive.
- Tests: the placement rules, the diagnostics, and one rendered tree per
  primitive through the bridge.

### 1.5 Element state

- Scroll and focus handles through `use_keyed_state`, keyed by the view
  session and the node's key path.
- Tests: a scrolling `div` keeps its offset across a new tree with the
  same key and starts at 0 under a new key.

### 1.6 Tab stops and keys

- The walk that collects the `TabStop` list with its one rule; Tab over
  the stops; the selection per group and the active group in the
  launcher's `OpenedView`.
- Arrows inside a tabgroup by the members' bounds after layout, and in a
  virtual list or grid by index.
- The keys the active group takes from the search field, derived from
  its geometry. This replaces the grid rule of `GRID_COLUMNS`
  (`launcher/actions.rs`).
- Tests: the walk on trees with lone actionables, tabgroups, virtual
  lists, scrolling `div`s and markdown links; the neighbour search on
  rows, columns and grids; which keys the field gives up.

### 1.7 The shared components

- List entry, `card`, facts, badge, group, empty state, status line,
  split with detail, button, divider, spacer, code, progress, spinner,
  placeholders and dialog frame, each a generic function over `Ui`, with
  the heights the SDK exposes as constants.
- Tests: each component's tree through the SDK backend, and each drawn
  through the GPUI backend.

## Phase 2: switching over, one at a time

### 2.1 The host's own UI

- The result list draws its rows with the shared list entry.
- The inline frame is a `card`.
- The confirmation of destructive actions is an `overlay` with the
  dialog frame. Its two buttons are one tabgroup, which keeps the arrows
  between them that the confirmation has today.

### 2.2 The clipboard

- `crates/torchsnap-builtin-gadgets/src/clipboard/view.rs` builds its
  view from primitives and shared components; its list entries have the
  title in `sm` (12 px) and the subtitle in `xs` (11 px). Todo
  `01M854WZA8CM6QVBKXR93ABYKC-let-a-list-row-show-more-of-its-entry-up-to-a-row-the-gadget-lays-out.md`
  is closed with it.

### 2.3 The bundled gadgets

- Calculator, emoji picker (its grid takes all four arrows from the
  search field), hello world, bangs, open URL, awake, ZeroTier, and the
  gadget template, each in a step of its own. A gadget that only sends
  result rows changes only for the API version.

## Phase 3: the old kinds go

1. Remove the API 0.11 node kinds, their builders, their validator rules
   and the launcher code that draws them.
2. Gadget API 0.12: both WIT packages, the SDK, `api = "0.12"` in the
   manifests, the released copy in `gadgets/released-api/` reset to the
   live 0.12 contract with an empty `accepted-breaks.toml` and the release
   check's fallback in `just/release.just` moved to that commit.
3. The docs: `docs/Gadget-Architecture/`, `docs/api/gadget-development.md`
   and the gadget pages of `../torchsnap-docs`.
4. Count the code again with the script of step 1.1 and report the
   difference per place.

## After the conversion

- A settings page item of the type `view` that shows a tree of
  primitives with actionables (specification, "Planned after the
  conversion"), with `input` and `slider` and the select component.

## After the plan is reviewed

Each step becomes a todo with a *Part of* line to a plan todo, and the
investigation todo
`01M87RATD0ANT8TEDEW68ZENC4-design-the-gadget-ui-as-layout-primitives-in-the-host-and-components-in.md`
is closed.
