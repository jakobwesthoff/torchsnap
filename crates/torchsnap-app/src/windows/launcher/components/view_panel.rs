// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The open view of the card: its tree, drawn by the renderer under a
//! hairline as tall as its content, at most the height the card leaves, a
//! placeholder row while its first tree is on its way, and the footer.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, px,
};
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_ui::controls::progress_bar::ProgressBar;
use torchsnap_ui::flex::v_flex;
use torchsnap_ui::keys::{Combo, Modifiers, PhysicalKey};
use torchsnap_ui::layout::{Card, HintAction};
use torchsnap_ui::primitive::{ModalArea, Picture, TreeElement, TreeOwner};
use torchsnap_ui::scroll::ScrollbarVisibility;
use torchsnap_ui::theme;
use torchsnap_ui_kit::components::{EntrySize, placeholder_rows};
use torchsnap_ui_kit::{Primitive, Size, Slot};

use crate::components::gadget_view::owner::{self, IconPictures, Selection, ViewOwner};
use crate::logging::view_trace::{self, Detail, Step};
use crate::ports::launcher::ViewTree;
use crate::windows::launcher::components::LauncherFooter;
use crate::windows::launcher::gadget_view::handler::LauncherHandler;
use crate::windows::launcher::icon_cache::{IconKey, IconState};
use crate::windows::launcher::keys::{Cancel, ScrollDetail};
use crate::windows::launcher::view::{confirmation_footer, elided_host};
use crate::windows::launcher::{FooterLevel, FooterLine, Launcher, slots};

/// What the card shows while a view is open: the view as tall as its
/// content, at most the height the card leaves besides the search row and
/// the footer.
#[derive(IntoElement)]
pub(in crate::windows::launcher) struct ViewPanel {
    pub(in crate::windows::launcher) tree: Option<AnyElement>,
    pub(in crate::windows::launcher) busy: Option<ProgressBar>,
    pub(in crate::windows::launcher) footer: Option<LauncherFooter>,
}

impl RenderOnce for ViewPanel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let area = div().id("view-area").debug_selector(|| "view-area".into());
        // The panel and the area start at their content's height. They grow
        // into a card of fixed height and shrink, down to 0, in a card
        // whose greatest height the content would pass. The area is a
        // column, so the tree in it is a flex item that shrinks with it.
        v_flex()
            .flex_auto()
            .min_h_0()
            .child(div().h(px(1.)).flex_none().bg(palette.border))
            .child(
                area.relative()
                    .flex()
                    .flex_col()
                    .flex_auto()
                    .min_h_0()
                    .overflow_hidden()
                    .children(self.tree)
                    .children(self.busy.map(|bar| {
                        div()
                            .debug_selector(|| "view-busy-bar".into())
                            .absolute()
                            .top(px(0.))
                            .left(px(0.))
                            .w_full()
                            .child(bar)
                    })),
            )
            .children(self.footer)
    }
}

/// The placeholder row of a view waiting for its first tree, drawn under
/// a root of its own beside the view's `root`, without stops, so neither
/// the keyboard nor the pointer reaches into it. The area is as tall as
/// what it shows, so the card starts at one row and grows with the view.
fn waiting_row(root: &SharedString) -> AnyElement {
    let row: torchsnap_ui_kit::Primitive<String> = placeholder_rows(EntrySize::Single, 1);
    TreeElement::inert(format!("{root}:waiting"), Arc::new(row))
        .no_stops()
        .into_any_element()
}

impl Launcher {
    /// Whether the open view gets the whole area, a full page of result
    /// rows high, rather than its content's height. Its tree's root asks
    /// for it with a least height of 100 %, which resolves against the area
    /// only once the area has a height of its own. An open dialog, the
    /// view's or the host's confirmation, gets it too: the dialog stands
    /// over the card and does not size it.
    pub(in crate::windows::launcher) fn view_takes_the_whole_area(&self) -> bool {
        let root_asks = self
            .view
            .as_ref()
            .and_then(|open| open.shown_tree())
            .is_some_and(|tree| {
                matches!(&*tree.tree, Primitive::Div(root)
                    if root.sizing.min.height == Size::Fraction(1.0))
            });
        root_asks || self.overlay_open()
    }

    /// The open view in the result list's place: its tree, at most the
    /// height the card leaves, the busy indicator while it works on what
    /// the user sent, and the footer with what is wrong.
    pub(in crate::windows::launcher) fn view_panel(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> ViewPanel {
        view_trace::record(Step::PanelStarted, Detail::default);
        let in_content = self.content_focused(window, cx);
        let open = self
            .view
            .as_ref()
            .expect("render_view runs while a view shows");
        let busy = self
            .view_busy(cx)
            .then(|| ProgressBar::new("view-busy", "Working").sliding().slim());
        let shown = open
            .tree
            .as_ref()
            .filter(|_| open.shown_tree().is_some())
            .map(|(version, tree)| {
                let launcher = cx.weak_entity();
                let owner =
                    self.view_owner(launcher.clone(), *version, Arc::clone(tree), window, cx);
                TreeElement::new(
                    open.keyboard.root().clone(),
                    Arc::clone(&tree.tree),
                    Rc::new(owner) as Rc<dyn TreeOwner<String>>,
                )
                .report_to(open.keyboard.report.clone())
                .on_frame(move |window, cx| {
                    torchsnap_ui::released::ignore_released(
                        launcher.update(cx, |this, cx| this.view_frame(window, cx)),
                    );
                })
                .into_any_element()
            });
        // Before the first tree, the row a list shows for a row it has not
        // been sent stands in for it. A first tree the host refused
        // leaves the area to the footer's reason, as nothing is on its way.
        let tree = match shown {
            Some(tree) => Some(tree),
            None if open.tree.is_none() && open.trouble.is_none() => {
                Some(waiting_row(open.keyboard.root()))
            }
            None => None,
        };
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
            (None, None) => Some(LauncherFooter::hints(self.view_footer(
                in_content,
                Some(window),
                cx,
            ))),
        };
        ViewPanel { tree, busy, footer }
    }

    /// The owner of this frame of the view's tree `version`.
    pub(in crate::windows::launcher) fn view_owner(
        &self,
        launcher: gpui::WeakEntity<Launcher>,
        version: u64,
        tree: Arc<ViewTree>,
        window: &Window,
        cx: &App,
    ) -> ViewOwner {
        let open = self.view.as_ref().expect("a view shows");
        let keyboard = &open.keyboard;
        // The member that draws focused: the selection of the tabgroup,
        // list or grid that has the keyboard focus.
        let focused = keyboard
            .focused_selection(window)
            .map(|current| current.path);
        let requests = owner::image_requests(&keyboard.report, window.scale_factor());
        let shown = self
            .content_images
            .read(cx)
            .shown(open.session.gadget(), &open.images);
        ViewOwner {
            handler: Rc::new(LauncherHandler(launcher)),
            session: open.session.id(),
            version,
            root: keyboard.root().clone(),
            selection: Selection {
                members: keyboard.keyboard.selected_members(),
                focused,
                rows: keyboard.keyboard.selected_rows(),
                reveals: keyboard.keyboard.reveals(),
                overlay: keyboard.keyboard.overlay_shows(),
            },
            images: owner::FramePictures::new(requests, shown),
            icons: self.icon_pictures(&open.tree_icons, &open.icon_entries, window),
            time_source: self.time_source.clone(),
            tree,
            card: self.card_bounds.get().map(|bounds| ModalArea {
                bounds,
                corner_radius: Card::corner_radius(cx),
            }),
            scrollbars: ScrollbarVisibility::OnHover,
        }
    }

    /// The picture icons of a tree the icon cache holds, at the sizes the
    /// tree draws them: `icons` from `owner::tree_icons`.
    pub(in crate::windows::launcher) fn icon_pictures(
        &self,
        icons: &[(torchsnap_ui_kit::Icon, f32)],
        entries: &Arc<std::collections::HashMap<torchsnap_ui_kit::Icon, EntryIcon>>,
        window: &Window,
    ) -> IconPictures {
        let scale = window.scale_factor();
        let pictures = icons
            .iter()
            .filter_map(|(icon, side)| {
                let entry = entries.get(icon)?;
                let pixels = (side * scale).round() as u32;
                let picture = match self.icons.peek(&IconKey::new(entry.clone(), pixels)) {
                    Some(IconState::Ready(image)) => Picture::Ready(image.clone()),
                    Some(IconState::Failed) => Picture::Failed,
                    Some(IconState::Loading) | None => return None,
                };
                Some(((entry.clone(), pixels), picture))
            })
            .collect();
        IconPictures {
            entries: Arc::clone(entries),
            pictures,
            scale,
        }
    }

    /// The hints of the open view's footer: the selected actionable's slots,
    /// Ctrl+D and Ctrl+U while the detail overflows, and Escape's.
    pub(in crate::windows::launcher) fn view_footer(
        &self,
        in_content: bool,
        window: Option<&Window>,
        cx: &App,
    ) -> slots::FooterState {
        let Some(open) = &self.view else {
            return slots::FooterState::default();
        };
        if self.confirm.is_some() {
            return confirmation_footer();
        }
        let os = torchsnap_ui::keys::key_system(cx);
        let mut state = open.footer_state(window, os);
        // Return belongs to a focused control of the card then; on a link,
        // it opens the link, and the footer says where it goes.
        if in_content {
            let link = window
                .and_then(|window| open.keyboard.focused_link(window))
                .and_then(|(path, index)| {
                    let tree = open.shown_tree()?;
                    let link = tree
                        .actions
                        .link(open.keyboard.ui_tree_path(&path), index)?;
                    Some(link.host().to_owned())
                });
            state.primary = link.map(|host| slots::Hint {
                combo: slots::slot_key(Slot::Primary, os),
                also: None,
                label: format!("Opens {}", elided_host(&host)),
                action: None,
            });
        }
        if open.detail_overflows() {
            state.hints.push(slots::Hint {
                combo: Combo::new(Modifiers::CONTROL, PhysicalKey::Letter('D')),
                also: Some(Combo::new(Modifiers::CONTROL, PhysicalKey::Letter('U'))),
                label: "Scroll".to_owned(),
                action: Some(HintAction::new(ScrollDetail(true))),
            });
        }
        // Escape's hint says what the key does in this view.
        state.hints.push(slots::Hint {
            combo: Combo::key(PhysicalKey::Escape),
            also: None,
            label: self.escape_hint(in_content, window, cx),
            action: Some(HintAction::new(Cancel)),
        });
        state
    }
}
