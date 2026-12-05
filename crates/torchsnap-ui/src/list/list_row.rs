// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One row of a result list: an icon, the title and an optional
//! subtitle with the query's matches highlighted, and a 2 px left border
//! that turns accent when the row is selected.

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, HighlightStyle, MouseMoveEvent,
    SharedString, StyledText, Window, div, prelude::*, px,
};

use super::list_icon::ListIcon;
use crate::a11y::{Accessible, Role};
use crate::text::highlight::highlight_ranges;
use crate::theme;
use crate::traits::Selectable;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MouseMoveHandler = Box<dyn Fn(&MouseMoveEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct ListRow {
    id: ElementId,
    title: SharedString,
    /// Char indices into `title` that the query matched.
    title_matches: Vec<usize>,
    subtitle: Option<SharedString>,
    /// Char indices into `subtitle` that the query matched.
    subtitle_matches: Vec<usize>,
    icon: Option<AnyElement>,
    selected: bool,
    on_click: Option<ClickHandler>,
    on_mouse_move: Option<MouseMoveHandler>,
}

impl ListRow {
    /// `py-2.5` around the icon box.
    pub const HEIGHT: f32 = 10.0 + ListIcon::SIZE + 10.0;

    /// `id` must differ between sibling rows, since it keys their hover
    /// and click state.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            title_matches: Vec::new(),
            subtitle: None,
            subtitle_matches: Vec::new(),
            icon: None,
            selected: false,
            on_click: None,
            on_mouse_move: None,
        }
    }

    #[must_use]
    pub fn title_matches(mut self, char_positions: Vec<usize>) -> Self {
        self.title_matches = char_positions;
        self
    }

    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    #[must_use]
    pub fn subtitle_matches(mut self, char_positions: Vec<usize>) -> Self {
        self.subtitle_matches = char_positions;
        self
    }

    #[must_use]
    pub fn icon(mut self, icon: impl IntoElement) -> Self {
        self.icon = Some(icon.into_any_element());
        self
    }

    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    /// Runs for every mouse move over the row. GPUI reports no hover
    /// change between a key press and the next mouse move, so a view that
    /// selects rows under the pointer listens here.
    #[must_use]
    pub fn on_mouse_move(
        mut self,
        handler: impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_mouse_move = Some(Box::new(handler));
        self
    }

    /// An option of the results list. The text children are not part of
    /// what assistive technology reads, so the label spells out both lines.
    fn accessible(&self) -> Accessible {
        let label = match &self.subtitle {
            Some(subtitle) => format!("{}, {subtitle}", self.title),
            None => self.title.to_string(),
        };
        Accessible::labelled(Role::ListBoxOption, label).selected(self.selected)
    }
}

impl Selectable for ListRow {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }
}

impl RenderOnce for ListRow {
    /// `flex items-center gap-3 pl-3 pr-5 py-2.5`.
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let accessible = self.accessible();
        let highlight = HighlightStyle {
            color: Some(palette.accent),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        let title = StyledText::new(self.title.clone()).with_highlights(highlight_ranges(
            &self.title,
            &self.title_matches,
            highlight,
        ));
        let subtitle = self.subtitle.map(|subtitle| {
            let ranges = highlight_ranges(&subtitle, &self.subtitle_matches, highlight);
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(palette.text_muted)
                .truncate()
                .child(StyledText::new(subtitle).with_highlights(ranges))
        });

        let row = div().id(self.id.clone());
        accessible
            .apply(row)
            .flex()
            .items_center()
            .gap(px(12.))
            .pl(px(12.))
            .pr(px(20.))
            .py(px(10.))
            .border_l(px(2.))
            .border_color(if self.selected {
                palette.accent
            } else {
                gpui::transparent_black()
            })
            .when(self.selected, |row| row.bg(palette.selection))
            .when_some(self.on_mouse_move, |row, handler| {
                row.on_mouse_move(handler)
            })
            .when_some(self.on_click, |row, handler| row.on_click(handler))
            .children(self.icon)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(palette.text_primary)
                            .truncate()
                            .child(title),
                    )
                    .children(subtitle),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::{Modifiers, TestAppContext, point};

    use super::*;
    use crate::a11y::{Accessible, Role};
    use crate::test_support::{laid_out_height, probe};

    #[test]
    fn a_row_is_a_list_option_named_by_its_title_and_subtitle() {
        let row = ListRow::new("row", "Safari").subtitle("/Applications/Safari.app");
        assert_eq!(
            row.accessible(),
            Accessible::labelled(Role::ListBoxOption, "Safari, /Applications/Safari.app")
                .selected(false)
        );
        let plain = ListRow::new("row", "Safari");
        assert_eq!(
            plain.accessible(),
            Accessible::labelled(Role::ListBoxOption, "Safari").selected(false)
        );
    }

    #[test]
    fn the_selected_row_is_reported_selected() {
        let row = ListRow::new("row", "Safari");
        assert!(!row.is_selected());
        let row = row.selected(true);
        assert!(row.is_selected());
        assert_eq!(row.accessible().selected, Some(true));
    }

    #[gpui::test]
    fn a_row_is_as_high_with_and_without_subtitle(cx: &mut TestAppContext) {
        let plain = laid_out_height(cx, || {
            ListRow::new("row", "Safari")
                .icon(ListIcon::fallback())
                .into_any_element()
        });
        assert_eq!(plain, ListRow::HEIGHT);
        let with_subtitle = laid_out_height(cx, || {
            ListRow::new("row", "Safari")
                .title_matches(vec![0, 1])
                .subtitle("/Applications/Safari.app")
                .subtitle_matches(vec![14])
                .icon(ListIcon::fallback())
                .selected(true)
                .into_any_element()
        });
        assert_eq!(with_subtitle, ListRow::HEIGHT);
    }

    #[gpui::test]
    fn clicks_and_mouse_moves_reach_their_handlers(cx: &mut TestAppContext) {
        let clicks = Rc::new(Cell::new(0));
        let moves = Rc::new(Cell::new(0));
        let (bounds, cx) = probe(cx, {
            let (clicks, moves) = (clicks.clone(), moves.clone());
            move || {
                let (clicks, moves) = (clicks.clone(), moves.clone());
                ListRow::new("row", "Safari")
                    .icon(ListIcon::fallback())
                    .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
                    .on_mouse_move(move |_, _, _| moves.set(moves.get() + 1))
                    .into_any_element()
            }
        });
        let inside = bounds.center();
        cx.simulate_mouse_move(inside, None, Modifiers::none());
        assert!(moves.get() > 0);
        cx.simulate_click(inside, Modifiers::none());
        assert_eq!(clicks.get(), 1);

        // Outside the row neither handler runs.
        let moves_before = moves.get();
        let outside = point(bounds.center().x, bounds.bottom() + px(20.));
        cx.simulate_mouse_move(outside, None, Modifiers::none());
        cx.simulate_click(outside, Modifiers::none());
        assert_eq!((moves.get(), clicks.get()), (moves_before, 1));
    }
}
