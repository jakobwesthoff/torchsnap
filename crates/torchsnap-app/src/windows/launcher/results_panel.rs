// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The result list of the card: the inline view, the visible rows and the
//! footer under them.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use torchsnap_ui::flex::v_flex;
use torchsnap_ui::icon::Icon;

use gpui::{
    App, Context, InteractiveElement, IntoElement, MouseMoveEvent, ParentElement, RenderOnce,
    ScrollEvent, Styled, Window, div, prelude::*, px,
};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::list::ListRow;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;

use super::inline_view::{self, InlineFrame, InlineIcon};
use super::results::Hovered;
use super::{
    FooterLevel, FooterLine, Launcher, Runnable, ShownInline, Stop, inline_icon_pixels, session,
};
use crate::ports::launcher::{ActionSlot, EntryIcon};
use crate::shared::launcher_parts::LauncherFooter;
use crate::shared::launcher_parts::icons::{IconKey, IconState};

/// What the card shows while a query has results: under a hairline the
/// inline view and the rows of the page, then the footer. A wheel over the
/// results scrolls them.
#[derive(IntoElement)]
pub(super) struct ResultsPanel {
    inline: Option<InlineFrame<EntryIcon>>,
    rows: Vec<ListRow>,
    footer: Option<LauncherFooter>,
    on_scroll: ScrollHandler,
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
                    .children(self.rows),
            )
            .children(self.footer)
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

        let rows: Vec<ListRow> = visible
            .map(|index| {
                let entry = &self.results.entries()[index];
                let clicked = entry.clone();
                ListRow::new(("row", index), entry.title.clone())
                    .title_matches(entry.title_positions.clone())
                    .when_some(entry.subtitle.clone(), ListRow::subtitle)
                    .subtitle_matches(entry.subtitle_positions.clone())
                    .icon(self.result_icon(entry.icon.as_ref(), icon_pixels, cx))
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
                        this.run(Runnable::row(&clicked), ActionSlot::Primary, window, cx);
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
                let state = self.footer_state();
                (!state.is_empty()).then(|| LauncherFooter::hints(state))
            }
        };

        ResultsPanel {
            inline,
            rows,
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
    ) -> InlineFrame<EntryIcon> {
        let icons = inline_view::icons(&shown.view.content)
            .into_iter()
            .map(|(icon, size)| (icon.clone(), self.inline_icon(icon, size, window, cx)))
            .collect();
        let selected = !shown.stale && self.stop == Stop::Inline;
        let view = &shown.view;
        let frame = InlineFrame::new(
            inline_view::accessible(view, selected, shown.stale),
            Arc::new(view.content.clone()),
            icons,
            self.time_source.clone(),
        )
        .markdown(Arc::clone(&view.markdown))
        .images(
            self.content_images
                .read(cx)
                .shown(&view.owner, &view.images),
        )
        .on_images({
            let content = self.content_images.clone();
            let (owner, held) = (view.owner.clone(), Arc::clone(&view.images));
            move |requests, window, cx| {
                content.update(cx, |images, cx| {
                    images.want(&owner, &held, requests, window, cx);
                });
            }
        })
        .selected(selected);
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
                this.run(clicked.clone(), ActionSlot::Primary, window, cx);
            }))
    }

    /// An icon of the inline view as the icon cache has it, at the size
    /// the frame draws it.
    fn inline_icon(
        &self,
        icon: &EntryIcon,
        size: torchsnap_gadget_ui::ui::IconSize,
        window: &Window,
        cx: &App,
    ) -> InlineIcon {
        match icon {
            EntryIcon::HeroIcon(name) => InlineIcon::Hero(torchsnap_ui::assets::hero_icon_path(
                &session::session(cx).hero_icons,
                name,
            )),
            EntryIcon::Emoji(emoji) => InlineIcon::Emoji(emoji.clone().into()),
            EntryIcon::AssetIcon(_) | EntryIcon::DataUrl(_) => {
                let key = IconKey::new(icon.clone(), inline_icon_pixels(size, window));
                match self.icons.peek(&key) {
                    Some(IconState::Ready(image)) => InlineIcon::Image(image.clone()),
                    _ => InlineIcon::Empty,
                }
            }
            // The host rewrites an app icon into an asset icon before the
            // launcher gets it.
            EntryIcon::AppIcon(_) => InlineIcon::Empty,
        }
    }

    fn result_icon(&self, icon: Option<&EntryIcon>, icon_pixels: u32, cx: &App) -> Icon {
        match icon {
            None => Icon::fallback().list_box(),
            Some(EntryIcon::HeroIcon(name)) => Icon::hero_path(
                torchsnap_ui::assets::hero_icon_path(&session::session(cx).hero_icons, name),
            )
            .list_box(),
            Some(EntryIcon::Emoji(emoji)) => Icon::emoji(emoji.clone()).list_box(),
            // The host rewrites an app icon into an asset icon before the
            // launcher gets it.
            Some(EntryIcon::AppIcon(_)) => Icon::fallback().list_box(),
            // An icon nobody asked for yet is requested by the next
            // `request_visible_icons`; until then it shows as loading.
            Some(asset @ (EntryIcon::AssetIcon(_) | EntryIcon::DataUrl(_))) => {
                let key = IconKey::new(asset.clone(), icon_pixels);
                match self.icons.peek(&key) {
                    Some(IconState::Ready(image)) => Icon::image(image.clone()).list_box(),
                    Some(IconState::Failed) => Icon::fallback().list_box(),
                    Some(IconState::Loading) if self.icons_to_ask_again.contains(&key) => {
                        Icon::fallback().list_box()
                    }
                    Some(IconState::Loading) | None => Icon::pending().list_box(),
                }
            }
        }
    }
}
