// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One result (`ResultRow.tsx`): an icon, the title and an optional
//! subtitle with the query's matches highlighted, and a 2 px left border
//! that turns accent when the row is selected.

use std::ops::Range;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, HighlightStyle, MouseMoveEvent,
    SharedString, StyledText, Window, div, prelude::*, px,
};

use super::ResultIcon;
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::theme;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MouseMoveHandler = Box<dyn Fn(&MouseMoveEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct ResultRow {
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

impl ResultRow {
    /// `py-2.5` around the icon box.
    pub const HEIGHT: f32 = 10.0 + ResultIcon::SIZE + 10.0;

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

    pub fn title_matches(mut self, char_positions: Vec<usize>) -> Self {
        self.title_matches = char_positions;
        self
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn subtitle_matches(mut self, char_positions: Vec<usize>) -> Self {
        self.subtitle_matches = char_positions;
        self
    }

    pub fn icon(mut self, icon: impl IntoElement) -> Self {
        self.icon = Some(icon.into_any_element());
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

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
        Accessible::labelled(Role::ListBoxOption, label)
    }
}

impl RenderOnce for ResultRow {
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

        let selected = self.selected;
        let row = div().id(self.id.clone());
        accessible
            .apply(row)
            .aria_selected(selected)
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

/// Turns matched char positions into the sorted, merged byte ranges
/// `StyledText::with_highlights` expects. Positions past the end are
/// ignored.
pub fn highlight_ranges(
    text: &str,
    char_positions: &[usize],
    style: HighlightStyle,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut positions = char_positions.to_vec();
    positions.sort_unstable();
    positions.dedup();
    let byte_offsets: Vec<usize> = text.char_indices().map(|(offset, _)| offset).collect();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for position in positions {
        let Some(&start) = byte_offsets.get(position) else {
            continue;
        };
        let end = byte_offsets
            .get(position + 1)
            .copied()
            .unwrap_or(text.len());
        match ranges.last_mut() {
            Some(last) if last.end == start => last.end = end,
            _ => ranges.push(start..end),
        }
    }
    ranges.into_iter().map(|range| (range, style)).collect()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::{Modifiers, TestAppContext, point};

    use super::*;
    use torchsnap_ui::a11y::{Accessible, Role};
    use torchsnap_ui::test_support::{laid_out_height, probe};

    #[test]
    fn a_row_is_a_list_option_named_by_its_title_and_subtitle() {
        let row = ResultRow::new("row", "Safari").subtitle("/Applications/Safari.app");
        assert_eq!(
            row.accessible(),
            Accessible::labelled(Role::ListBoxOption, "Safari, /Applications/Safari.app")
        );
        let plain = ResultRow::new("row", "Safari");
        assert_eq!(
            plain.accessible(),
            Accessible::labelled(Role::ListBoxOption, "Safari")
        );
    }

    #[gpui::test]
    fn a_row_is_as_high_with_and_without_subtitle(cx: &mut TestAppContext) {
        let plain = laid_out_height(cx, || {
            ResultRow::new("row", "Safari")
                .icon(ResultIcon::fallback())
                .into_any_element()
        });
        assert_eq!(plain, ResultRow::HEIGHT);
        let with_subtitle = laid_out_height(cx, || {
            ResultRow::new("row", "Safari")
                .title_matches(vec![0, 1])
                .subtitle("/Applications/Safari.app")
                .subtitle_matches(vec![14])
                .icon(ResultIcon::fallback())
                .selected(true)
                .into_any_element()
        });
        assert_eq!(with_subtitle, ResultRow::HEIGHT);
    }

    #[gpui::test]
    fn clicks_and_mouse_moves_reach_their_handlers(cx: &mut TestAppContext) {
        let clicks = Rc::new(Cell::new(0));
        let moves = Rc::new(Cell::new(0));
        let (bounds, cx) = probe(cx, {
            let (clicks, moves) = (clicks.clone(), moves.clone());
            move || {
                let (clicks, moves) = (clicks.clone(), moves.clone());
                ResultRow::new("row", "Safari")
                    .icon(ResultIcon::fallback())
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

    /// The byte ranges as `(start, end)` pairs.
    fn ranges(text: &str, positions: &[usize]) -> Vec<(usize, usize)> {
        highlight_ranges(text, positions, HighlightStyle::default())
            .into_iter()
            .map(|(range, _)| (range.start, range.end))
            .collect()
    }

    #[test]
    fn adjacent_positions_merge_into_one_range() {
        assert_eq!(ranges("Safari", &[0, 1, 2]), [(0, 3)]);
        assert_eq!(ranges("Safari", &[0, 2]), [(0, 1), (2, 3)]);
    }

    #[test]
    fn positions_are_chars_and_ranges_are_bytes() {
        // `ü` and `ß` take two bytes each.
        assert_eq!(ranges("Grüße", &[2, 3]), [(2, 6)]);
        assert_eq!(ranges("Grüße", &[4]), [(6, 7)]);
    }

    #[test]
    fn unsorted_duplicate_and_out_of_range_positions_are_tolerated() {
        assert_eq!(ranges("Safari", &[3, 1, 1, 2, 40]), [(1, 4)]);
        assert!(ranges("", &[0]).is_empty());
    }
}
