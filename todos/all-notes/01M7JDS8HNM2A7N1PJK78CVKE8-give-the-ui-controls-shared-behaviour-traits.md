---
title: "Give the ui controls shared behaviour traits"
kind: refactor
component: ui
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Give the ui controls shared behaviour traits

Jakob asked for a detailed todo on 2026-11-16 (asqr 01M7JD518MEET36WB7XAWT7467, note "erstelle für die Behaviour traits ein ausführliches todo") when he decided the scope of hardening `crates/torchsnap-ui`; the traits were left out of that package. Background facts: the logbook file `plans/ui-crate-analysis.md` of the GPUI rewrite (`~/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`, 2026-11-16), section 5.

## Goal

The controls of `crates/torchsnap-ui` share their common states through traits instead of each defining its own builder methods, so code that builds controls generically (a form row that disables its control, a list that marks the selected item, a toolbar that makes its buttons small) works with any control, and every control spells the same state the same way.

## Today

Read in the code (2026-11-16):
- `disabled(bool)` is an inherent method on 11 controls with the same shape: `Button` (`controls/button.rs:135`), `Checkbox`, `ConfirmButton`, `CopyButton`, `DropZone`, `FilterPill`, `SegmentedControl`, `Select`, `Slider`, `Switch`, and `layout::Row` (`layout/row.rs:66`).
- `size(..)` exists on `Button`, `ConfirmButton`, `CopyButton` (all `ButtonSize { Regular, Small }`, `controls/button.rs:35`) and on `Icon` (`icon.rs:78`, its own type); other controls have one size.
- `selected(bool)` exists only on `layout::Sidebar` items (`layout/sidebar.rs:160`); checked/on states are named per control (`Checkbox`, `Switch`, `FilterPill` take their state in `new`).
- No trait unifies any of these; a caller that wants to disable "whatever control is in this row" cannot.

## Prior art

- **Zed `ui`** (`~/Development/github/zed-industries/zed/crates/ui/src/traits/`, same revision as our GPUI pin, **GPL-3.0-or-later**, so ideas only, no code): `Disableable { fn disabled(self, bool) -> Self }`, `Toggleable { fn toggle_state(self, bool) -> Self }` with a `ToggleState { Unselected, Indeterminate, Selected }` enum (`inverse`, `from_any_and_all`), `Clickable`, `Fixed`, `StyledExt`, `VisibleOnHover`, `Transformable`, `AnimationExt`.
- **gpui-component 0.8.1 / gpui-base 0.8.1** (`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/`, **Apache-2.0**, copying small patterns allowed with attribution): `gpui-base/src/component_traits.rs`: `Selectable { selected, is_selected, secondary_selected, open, is_open }` (open defaults to selected, for popover triggers), `Disableable { disabled }`, `FocusableExt { focus_ring, is_focus_ring_enabled }`, `Collapsible { collapsed, is_collapsed }`; `gpui-component/src/sizing.rs:190`: `Sizable { with_size(impl Into<Size>) }` with `Size { Size(Pixels), XSmall, Small, Medium, Large }` and shortcuts `xsmall()`, `small()`, `large()`. Its `Button` implements all three (`button.rs:546-584`).
- Standing rule (decisions 2026-11-15): no GPUI Kit dependency, copy small Apache-2.0 patterns where they fit.

## Proposal

1. Add `Disableable`, `Selectable` and `Sizable` to `torchsnap-ui` (a `traits` module re-exported from the prelude), modelled on gpui-base's signatures; implement `Disableable` for the 11 controls by moving the inherent methods into the impls; `Sizable` with one `ControlSize` enum replacing `ButtonSize` (and mapping to `Icon` sizes); `Selectable` for sidebar items, list rows and segmented options.
2. Decide on a tri-state toggle (Zed's `ToggleState`) for `Checkbox` and `Switch` only if a mixed state is needed (a "select all" checkbox would be the first).
3. Gallery: one story that drives the shared states over every control, so a control that ignores `disabled` shows up in the references.
4. Accessibility: the traits set the matching a11y state (disabled, selected) in one place, which today each control does on its own.

## Decisions

- 2026-11-17, Jakob (asqr 01M7MNTJ7JJGAFGSMY1KR35S8R): build it now as proposed: `Disableable`, `Selectable` and `Sizable` with one `ControlSize` replacing `ButtonSize`, the gallery story and the accessibility state set in one place. `Collapsible` and `FocusableExt` come later.
- 2026-11-17, Jakob: the controls offer these states only through the traits, imported with `use torchsnap_ui::prelude::*`, with no inherent copies, so each state has one spelling, as GPUI's own `Styled` and `InteractiveElement` methods do.
- A tri-state toggle waits until a control needs a mixed state.
