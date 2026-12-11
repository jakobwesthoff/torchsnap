// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The result list of the card: the inline view, the visible rows and the
//! footer under them.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use torchsnap_ui::flex::v_flex;
use torchsnap_ui::layout::Card;
use torchsnap_ui_kit::{Icon, Slot};

use gpui::{
    App, Context, Corners, InteractiveElement, IntoElement, MouseMoveEvent, ParentElement, Pixels,
    RenderImage, RenderOnce, ScrollEvent, Styled, WeakEntity, Window, div, prelude::*, px,
};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::assets::FALLBACK_ICON_NAME;
use torchsnap_ui::scroll::scrollbar::{Metrics, ScrollbarVisibility};
use torchsnap_ui::scroll::{ScrollSource, Scrollbar};
use torchsnap_ui::theme;

use super::inline_owner::InlineOwner;
use super::inline_view::{self, InlineFrame};
use super::results::{Hovered, ROW_HEIGHT};
use super::{FooterLevel, FooterLine, Launcher, Runnable, ShownInline, Stop, session};
use crate::shared::launcher_parts::icons::{IconKey, IconState, template_icon_file};
use crate::shared::launcher_parts::{LauncherFooter, ResultRow};
use crate::views::owner;

/// What the card shows while a query has results: under a hairline the
/// inline view and the rows of the page with their scrollbar along the
/// right edge, which shows on hover only and so takes no strip, then the
/// footer. A wheel over the results scrolls them.
#[derive(IntoElement)]
pub(super) struct ResultsPanel {
    inline: Option<InlineFrame>,
    rows: Vec<ResultRow>,
    scrollbar: Scrollbar,
    footer: Option<LauncherFooter>,
    on_scroll: ScrollHandler,
}

/// The result list as the scrollbar sees it: the rows of the whole list,
/// the page of them in view and the first row of the page, in points.
struct ResultRows {
    launcher: WeakEntity<Launcher>,
    /// Taken at the render that drew the bar, since the launcher cannot be
    /// read while it renders.
    metrics: Metrics,
}

impl ScrollSource for ResultRows {
    fn metrics(&self) -> Metrics {
        self.metrics
    }

    /// Moves the window to the row nearest to `offset`, as the wheel does.
    fn set_offset(&self, offset: f32, cx: &mut App) {
        let start = (offset / ROW_HEIGHT).round() as isize;
        torchsnap_ui::released::ignore_released(self.launcher.update(cx, |this, cx| {
            let rows = start - this.list.visible(this.results.len()).start as isize;
            if this.scroll_rows(rows) {
                cx.notify();
            }
        }));
    }
}

/// What a wheel over a panel runs.
pub(super) type ScrollHandler = Rc<dyn Fn(&ScrollEvent, &mut Window, &mut App)>;

/// The list the rows belong to, which gives their options a context.
pub(super) fn results_accessible() -> Accessible {
    Accessible::labelled(Role::ListBox, "Results")
}

impl RenderOnce for ResultsPanel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let on_scroll = self.on_scroll;
        v_flex()
            .child(div().h(px(1.)).bg(palette.border))
            .child(
                results_accessible()
                    .apply(div().id("results"))
                    .flex()
                    .flex_col()
                    .on_scroll(move |event, window, cx| on_scroll(event, window, cx))
                    .children(self.inline)
                    .child(
                        v_flex()
                            .relative()
                            .child(
                                v_flex()
                                    .debug_selector(|| "results-rows".into())
                                    .children(self.rows),
                            )
                            .child(self.scrollbar),
                    ),
            )
            .children(self.footer)
    }
}

/// `rows` with the last one rounded at its bottom corners to `radius`.
fn round_last_row(mut rows: Vec<ResultRow>, radius: Pixels) -> Vec<ResultRow> {
    if let Some(last) = rows.pop() {
        rows.push(last.corners(bottom_corners(radius)));
    }
    rows
}

fn bottom_corners(radius: Pixels) -> Corners<Pixels> {
    Corners {
        top_left: px(0.),
        top_right: px(0.),
        bottom_right: radius,
        bottom_left: radius,
    }
}

impl Launcher {
    /// The results panel: the inline view, the visible rows and the footer.
    pub(super) fn results_panel(
        &self,
        icon_pixels: u32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> ResultsPanel {
        let count = self.results.len();
        let visible: Range<usize> = self.list.visible(count);
        let selected = match self.stop {
            Stop::Row => Some(self.list.selected()),
            Stop::Inline => None,
        };
        let inline = self
            .inline
            .as_ref()
            .map(|shown| self.render_inline(shown, window, cx));

        let mut rows: Vec<ResultRow> = visible
            .map(|index| {
                let entry = &self.results.entries()[index];
                let clicked = entry.clone();
                let (icon, picture) = self.row_icon(entry.icon.as_ref(), icon_pixels);
                ResultRow::new(format!("row:{index}"), entry.title.clone())
                    .title_highlights(entry.title_positions.clone())
                    .when_some(entry.subtitle.clone(), ResultRow::subtitle)
                    .subtitle_highlights(entry.subtitle_positions.clone())
                    .icon(icon, picture)
                    .selected(Some(index) == selected)
                    // The pointer selects a row only on arriving at it by a
                    // move (see `HoverGate`).
                    .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                        let position = (f32::from(event.position.x), f32::from(event.position.y));
                        let on_it = this.stop == Stop::Row && this.list.selected() == index;
                        // A waiting confirmation keeps the selection on
                        // the row it asks about.
                        if this.hover.follows(Hovered::Row(index), position)
                            && !on_it
                            && this.confirm.is_none()
                        {
                            session::interaction(cx).bump();
                            this.user_moved = true;
                            this.stop = Stop::Row;
                            this.list.select(index, this.results.len());
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run(Runnable::row(&clicked), Slot::Primary, window, cx);
                    }))
            })
            .collect();

        let footer = match &self.footer_line {
            Some(FooterLine {
                level: FooterLevel::Error,
                text,
            }) => Some(LauncherFooter::error(text.clone())),
            Some(FooterLine {
                level: FooterLevel::Warning,
                text,
            }) => Some(LauncherFooter::warning(text.clone())),
            None => {
                let state = self.footer_state(torchsnap_ui::keys::key_system(cx));
                (!state.is_empty()).then(|| LauncherFooter::hints(state))
            }
        };

        // Without a footer the last row ends the card, so it follows the
        // card's bottom corners. The card draws its hairline outside its
        // box, so the row's curve is the card's whole radius.
        if footer.is_none() {
            rows = round_last_row(rows, Card::corner_radius(cx));
        }

        let metrics = Metrics {
            content: count as f32 * ROW_HEIGHT,
            viewport: self.list.page_size() as f32 * ROW_HEIGHT,
            offset: self.list.visible(count).start as f32 * ROW_HEIGHT,
        };
        let scrollbar = Scrollbar::new(
            "results-scrollbar",
            ResultRows {
                launcher: cx.weak_entity(),
                metrics,
            },
        )
        .visibility(ScrollbarVisibility::OnHover);

        ResultsPanel {
            inline,
            rows,
            scrollbar,
            footer,
            on_scroll: Rc::new(cx.listener(Self::on_scroll)),
        }
    }

    /// The inline frame of `shown`, selected when the selection is on it.
    /// The pointer selects it on arriving, a click runs its primary slot,
    /// and its laid-out height comes back to the page arithmetic.
    fn render_inline(
        &self,
        shown: &ShownInline,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> InlineFrame {
        let selected = !shown.stale && self.stop == Stop::Inline;
        let view = &shown.view;
        let root: gpui::SharedString = inline_view::render_root(view).into();
        let owner = self.inline_owner(shown, selected, window, cx);
        let content = {
            let launcher = cx.weak_entity();
            torchsnap_ui::primitive::TreeElement::new(
                root,
                Arc::clone(&shown.tree),
                Rc::new(owner) as Rc<dyn torchsnap_ui::primitive::TreeOwner<String>>,
            )
            // The focus stays in the query field; the view is a stop of the
            // launcher's own selection.
            .no_stops()
            .report_to(self.inline_report.clone())
            .on_frame(move |window, cx| {
                torchsnap_ui::released::ignore_released(
                    launcher.update(cx, |this, cx| this.inline_frame(window, cx)),
                );
            })
            .into_any_element()
        };
        let frame = InlineFrame::new(
            inline_view::accessible(view, selected, shown.stale),
            content,
        );
        let launcher = cx.weak_entity();
        let frame = frame.on_measure(move |height, _, cx| {
            torchsnap_ui::released::ignore_released(
                launcher.update(cx, |this, cx| this.measured_inline(height, cx)),
            );
        });
        if shown.stale {
            return frame;
        }
        let clicked = Runnable::inline(&shown.view);
        frame
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let position = (f32::from(event.position.x), f32::from(event.position.y));
                if this.hover.follows(Hovered::Inline, position)
                    && this.stop != Stop::Inline
                    && this.live_inline().is_some()
                    && this.confirm.is_none()
                {
                    session::interaction(cx).bump();
                    this.user_moved = true;
                    this.stop = Stop::Inline;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.run(clicked.clone(), Slot::Primary, window, cx);
            }))
    }

    /// The owner of this frame of `shown`'s tree, drawn selected or not.
    pub(super) fn inline_owner(
        &self,
        shown: &ShownInline,
        selected: bool,
        window: &Window,
        cx: &App,
    ) -> InlineOwner {
        let view = &shown.view;
        let requests = owner::image_requests(&self.inline_report, window.scale_factor());
        let shown_images = self
            .content_images
            .read(cx)
            .shown(&view.owner, &view.images);
        InlineOwner {
            markdown: view.markdown.clone(),
            images: owner::FramePictures::new(requests, shown_images),
            icons: self.icon_pictures(&shown.icons, &Arc::new(view.icons.clone()), window),
            content_prefix: inline_view::content_prefix(view).into(),
            selected,
            time_source: self.time_source.clone(),
        }
    }

    /// A frame of the inline view is laid out: the pictures it drew are
    /// decoded for their boxes, and one it drew on its way although the
    /// launcher held it draws in the next frame.
    fn inline_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.inline.as_ref().map(|shown| Arc::clone(&shown.view)) else {
            return;
        };
        let requests = owner::image_requests(&self.inline_report, window.scale_factor());
        let drawn = owner::drawn_by_path(&requests);
        let late = {
            let images = self.content_images.read(cx);
            owner::drawn_late(&self.inline_drawn_images, &drawn, |request| {
                images.holds(&view.owner, &view.images, request)
            })
        };
        let late = !late.is_empty();
        self.inline_drawn_images = drawn;
        self.content_images.update(cx, |images, cx| {
            images.want(
                &view.owner,
                &view.images,
                requests.into_iter().map(|(_, request)| request).collect(),
                window,
                cx,
            );
        });
        // The frame is still being drawn, and GPUI drops a notify made
        // during a draw; the deferred one redraws once it is over.
        if late {
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                torchsnap_ui::released::ignore_released(this.update(cx, |_, cx| cx.notify()));
            });
        }
    }

    /// The icon of a result row, and its picture once the icon cache holds
    /// it decoded at `icon_pixels`. A picture not asked for yet is asked
    /// for by the next `request_visible_icons`; until then its box shows
    /// the placeholder of a picture on its way.
    pub(super) fn row_icon(
        &self,
        icon: Option<&Icon>,
        icon_pixels: u32,
    ) -> (Icon, Option<Arc<RenderImage>>) {
        let fallback = || (Icon::HeroIcon(FALLBACK_ICON_NAME.to_owned()), None);
        let (asset, drawn) = match icon {
            None => return fallback(),
            Some(Icon::HeroIcon(name)) => return (Icon::HeroIcon(name.clone()), None),
            Some(Icon::Emoji(emoji)) => return (Icon::Emoji(emoji.clone()), None),
            // The host rewrites an app icon into an asset icon before the
            // launcher gets it.
            Some(Icon::AppIcon(_)) => return fallback(),
            // The row draws a template icon from its file.
            Some(template @ Icon::AssetIcon(_)) if template_icon_file(template).is_some() => {
                return (template.clone(), None);
            }
            Some(asset @ Icon::AssetIcon(path)) => (asset, Icon::AssetIcon(path.clone())),
            Some(asset @ Icon::DataUrl(url)) => (asset, Icon::DataUrl(url.clone())),
        };
        let key = IconKey::new(asset.clone(), icon_pixels);
        match self.icons.peek(&key) {
            Some(IconState::Ready(image)) => (drawn, Some(image.clone())),
            Some(IconState::Failed) => fallback(),
            Some(IconState::Loading) if self.icons_to_ask_again.contains(&key) => fallback(),
            Some(IconState::Loading) | None => (drawn, None),
        }
    }
}
