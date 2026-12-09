# torchsnap-ui

The GPUI components and the theme every Torchsnap window is built from.
Apart from the Markdown parser `torchsnap-markdown` it imports no other
Torchsnap crate, so it knows nothing of gadgets, settings or core. A
window passes data in and gets events back.

## How it works

Components are controlled: the caller holds the state, passes it in and
reacts to the change handler. Every user-facing string is a parameter,
and colours and sizes come from the theme.

The theme lives in a GPUI global that follows the OS appearance. A window
root calls `Theme::sync` when its window's appearance changes, and a
component reads `Theme::of` inside `render`. Fonts are registered once by
`assets::init`.

The modules group the components by kind: `controls` (button, switch,
select, slider and the like), `layout` (card, sidebar, hint bar),
`text` (the text field, the label and the time format), `overlay`
(tooltip, popover, modal) and `scroll`; `loading` holds the wait every
placeholder keeps before it shows.
The visual tests in `tests/visual/` render one story per component state.

## The pieces windows are built from

Windows compose these before they reach for a bare `div()`.

- `flex::{h_flex, v_flex}`: a row or a column.
- `text::label::Label`: one string at a `TextSize` of the type scale in a
  wire `Color`; `ScaleStyled::text_scale` sets a size on a container.
- `layout::SwitchRow`: a `Row` with a `Switch`, where the label is a
  second click target. `layout::Row` is for any other control.
- `actions::FocusCycling`: `.focus_cycling(cx)` on a window root handles
  Tab and Shift+Tab (the keys of `actions::focus_bindings`).
- `layout::permission_list::PermissionList`: grouped grants with tags,
  notes, change markers and a disclosure for other systems.
- `icon::Icon`: a Heroicon, an emoji or a decoded image in a square box.
- `layout::HintBar`: key hints. `HintBar::new` splits a primary hint from
  the rest on one line and replaces the hints that do not fit with "… N
  more", which opens a list of them. The list may reach beyond the bar's
  card and stays inside the window. `HintBar::flow` wraps all hints in a
  bar of fixed height. A `HintItem` holds one or several key combinations
  and, with `runs`, the `HintAction` a click on its row in the list
  dispatches.
- `overlay::popover::Popover`: content that opens next to a trigger inside
  the window. `within` keeps it inside an area, `on_leave` runs when the
  pointer leaves trigger and content.
- `controls::FieldFrame`: the box a `TextField` is drawn in. It has the
  height, border and focus ring of a `Select` of the same size, a fixed
  width (`.width`) or the rest of the row (`.grow()`), and a danger border
  while `.invalid(true)`. The field has no frame of its own.
- `controls::Badge`: tinted, `.outlined()`, or `Badge::filled` for a
  compact marker in a colour of the caller's.
- `controls::interaction::interactive` (crate-internal): the tab stop, ring and click
  handler every clickable element shares. `stop_activation_keys` keeps
  Enter and Space from reaching a parent that binds them.

## Getting started

1. At start-up, register the fonts and install the theme.

   ```rust
   torchsnap_ui::assets::init(cx);
   torchsnap_ui::theme::init(cx);
   ```

2. Import the prelude. Without it `.disabled(..)`, `.selected(..)` and
   `.small()` do not resolve.

   ```rust
   use torchsnap_ui::prelude::*;
   ```

3. Build a control in `render`. The first argument is its element id.

   ```rust
   Switch::new("welcome-checks-switch", checks, "Check for updates")
       .on_change(move |enabled, _, cx| {
           // update the model with `*enabled`
       })
   ```

4. Add a story for a new component or state, so the visual tests cover
   it. The steps are in the documentation of
   `tests/visual/stories/mod.rs`. `just test-visual` runs only the
   visual tests.

   ```sh
   just test-visual
   ```

## Where to look next

- `src/flex.rs`: `h_flex()` and `v_flex()`, the row and column containers
  every component and window starts its layout from.
- `src/theme/`: the colours, metrics and fonts of light and dark. Text
  sizes are the `Metrics.text_*` tokens, the type scale. Draw text with
  `text::label::Label` (a string at a `TextSize` in a wire `Color`) or set a
  size on a container with `ScaleStyled::text_scale`; a raw
  `text_size(px(<number>))` fails the architecture test.
- `src/controls/` and `tests/visual/stories/base_controls.rs`: the
  controls and their stories, a real call for each.
- `src/test_support/` (feature `test-support`): the layout probe and the
  screenshot harness. The render harness of the visual tests is
  `tests/visual/harness.rs`.
- `docs/development.md`, "Visual tests".
- ADR 0033: which crates this one may depend on.
