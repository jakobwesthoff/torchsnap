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
select, slider and the like), `layout` (card, sidebar, split pane),
`list` (rows and grids of results), `text` (the text field and code
view), `overlay` (tooltip, popover, modal), `scroll` and `loading`.
The visual tests in `tests/visual/` render one story per component state.

## The pieces windows are built from

Windows compose these before they reach for a bare `div()`.

- `flex::{h_flex, v_flex}`: a row or a column.
- `text::label::Label`: one string at a `TextStep` of the type scale in a
  `LabelTone`; `StepStyled::text_step` sets a step on a container.
- `layout::SwitchRow`: a `Row` with a `Switch`, where the label is a
  second click target. `layout::Row` is for any other control.
- `actions::FocusCycling`: `.focus_cycling(cx)` on a window root handles
  Tab and Shift+Tab (the keys of `actions::focus_bindings`).
- `layout::permission_list::PermissionList`: grouped grants with tags,
  notes, change markers and a disclosure for other systems.
- `icon::Icon`: a Heroicon, an emoji or a decoded image in a square box.
  `Icon::list_box()` is the 36 pt box of a list row, `Icon::pending()` an
  empty one while the image loads.
- `layout::HintBar`: key hints. `HintBar::new` splits a primary hint from
  the rest, `HintBar::flow` wraps all hints in a bar of fixed height. A
  `HintItem` holds one or several key combinations.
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
   `tests/visual/stories/mod.rs`.

   ```sh
   just test-visual
   ```

## Where to look next

- `src/flex.rs`: `h_flex()` and `v_flex()`, the row and column containers
  every component and window starts its layout from.
- `src/theme/`: the colours, metrics and fonts of light and dark. Text
  sizes are the `Metrics.text_*` tokens, the type scale. Draw text with
  `text::label::Label` (a string at a `TextStep` in a `LabelTone`) or set a
  step on a container with `StepStyled::text_step`; a raw
  `text_size(px(<number>))` fails the architecture test.
- `src/controls/` and `tests/visual/stories/base_controls.rs`: the
  controls and their stories, a real call for each.
- `src/test_support/` (feature `test-support`): the layout probe and the
  screenshot harness. The render harness of the visual tests is
  `tests/visual/harness.rs`.
- `docs/development.md`, "Visual tests".
- ADR 0073: which crates this one may depend on.
