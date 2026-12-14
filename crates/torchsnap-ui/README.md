# torchsnap-ui

This crate holds the GPUI components and the theme that every Torchsnap
window is built from, and the renderer that draws a gadget's UI. It holds
no product logic. Of the Torchsnap crates, it depends only on
`torchsnap-markdown` and `torchsnap-ui-kit`. You'll end up
here when you change how a control looks or behaves, add a component, or
change how a gadget's UI is drawn.

## How it fits together

The components are controlled. The caller holds the state, passes it in
and decides what to do when a change handler fires. A `Switch`, for
example, reports the value it asks for, and the caller decides whether
to show it.
Every user-facing string is a parameter, so the crate holds no product
text.

Colours and sizes come from the theme. The theme lives in a GPUI global
that follows the OS appearance, and a component reads it with
`Theme::of` inside `render`. Text takes its size from the type scale, the
`Metrics.text_*` tokens: `text::label::Label` draws a string at one of
those sizes, and `.text_scale(..)` sets one on a container. At start, the
app registers the embedded fonts with `assets::init` and installs the
theme with `theme::init`.

The modules group the components by kind: `controls` (button, switch,
select, slider and the like), `layout` (card, row, sidebar, hint bar),
`text` (text field, label, time format), `overlay` (tooltip, popover,
modal) and `scroll`. `markdown` draws a document that `torchsnap-markdown`
parsed.

A gadget describes its rows and views as a tree of `torchsnap-ui-kit`
primitives. `primitive` draws that tree with the look of the theme, and
the launcher uses it for gadget results and views. What only the owner of
the tree knows, such as running a command or what is selected, comes in
through the `TreeOwner` trait.

## Making a change

To use the components in a window, import the prelude first. Without it
the shared builders such as `.disabled(..)`, `.selected(..)` and
`.small()` don't resolve. Then build the control in `render`. The first
argument is always its element id:

```rust
use torchsnap_ui::prelude::*;

Switch::new("welcome-checks-switch", checks, "Check for updates")
    .on_change(move |enabled, _, cx| {
        // update the model with `*enabled`
    })
```

Before you reach for a bare `div()`, check whether a piece already does
the job. `flex::h_flex()` and `v_flex()` start every row and column.
`layout::Row` holds a label with a control, and `layout::SwitchRow` makes
the label a second click target for its switch. On a window root,
`.focus_cycling(cx)` from `actions::FocusCycling` handles Tab and
Shift+Tab.

To add a component or a new state of one, write it in the module of its
kind and add a story for it, so the visual tests cover it. A story is a
plain function that returns one state of a component. The steps are in
the module documentation of `tests/visual/stories/mod.rs`.

## Tests

The unit tests sit next to the code, one `*_tests.rs` file per module,
and `just test-unit torchsnap-ui` runs them. The visual tests in
`tests/visual/` render every story in light and dark and compare it with
the PNGs in `tests/references/`. `just test-visual` runs them together
with the app's window screenshots, and `just test-visual-update` accepts
the current rendering as the new references.

The app's windows are built from these components, so a change here can
move pixels there. `just test-affected torchsnap-ui` runs the tests of
this crate and of every crate that depends on it.

The `test-support` feature adds the layout probe and the screenshot
harness in `src/test_support/`, which the app's tests use as well.

## Further reading

- `src/theme/` holds the colours, metrics and fonts of light and dark.
- `tests/visual/stories/` shows a real call for each component state,
  the base controls such as buttons, badges and switches in
  `base_controls.rs`.
- "Visual tests" in
  [docs/development.md](../../docs/development.md#visual-tests) explains
  the stories, the references and how a failed comparison reports.
- "The architecture rules" in
  [docs/development.md](../../docs/development.md#the-architecture-rules)
  lists what the architecture test checks in this crate, such as the ban
  on product words and on raw text sizes.
