// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The open view of the card: its tree under a hairline in the height the
//! card leaves, a grid's caption and the footer.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    ScrollEvent, Styled, Window, canvas, div, px,
};
use torchsnap_ui::controls::progress_bar::ProgressBar;
use torchsnap_ui::list::ListRow;
use torchsnap_ui::scroll::Scrollbar;
use torchsnap_ui::theme;

use super::actions::CONTENT_FOCUS;
use super::gadget_view::{self, InlineIcon, ViewSurface};
use super::results_panel::ScrollHandler;
use super::{
    FooterLevel, FooterLine, Launcher, confirmation_footer, elided_host, session, slots, view,
};
use crate::ports::launcher::{ActionSlot, EntryIcon};
use crate::shared::launcher_parts::LauncherFooter;
use crate::shared::launcher_parts::icons::{IconKey, IconState};

/// What runs with the height the view's area was laid out at.
pub(super) type ViewportHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;

/// What the card shows while a view is open: the view in the height the
/// card leaves, which is what the card's fixed height holds besides the
/// search row, the caption and the footer. The view area reports the
/// height it was laid out at.
#[derive(IntoElement)]
pub(super) struct ViewPanel {
    pub(super) surface: Option<ViewSurface<EntryIcon>>,
    /// The view's scrollbar, when the view has no split whose list pane
    /// holds it.
    pub(super) scrollbar: Option<Scrollbar>,
    pub(super) busy: Option<ProgressBar>,
    pub(super) caption: Option<AnyElement>,
    pub(super) footer: Option<LauncherFooter>,
    pub(super) on_wheel: ScrollHandler,
    pub(super) on_viewport: ViewportHandler,
}

impl RenderOnce for ViewPanel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let (on_wheel, on_viewport) = (self.on_wheel, self.on_viewport);
        // Reports the area's height once it is laid out, so the rows it
        // shows follow it.
        let viewport = canvas(
            move |bounds, window, cx| on_viewport(f32::from(bounds.size.height), window, cx),
            |_, (), _, _| {},
        )
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(div().h(px(1.)).bg(palette.border))
            .child(
                div()
                    .id("gadget-view-room")
                    .debug_selector(|| "gadget-view-room".into())
                    // Focus on a control of the view takes the arrows and
                    // Return from the launcher's bindings, in the very key
                    // that follows a Tab.
                    .key_context(CONTENT_FOCUS)
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .on_scroll(move |event, window, cx| on_wheel(event, window, cx))
                    .children(self.surface)
                    .children(self.scrollbar)
                    .children(self.busy.map(|bar| {
                        div()
                            .absolute()
                            .top(px(0.))
                            .left(px(0.))
                            .w_full()
                            .child(bar)
                    }))
                    .child(viewport),
            )
            .children(self.caption)
            .children(self.footer)
    }
}

impl Launcher {
    /// The open view in the result list's place: its tree in the height
    /// the card leaves, the busy indicator while it works on what the user
    /// sent, and the footer with what is wrong.
    pub(super) fn view_panel(&mut self, window: &Window, cx: &mut Context<Self>) -> ViewPanel {
        self.follow_view_scrollbar(cx);
        let in_content = self.content_focused(window, cx);
        let window_height = self.view_window_height();
        let list_window = self.list_window_height();
        let filtered = self.view.as_mut().and_then(view::OpenedView::filtered);
        let now = cx.background_executor().now();
        let stand_ins = self
            .view
            .as_mut()
            .is_some_and(|open| open.stand_ins_due(now, list_window));
        let open = self
            .view
            .as_ref()
            .expect("render_view runs while a view shows");
        let busy = self
            .view_busy(cx)
            .then(|| ProgressBar::new("view-busy", "Working").pulsing());
        // A split's list scrolls in its pane, which holds its scrollbar;
        // without one the room does.
        let split = open.shown_tree().is_some_and(|tree| tree.split().is_some());
        let scrollbar =
            torchsnap_ui::scroll::Scrollbar::new("gadget-view-scrollbar", open.scrollbar.clone());
        let (pane_scrollbar, plain_scrollbar) = if split {
            (Some(scrollbar), None)
        } else {
            (None, Some(scrollbar))
        };
        let surface = open.shown_tree().map(|tree| {
            let icons = gadget_view::view_icons(tree)
                .into_iter()
                .map(|(icon, points)| (icon.clone(), self.view_icon(icon, points, window, cx)))
                .collect();
            let launcher = cx.weak_entity();
            let hover = cx.weak_entity();
            let click = cx.weak_entity();
            ViewSurface::new(
                Arc::clone(tree),
                icons,
                self.time_source.clone(),
                window_height,
            )
            .session(open.session.id)
            .detail_scroll(open.detail_scroll.clone())
            .link_focus(open.link_focus.clone())
            .markdown(Arc::clone(&open.markdown))
            .on_link({
                let launcher = cx.weak_entity();
                let session = open.session.id;
                move |path, _, cx| {
                    torchsnap_ui::released::ignore_released(
                        launcher.update(cx, |this, cx| this.open_view_link(path, session, cx)),
                    );
                }
            })
            .images(
                self.content_images
                    .read(cx)
                    .shown(&open.session.gadget, &open.images),
            )
            .on_images({
                let content = self.content_images.clone();
                let (owner, held) = (open.session.gadget.clone(), Arc::clone(&open.images));
                move |requests, window, cx| {
                    content.update(cx, |images, cx| {
                        images.want(&owner, &held, requests, window, cx);
                    });
                }
            })
            .filtered(filtered.clone())
            .selected(open.surface_selection())
            .scroll(open.scroll)
            .list_top(open.measure.list_top)
            .list_width(open.list_width())
            .stand_ins(stand_ins)
            .on_measure(move |measure, _, cx| {
                torchsnap_ui::released::ignore_released(
                    launcher.update(cx, |this, cx| this.view_measured(measure, cx)),
                );
            })
            .on_hover(move |stop, _, cx| {
                torchsnap_ui::released::ignore_released(
                    hover.update(cx, |this, cx| this.hover_view_stop(stop, cx)),
                );
            })
            .on_click(move |stop, _, cx| {
                torchsnap_ui::released::ignore_released(
                    click.update(cx, |this, cx| this.click_view_stop(stop, cx)),
                );
            })
        });
        // A split's list pages in its pane: its own scroll from the top of
        // the pane's column, in the pane's room.
        let list_scroll = (open.scroll - open.measure.list_top).max(0.0);
        let surface = surface.map(|surface| match pane_scrollbar {
            Some(scrollbar) => surface
                .pane_overlay(scrollbar)
                .list_viewport(list_scroll, list_window),
            None => surface,
        });
        // A grid names its selected cell on a line under the room, which
        // stays in sight however far the grid scrolls.
        let caption = open.shows_grid().then(|| {
            let line = open
                .shown_tree()
                .and_then(|tree| gadget_view::grid_caption(tree, open.surface_selection()));
            torchsnap_ui::layout::selectable(
                "view-grid-caption",
                div()
                    .h(px(torchsnap_ui::list::GridCaption::HEIGHT))
                    .px(px(torchsnap_gadget_ui::ui::layout::GRID_INSET))
                    .children(line),
            )
        });
        let footer = match (&self.footer_line, open.trouble_line()) {
            (
                Some(FooterLine {
                    level: FooterLevel::Warning,
                    text,
                }),
                _,
            ) => Some(LauncherFooter::warning(text.clone())),
            (Some(FooterLine { text, .. }), _) => Some(LauncherFooter::error(text.clone())),
            (None, Some(line)) => Some(LauncherFooter::error(line.to_owned())),
            (None, None) => Some(LauncherFooter::hints(self.view_footer(in_content, cx))),
        };
        ViewPanel {
            surface,
            scrollbar: plain_scrollbar,
            busy,
            caption: caption.map(IntoElement::into_any_element),
            footer,
            on_wheel: Rc::new(cx.listener(|this, event: &ScrollEvent, _, cx| {
                // A wheel line is one row of the shown list, or one cell
                // row of its grid.
                let line = this
                    .view
                    .as_mut()
                    .map_or(ListRow::HEIGHT, view::OpenedView::line_height);
                let delta = -f32::from(event.delta.pixel_delta(px(line)).y);
                this.scroll_view(delta, cx);
            })),
            on_viewport: {
                let launcher = cx.weak_entity();
                Rc::new(move |height, _, cx| {
                    torchsnap_ui::released::ignore_released(
                        launcher.update(cx, |this, cx| this.view_viewport_measured(height, cx)),
                    );
                })
            },
        }
    }

    /// The hints of the open view's footer: the selected stop's slots,
    /// Ctrl+D and Ctrl+U while the detail overflows, and Escape's.
    pub(super) fn view_footer(&self, in_content: bool, cx: &App) -> slots::FooterState {
        let Some(open) = &self.view else {
            return slots::FooterState::default();
        };
        if self.confirm.is_some() {
            return confirmation_footer();
        }
        let mut state = open.footer_state();
        // Return belongs to a focused control of the card then; on a link,
        // it opens the link, and the footer says where it goes.
        if in_content {
            state.primary = open
                .link_focus
                .borrow()
                .now
                .as_deref()
                .map(|host| slots::Hint {
                    combo: slots::slot_key(ActionSlot::Primary),
                    also: None,
                    label: format!("Opens {}", elided_host(host)),
                });
        }
        if open.detail_overflows() {
            let ctrl = torchsnap_ui::keys::Modifiers {
                control: true,
                ..Default::default()
            };
            state.hints.push(slots::Hint {
                combo: torchsnap_ui::keys::Combo::new(ctrl, "D"),
                also: Some(torchsnap_ui::keys::Combo::new(ctrl, "U")),
                label: "Scroll".to_owned(),
            });
        }
        // Escape's hint says what the key does in this view.
        state.hints.push(slots::Hint {
            combo: torchsnap_ui::keys::Combo::key("Escape"),
            also: None,
            label: self.escape_hint(in_content, cx).to_owned(),
        });
        state
    }

    /// An icon of the open view as the icon cache has it, at `points`.
    fn view_icon(&self, icon: &EntryIcon, points: f32, window: &Window, cx: &App) -> InlineIcon {
        match icon {
            EntryIcon::HeroIcon(name) => InlineIcon::Hero(torchsnap_ui::assets::hero_icon_path(
                &session::session(cx).hero_icons,
                name,
            )),
            EntryIcon::Emoji(emoji) => InlineIcon::Emoji(emoji.clone().into()),
            EntryIcon::AssetIcon(_) | EntryIcon::DataUrl(_) => {
                let pixels = (points * window.scale_factor()).round() as u32;
                let key = IconKey::new(icon.clone(), pixels);
                match self.icons.peek(&key) {
                    Some(IconState::Ready(image)) => InlineIcon::Image(image.clone()),
                    _ => InlineIcon::Empty,
                }
            }
        }
    }
}
