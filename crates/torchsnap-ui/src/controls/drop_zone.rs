// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `DropZone` control: an area that takes files dropped on it from
//! Finder and highlights while files are dragged over it.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, ExternalPaths, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StyleRefinement, Styled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::theme::{self, Palette};
use crate::traits::Disableable;

/// Receives the dropped paths in the order Finder lists them.
type DropHandler = Rc<dyn Fn(&[PathBuf], &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct DropZone {
    id: ElementId,
    label: SharedString,
    on_drop: Option<DropHandler>,
    disabled: bool,
    content: Vec<AnyElement>,
}

impl DropZone {
    /// The space between the zone's border and its content.
    pub const PADDING: f32 = 16.0;
    /// The dashed border, on each side.
    pub const BORDER: f32 = 1.0;

    /// `label` names the zone for assistive technology, since its content
    /// is free-form.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            on_drop: None,
            disabled: false,
            content: Vec::new(),
        }
    }

    #[must_use]
    pub fn on_drop(
        mut self,
        handler: impl Fn(&[PathBuf], &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_drop = Some(Rc::new(handler));
        self
    }
}

impl ParentElement for DropZone {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.content.extend(elements);
    }
}

/// The style while files are dragged over the zone.
fn highlighted(mut style: StyleRefinement, palette: &Palette) -> StyleRefinement {
    style.border_color = Some(palette.accent);
    style.background = Some(palette.selection.into());
    style
}

/// The zone is a group named by its label.
fn zone_accessible(label: SharedString, disabled: bool) -> Accessible {
    Accessible::labelled(Role::Group, label).disabled(disabled)
}

impl RenderOnce for DropZone {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let disabled = self.disabled;

        let zone = zone_accessible(self.label, disabled)
            .apply(div().id(self.id))
            .flex()
            .flex_col()
            .flex_none()
            .p(px(Self::PADDING))
            .rounded(px(10.))
            .border(px(Self::BORDER))
            .border_dashed()
            .border_color(palette.border)
            .children(self.content);
        if disabled {
            return zone;
        }

        // Dragged files show as `ExternalPaths` while they are over the
        // window, so the same type keys the highlight and the drop.
        let zone = zone
            .drag_over::<ExternalPaths>(move |style, _, _, _| highlighted(style, &palette))
            .can_drop(|dragged, _, _| dragged.is::<ExternalPaths>());
        match self.on_drop {
            Some(handler) => zone.on_drop::<ExternalPaths>(move |dropped, window, cx| {
                handler(dropped.paths(), window, cx)
            }),
            None => zone,
        }
    }
}

/// A disabled zone neither highlights nor takes drops.
impl Disableable for DropZone {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{
        ExternalPaths, FileDropEvent, IntoElement, ParentElement, Point, Styled, TestAppContext,
        div, point, px,
    };

    use super::*;
    use crate::test_support::{laid_out_height, probe};

    fn paths() -> ExternalPaths {
        ExternalPaths(
            [
                PathBuf::from("/tmp/one.wasm"),
                PathBuf::from("/tmp/two.wasm"),
            ]
            .into_iter()
            .collect(),
        )
    }

    /// Drags `paths` into the window at `position` and drops them there.
    fn drop_at(cx: &mut gpui::VisualTestContext, position: Point<gpui::Pixels>) {
        cx.simulate_event(FileDropEvent::Entered {
            position,
            paths: paths(),
        });
        cx.simulate_event(FileDropEvent::Submit { position });
    }

    fn zone(
        received: &Rc<RefCell<Vec<Vec<PathBuf>>>>,
        disabled: bool,
    ) -> impl Fn() -> gpui::AnyElement + 'static {
        let received = received.clone();
        move || {
            let received = received.clone();
            DropZone::new("zone", "Install a gadget")
                .disabled(disabled)
                .on_drop(move |dropped, _, _| received.borrow_mut().push(dropped.to_vec()))
                .child(div().h(px(40.)))
                .into_any_element()
        }
    }

    #[test]
    fn a_disabled_zone_is_a_group_that_is_disabled() {
        let label: SharedString = "Install a gadget".into();
        let open = zone_accessible(label.clone(), false);
        assert_eq!(open.role, Role::Group);
        assert!(!open.disabled);
        assert!(zone_accessible(label, true).disabled);
        assert!(DropZone::new("zone", "Install").disabled(true).disabled);
    }

    #[gpui::test]
    fn the_zone_hugs_its_content_inside_padding_and_border(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            DropZone::new("zone", "Install a gadget")
                .child(div().h(px(40.)))
                .into_any_element()
        });
        assert_eq!(
            height,
            40.0 + 2.0 * DropZone::PADDING + 2.0 * DropZone::BORDER
        );
    }

    #[gpui::test]
    fn files_dropped_on_the_zone_reach_the_handler(cx: &mut TestAppContext) {
        let received = Rc::new(RefCell::new(Vec::new()));
        let (bounds, cx) = probe(cx, zone(&received, false));
        drop_at(cx, bounds.center());
        assert_eq!(
            *received.borrow(),
            [vec![
                PathBuf::from("/tmp/one.wasm"),
                PathBuf::from("/tmp/two.wasm")
            ]]
        );
    }

    #[gpui::test]
    fn files_dropped_beside_the_zone_do_not(cx: &mut TestAppContext) {
        let received = Rc::new(RefCell::new(Vec::new()));
        let (bounds, cx) = probe(cx, zone(&received, false));
        drop_at(cx, point(bounds.center().x, bounds.bottom() + px(30.)));
        assert!(received.borrow().is_empty());
    }

    #[gpui::test]
    fn a_disabled_zone_takes_no_drop(cx: &mut TestAppContext) {
        let received = Rc::new(RefCell::new(Vec::new()));
        let (bounds, cx) = probe(cx, zone(&received, true));
        drop_at(cx, bounds.center());
        assert!(received.borrow().is_empty());
    }

    #[gpui::test]
    fn a_drag_that_leaves_without_a_drop_runs_nothing(cx: &mut TestAppContext) {
        let received = Rc::new(RefCell::new(Vec::new()));
        let (bounds, cx) = probe(cx, zone(&received, false));
        cx.simulate_event(FileDropEvent::Entered {
            position: bounds.center(),
            paths: paths(),
        });
        cx.simulate_event(FileDropEvent::Exited);
        assert!(received.borrow().is_empty());
    }

    #[test]
    fn the_highlight_paints_the_accent_border_and_the_selection_tint() {
        for palette in [Palette::light(), Palette::dark()] {
            let style = highlighted(StyleRefinement::default(), &palette);
            assert_eq!(style.border_color, Some(palette.accent));
            assert_eq!(style.background, Some(palette.selection.into()));
        }
    }

    #[test]
    fn the_zone_is_a_group_named_by_its_label() {
        let zone = Accessible::labelled(Role::Group, "Install a gadget");
        assert_eq!(zone.role, Role::Group);
    }
}
