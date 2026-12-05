// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One row of a result list: an icon, the title and an optional
//! subtitle with the query's matches highlighted, optional accessories at
//! the right edge, and a 2 px left border that turns accent when the row
//! is selected.

use crate::text::label::{StepStyled, TextStep};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, HighlightStyle, MouseMoveEvent,
    SharedString, StyledText, Window, div, prelude::*, px,
};

use crate::a11y::{Accessible, Role};
use crate::icon::Icon;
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
    pub const HEIGHT: f32 = 10.0 + Icon::LIST_SIZE + 10.0;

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
                .text_step(TextStep::Sm, &crate::theme::metrics(cx))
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
        // The row sets its own alignment so that a parent which centres its
        // text, like the welcome page's column, does not move title and
        // subtitle.
        accessible
            .apply(row)
            .text_left()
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
                            .text_step(TextStep::Base, &crate::theme::metrics(cx))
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
                        .text_step(TextStep::Sm, &crate::theme::metrics(cx))
                        .text_color(palette.text_muted)
                        .children(self.accessories),
                )
            })
    }
}

#[cfg(test)]
#[path = "list_row_tests.rs"]
mod tests;
