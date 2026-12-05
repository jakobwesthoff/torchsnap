// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One row of a result list: an icon, the title and an optional
//! subtitle with the query's matches highlighted, optional accessories at
//! the right edge, and a 2 px left border that turns accent when the row
//! is selected.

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

/// The height class of a row. A list gives all its rows one class, so the
/// position of any row is a multiplication, also for rows not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RowHeight {
    /// A title and one subtitle line.
    #[default]
    Single,
    /// A title and two subtitle lines.
    Double,
    /// A title and three subtitle lines.
    Triple,
}

impl RowHeight {
    /// The row's height in points.
    pub fn points(self) -> f32 {
        match self {
            Self::Single => ListRow::HEIGHT,
            Self::Double => 76.0,
            Self::Triple => 96.0,
        }
    }

    /// How many lines the subtitle may take before it is cut.
    pub fn subtitle_lines(self) -> usize {
        match self {
            Self::Single => 1,
            Self::Double => 2,
            Self::Triple => 3,
        }
    }
}
type MouseMoveHandler = Box<dyn Fn(&MouseMoveEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct ListRow {
    id: ElementId,
    title: SharedString,
    /// The title is a word in place of the item's own, drawn muted.
    muted_title: bool,
    /// Char indices into `title` that the query matched.
    title_matches: Vec<usize>,
    subtitle: Option<SharedString>,
    /// Char indices into `subtitle` that the query matched.
    subtitle_matches: Vec<usize>,
    icon: Option<AnyElement>,
    /// Small elements at the right edge, such as a time or a badge.
    accessories: Vec<AnyElement>,
    /// What a reader says for the accessories that carry meaning, in
    /// their order, after the title and subtitle.
    spoken_accessories: Vec<SharedString>,
    height: RowHeight,
    selected: bool,
    on_click: Option<ClickHandler>,
    on_mouse_move: Option<MouseMoveHandler>,
}

impl ListRow {
    /// The height of a [`RowHeight::Single`] row: 10 points above and below
    /// the icon box.
    pub const HEIGHT: f32 = 10.0 + ListIcon::SIZE + 10.0;

    /// `id` must differ between sibling rows, since it keys their hover
    /// and click state.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            muted_title: false,
            title_matches: Vec::new(),
            subtitle: None,
            subtitle_matches: Vec::new(),
            icon: None,
            accessories: Vec::new(),
            spoken_accessories: Vec::new(),
            height: RowHeight::Single,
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

    /// Draws the title in the muted colour, for a word that stands in for
    /// a title the item does not have. A reader says it as any title.
    #[must_use]
    pub fn muted_title(mut self, muted: bool) -> Self {
        self.muted_title = muted;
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

    /// Adds an accessory a reader skips, such as an icon that repeats what
    /// the title says. It must fit the row's height.
    #[must_use]
    pub fn accessory(mut self, accessory: impl IntoElement) -> Self {
        self.accessories.push(accessory.into_any_element());
        self
    }

    /// Adds an accessory with the words a reader says for it, such as
    /// "5 min ago" for a relative time. The row's own label carries them,
    /// because the row's text children are not read out.
    #[must_use]
    pub fn spoken_accessory(
        mut self,
        spoken: impl Into<SharedString>,
        accessory: impl IntoElement,
    ) -> Self {
        self.spoken_accessories.push(spoken.into());
        self.accessories.push(accessory.into_any_element());
        self
    }

    /// The row's height class; [`RowHeight::Single`] unless set.
    #[must_use]
    pub fn height(mut self, height: RowHeight) -> Self {
        self.height = height;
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
    /// what assistive technology reads, so the label spells out both lines
    /// and the spoken accessories.
    fn accessible(&self) -> Accessible {
        let mut label = self.title.to_string();
        for part in self.subtitle.iter().chain(&self.spoken_accessories) {
            label.push_str(", ");
            label.push_str(part);
        }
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
    /// `flex items-center gap-3 pl-3 pr-5`, as high as the row's class.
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
        let subtitle_lines = self.height.subtitle_lines();
        let subtitle = self.subtitle.map(|subtitle| {
            let ranges = highlight_ranges(&subtitle, &self.subtitle_matches, highlight);
            let line = div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(palette.text_muted);
            // A single line ends in an ellipsis; a taller class wraps the
            // subtitle and cuts it after its lines.
            let line = if subtitle_lines == 1 {
                line.truncate()
            } else {
                line.line_clamp(subtitle_lines)
            };
            line.child(StyledText::new(subtitle).with_highlights(ranges))
        });

        let row = div().id(self.id.clone());
        accessible
            .apply(row)
            .flex()
            .items_center()
            .gap(px(12.))
            .pl(px(12.))
            .pr(px(20.))
            .h(px(self.height.points()))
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
                            .text_color(if self.muted_title {
                                palette.text_muted
                            } else {
                                palette.text_primary
                            })
                            .truncate()
                            .child(title),
                    )
                    .children(subtitle),
            )
            .when(!self.accessories.is_empty(), |row| {
                row.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(palette.text_muted)
                        .children(self.accessories),
                )
            })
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
    fn a_muted_title_is_said_like_any_title() {
        let row = ListRow::new("row", "Untitled")
            .muted_title(true)
            .subtitle("Added today");
        assert_eq!(
            row.accessible(),
            Accessible::labelled(Role::ListBoxOption, "Untitled, Added today").selected(false)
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

    #[test]
    fn the_height_classes_are_56_76_and_96_points() {
        assert_eq!(RowHeight::Single.points(), ListRow::HEIGHT);
        assert_eq!(RowHeight::Single.points(), 56.0);
        assert_eq!(RowHeight::Double.points(), 76.0);
        assert_eq!(RowHeight::Triple.points(), 96.0);
        assert_eq!(
            [RowHeight::Single, RowHeight::Double, RowHeight::Triple]
                .map(RowHeight::subtitle_lines),
            [1, 2, 3]
        );
    }

    #[gpui::test]
    fn a_row_takes_the_height_of_its_class(cx: &mut TestAppContext) {
        for height in [RowHeight::Single, RowHeight::Double, RowHeight::Triple] {
            for subtitle in [
                None,
                Some("A subtitle long enough to need several lines of the row"),
            ] {
                let laid = laid_out_height(cx, move || {
                    ListRow::new("row", "Meeting notes")
                        .when_some(subtitle, |row, subtitle| row.subtitle(subtitle))
                        .icon(ListIcon::fallback())
                        .spoken_accessory("5 min ago", div().child("5 min ago"))
                        .height(height)
                        .into_any_element()
                });
                assert_eq!(laid, height.points(), "{height:?} {subtitle:?}");
            }
        }
    }

    #[test]
    fn a_spoken_accessory_joins_the_label_and_a_plain_one_does_not() {
        let row = ListRow::new("row", "2+2")
            .subtitle("4")
            .accessory(ListIcon::fallback())
            .spoken_accessory("5 min ago", div().child("5 min ago"));
        assert_eq!(
            row.accessible(),
            Accessible::labelled(Role::ListBoxOption, "2+2, 4, 5 min ago").selected(false)
        );
    }

    #[gpui::test]
    fn accessories_keep_the_row_height(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            ListRow::new("row", "2+2")
                .subtitle("4")
                .icon(ListIcon::fallback())
                .spoken_accessory("5 min ago", div().child("5 min ago"))
                .spoken_accessory("beta", div().child("beta"))
                .accessory(ListIcon::fallback())
                .into_any_element()
        });
        assert_eq!(height, ListRow::HEIGHT);
    }

    /// The accessories stand at the row's right edge, after the text, so a
    /// long title is cut before it reaches them.
    #[gpui::test]
    fn accessories_stand_right_of_the_text(cx: &mut TestAppContext) {
        let (row, cx) = probe(cx, || {
            ListRow::new("row", "A title long enough to need the whole row and more")
                .spoken_accessory(
                    "5 min ago",
                    div()
                        .debug_selector(|| "accessory".into())
                        .child("5 min ago"),
                )
                .into_any_element()
        });
        let accessory = cx
            .debug_bounds("accessory")
            .expect("the accessory is drawn");
        assert!(accessory.right() <= row.right());
        assert!(accessory.left() > row.center().x);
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
