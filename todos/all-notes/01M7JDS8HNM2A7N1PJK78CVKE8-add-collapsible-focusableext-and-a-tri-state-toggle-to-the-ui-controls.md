---
title: "Add Collapsible, FocusableExt and a tri-state toggle to the ui controls"
kind: feature
component: ui
horizon: someday
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Add Collapsible, FocusableExt and a tri-state toggle to the ui controls

`Disableable`, `Selectable` and `Sizable` exist in `crates/torchsnap-ui/src/traits.rs` and are imported with `use torchsnap_ui::prelude::*`. This todo holds the traits and states the first round left out.

## Goal

Controls share a collapsed state and a focus ring switch through traits, and `Switch` and a checkbox (`torchsnap-ui` has none today) can show a mixed state, once a control needs one.

## Prior art

- **gpui-component 0.8.1 / gpui-base 0.8.1** (`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/`, Apache-2.0, small patterns may be copied with attribution, listed in `THIRD-PARTY-NOTICES`): `gpui-base/src/component_traits.rs` has `FocusableExt { focus_ring, is_focus_ring_enabled }` and `Collapsible { collapsed, is_collapsed }`.
- **Zed `ui`** (GPL-3.0-or-later, ideas only, no code): `Toggleable { toggle_state }` with `ToggleState { Unselected, Indeterminate, Selected }`.

## Decisions

- `Collapsible` and `FocusableExt` come later than the first round.
- A tri-state toggle waits until a control needs a mixed state. A "select all" checkbox would be the first.
- `Sizable` does not map to `Icon`: `Icon::size` takes a free pixel side, not a size class.
- `Selectable` covers `SidebarItem` and `Accessible`. A segment option is data of `SegmentedControl`, and a segment's state is a toggle state, not a selection.
- The controls offer shared states only through the traits, with no inherent copies.

## Revisit when

A control needs a collapsed state, a focus ring switch or a mixed state.
