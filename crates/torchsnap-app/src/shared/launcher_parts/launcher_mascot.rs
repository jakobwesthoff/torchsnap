// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Snappy over the card (`LauncherMascot.tsx`): the decoded image in the
//! box `mascot::place` computed, relative to the card's top left corner.
//! The parent must be positioned at the card's corner. A double click on
//! the image calls `on_info`, the way to the info overlay; it is not
//! offered anywhere else.

use std::sync::Arc;

use gpui::{App, ImageSource, MouseButton, RenderImage, Window, div, img, prelude::*, px};

use super::mascot::MascotPlacement;

type InfoHandler = Box<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct LauncherMascot {
    image: Arc<RenderImage>,
    placement: MascotPlacement,
    on_info: InfoHandler,
}

impl LauncherMascot {
    pub fn new(
        image: Arc<RenderImage>,
        placement: MascotPlacement,
        on_info: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            image,
            placement,
            on_info: Box::new(on_info),
        }
    }
}

impl RenderOnce for LauncherMascot {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let on_info = self.on_info;
        div()
            .absolute()
            .left(px(self.placement.left))
            .top(px(self.placement.top))
            .size(px(self.placement.size))
            // Clicks on the mascot stop here, so they never reach a
            // click-outside handler behind it.
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                cx.stop_propagation();
                if event.click_count >= 2 {
                    on_info(window, cx);
                }
            })
            .child(img(ImageSource::Render(self.image)).size_full())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;

    use gpui::{Modifiers, MouseButton, MouseDownEvent, TestAppContext};
    use torchsnap_ui::test_support::probe;

    use super::*;
    use crate::shared::launcher_parts::mascot::{self, MascotMode};

    /// A mascot at the top left of a card-sized box, and a counter of the
    /// double clicks it reports.
    fn mascot_in_box(
        cx: &mut TestAppContext,
    ) -> (
        Rc<Cell<u32>>,
        gpui::Point<gpui::Pixels>,
        &mut gpui::VisualTestContext,
    ) {
        let path = mascot::image_path(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../public/images/mascot"),
            "original",
            96,
        );
        let image = mascot::decode(&path, false).expect("the export has the file");
        let infos = Rc::new(Cell::new(0));
        let counted = infos.clone();
        let (bounds, cx) = probe(cx, move || {
            let counted = counted.clone();
            let placement = mascot::place(MascotMode::Center, None, 680.0);
            div()
                .relative()
                .w(px(680.))
                .h(px(200.))
                .child(LauncherMascot::new(
                    image.clone(),
                    placement,
                    move |_, _| counted.set(counted.get() + 1),
                ))
                .into_any_element()
        });
        // The mascot's box starts at `place`'s left edge and ends 10 px
        // below the box's top edge: its middle is inside the box.
        let inside = bounds.origin + gpui::point(px(340.), px(5.));
        (infos, inside, cx)
    }

    fn press(
        position: gpui::Point<gpui::Pixels>,
        click_count: usize,
        cx: &mut gpui::VisualTestContext,
    ) {
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::none(),
            click_count,
            first_mouse: false,
        });
    }

    #[gpui::test]
    fn a_double_click_reports_info_and_a_single_click_does_not(cx: &mut TestAppContext) {
        let (infos, inside, cx) = mascot_in_box(cx);
        press(inside, 1, cx);
        assert_eq!(infos.get(), 0);
        press(inside, 2, cx);
        assert_eq!(infos.get(), 1);
    }
}
