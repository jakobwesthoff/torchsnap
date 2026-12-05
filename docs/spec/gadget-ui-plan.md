# Gadget UI: plan

The order in which [the gadget UI specification](gadget-ui.md) is built,
as gadget API 0.12. The new layer is built first; then the launcher
switches to it at once, with no time in which trees of API 0.11 and of
primitives are drawn side by side; then the host's own UI, the clipboard
and the bundled gadgets move to it one after the other; then the old
kinds go. Between the switch and the last gadget the app is not fully
usable. Each step is one task: its tests while it is built, the changed
crates' tests and clippy per commit, the full gates once before it
lands.

## Phase 0: before the new layer

All points of the specification are decided, and the one cleanup before
the new layer is done: the tree has no generated vocabulary and the
released-API check covers only the WIT (R1 to R6) and the manifest schema
(M1 to M4).

## Phase 1: the new layer

### 1.1 Count and measure

Done. The counting script came in `38574ddf8` and went away after phase 4,
whose step 4 holds the numbers it reported.

- Count the code with one method: non-blank lines, without `*_tests.rs`,
  `tests.rs`, `test_support.rs` and `tests/` directories, comments
  included and also counted without comments. The places of the count
  before the conversion: `gadgets/gadget-ui/src`,
  `gadgets/gadget-ui-host/src`, the launcher's `gadget_view/`, the
  launcher files that handled gadget trees (`view.rs`, `view_stops.rs`,
  `view_panel.rs`, `view_stack.rs`, `inline_view.rs`, `confirm.rs`), and
  the `torchsnap-ui` parts the primitives and shared components replace
  (`controls/badge.rs`, `overlay/modal.rs`, `loading/`,
  `scroll/scroll_view.rs`, `text/code_view.rs`). `8640c595` deleted
  `gadget_view/` and `view_stops.rs`; the places counted in
  step 4 of phase 4 add
  `gadgets/ui-kit/src` and the launcher's `view_owner.rs`,
  `view_keyboard.rs` and `view_excerpts.rs`.
- Measure a long text, 128 000 characters in several thousand lines, in
  one GPUI text element inside a scrolling `div`, against the virtualized
  code view. One text element took 6.4 ms a frame, the virtualized view
  0.3 ms, so the code component is a `virtual_list` with one text line per
  row, and `text` draws its whole text.

### 1.2 The crate `torchsnap-ui-kit`

Done, from `b2d0510b1` on.

- The props types of every primitive, each implementing `PrimitiveProps`:
  serde, `deny_unknown_fields`, the wire name, the key and `check`.
- The tree type `Primitive`, generated from the one list of primitives.
- Tests: every primitive round-trips through JSON in the
  `{"div": {…}}` format; an unknown field and an unknown primitive are
  refused; `check` reports values outside their bounds.

### 1.3 The renderer in `torchsnap-ui`

Done, from `bf832cd96` on.

- One module with a `render` function per primitive, the dispatch
  generated from the kit's list, and a `Context` passed from the root
  down.
- The state variants (hover, selected, focused, pressed, disabled) from
  the nearest actionable ancestor.
- `animate` with `pulse`, `slide` and `spin`.
- `TextSize` on the scale `2xs` to `3xl` with `base` at 14 px, with every
  caller in `torchsnap-ui` and `torchsnap-app` moved to the new names.
- Tests: GPUI tests of the layout defaults (an item does not shrink below
  its content, a scroll container does) and of the token mapping, and
  screenshot tests, which run on macOS and on Linux.

### 1.4 Decoding, checking and the bridge

Done, from `de5c43c9f` on.

- `gadgets/gadget-ui-host` decodes and checks trees of primitives:
  strict decode, the limits of `Caps::HOST`, `check` of each type, the
  `tabgroup` and `actionable` rules (an empty or a nested tabgroup and a
  nested actionable are refused) and `spin` only around an icon. Every
  broken rule refuses the tree.
- Tests: the placement rules and the refusals.

### 1.5 Element state and scrolling

Done in `7f4decdce`.

- Scroll and focus handles through `use_keyed_state`, keyed by the view
  session and the node's key path.
- A scrolling `div` is the scroll component: an outer box that takes the
  div's sizing and holds a `Scrollbar` per scrolling axis, vertical at
  the right and horizontal at the bottom, around a content area that
  carries the layout and the look and scrolls. `scroll` shows its bar
  always, `auto` when the content is larger. How an `auto` bar shows
  comes from the tree's owner (`TreeOwner::scrollbars`): the launcher's
  owners ask for hover only, the settings pages follow the system.
- Tests: a scrolling `div` keeps its offset across a new tree with the
  same key and starts at 0 under a new key; both bars show on a `div`
  that scrolls both ways.

### 1.6 Tab stops and keys

Done in `8cbe59d96`.

- The walk that collects the `TabStop` list with its one rule, by the
  renderer's paths; an open overlay keeps the stops to itself. The
  active group is the tabgroup marked `active`, or else the first
  tabgroup, list or grid; a lone actionable never is.
- Arrows inside a tabgroup by the members' bounds, and in a virtual list
  or grid by index.
- The keys the active group takes from the search field, derived from
  its geometry.
- Tests: the walk on trees with lone actionables, tabgroups, virtual
  lists, scrolling `div`s, markdown links and an overlay; the neighbour
  search on rows, columns and grids; which keys the field gives up.

The launcher uses all of this from phase 2 on, when it draws trees of
primitives.

### 1.7 The shared components

Done in `e3180c15c` and `0f0fe3f7a`.

- List entry, `card`, facts, badge, group, empty state, status line,
  list with detail, button, divider, spacer, column, scroll area, code,
  progress, spinner, placeholders and dialog frame, each a function that
  returns a tree, with the heights the SDK exposes as constants.
- Tests: each component's tree, and each drawn by the renderer.

## Phase 2: the switch

Done in `8640c595`, which also deleted the launcher's `gadget_view/`.

- The launcher reads only trees of primitives: the host decodes and
  checks a gadget's tree and the renderer draws it, with the launcher as
  the tree's owner (commands to the gadget's session, the state of the
  actionables, images, the clock). `gadget_view` loses its own drawing
  code.
- The keyboard on the stops of step 1.6: Tab over the stops, the
  selection per group and the active group in the launcher's
  `OpenedView`, each actionable reporting its bounds after layout for the
  neighbour search, the search field giving up the active group's keys
  (this replaces the grid rule of `GRID_COLUMNS` in
  `launcher/actions.rs`), and Ctrl+D and Ctrl+U scrolling the `div`
  marked `scrolled_by_search_field`.
- Gadget API 0.12: both WIT packages, the SDK, `api = "0.12"` in the
  manifests. From here on a gadget that sends a tree of API 0.11 shows
  nothing until it is moved.
- Tests: one tree per primitive through the launcher.

## Phase 3: moving over, one after the other

Done in `8640c595`.

### 3.1 The host's own UI

- The result list draws its rows with the shared list entry.
- The inline frame is a `card`.
- The confirmation of destructive actions is an `overlay` with the
  dialog frame. Its two buttons are one tabgroup, which keeps the arrows
  between them that the confirmation has today.

### 3.2 The clipboard

- `crates/torchsnap-builtin-gadgets/src/clipboard/view.rs` builds its
  view from primitives and shared components; its list entries have the
  title in `sm` (12 px) and the subtitle in `xs` (11 px). The todo that
  asked for a list row to show more of its entry, up to a row the gadget
  lays out itself, is closed with it.

### 3.3 The bundled gadgets

- Calculator, emoji picker (its grid takes all four arrows from the
  search field), hello world, bangs, open URL, awake, ZeroTier, and the
  gadget template, each in a step of its own. A gadget that only sends
  result rows changes only for the API version.

## Phase 4: the old kinds go

1. Remove the API 0.11 node kinds, their builders, their validator rules
   and the launcher code that drew them. Done in `8640c595`.
2. The released copy in `gadgets/released-api/` reset to the live 0.12
   contract. Dropped: the release commit's `just api-snapshot` refreshes
   the copy, and before 1.0 a new minor is a hard cut that needs no
   entries in `accepted-breaks.toml` (ADR 26), which holds none.
3. The docs: `docs/Gadget-Architecture/`, `docs/api/gadget-development.md`
   and the gadget pages of `../torchsnap-docs`. Done on 2026-11-29.
4. Count the code again by the method of step 1.1 and report the
   difference per place. Done on 2026-11-29 at `9aa61435`: 18 193 lines
   (14 215 without comments) against 19 417 (15 977); the table per place
   follows.

| Place | Lines | Without comments | Before |
|---|---|---|---|
| `gadgets/gadget-ui/src` | 2 412 | 1 812 | 5 668 / 4 504 |
| `gadgets/gadget-ui-host/src` | 2 034 | 1 668 | 4 791 / 4 029 |
| `gadgets/ui-kit/src` (new) | 5 083 | 3 971 | none |
| launcher: `view.rs`, `view_owner.rs`, `view_keyboard.rs`, `view_excerpts.rs`, `view_panel.rs`, `view_stack.rs`, `inline_view.rs`, `confirm.rs` | 3 628 | 2 940 | 7 593 / 6 358 (with `gadget_view/`, `view_stops.rs`) |
| `torchsnap-ui/src/primitive` (new renderer) | 4 129 | 3 130 | none |
| `torchsnap-ui` parts (badge, modal, loading, scroll view, code view) | 907 | 694 | 1 365 / 1 086 |
| total | 18 193 | 14 215 | 19 417 / 15 977 |

The gadget UI code is 6 % smaller (11 % without comments), with the
renderer, the kit and the shared stop walk now one implementation for host
and SDK instead of two. The baseline of 2026-11-26 was 5 741 lines in
`gadgets/gadget-ui/src`, 4 793 in `gadgets/gadget-ui-host/src` and 4 138 in
`launcher/gadget_view/`.

## After the conversion

- A settings page item of the type `view` that shows a tree of
  primitives with actionables (specification, "Planned after the
  conversion"), with `input` and `slider` and the select component.
