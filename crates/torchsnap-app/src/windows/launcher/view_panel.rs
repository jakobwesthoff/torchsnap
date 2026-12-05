// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The open view of the card: its tree, drawn by the renderer under a
//! hairline in the height the card leaves, placeholder rows while its first
//! tree is on its way, and the footer.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, Pixels, Point,
    RenderOnce, SharedString, Styled, Window, div, px,
};
use torchsnap_markdown::Document;
use torchsnap_ui::controls::progress_bar::ProgressBar;
use torchsnap_ui::controls::time_label::{Now, SystemClock, TimeSource as _};
use torchsnap_ui::flex::v_flex;
use torchsnap_ui::layout::Card;
use torchsnap_ui::primitive::report::FocusedStop;
use torchsnap_ui::primitive::stops::TabStop;
use torchsnap_ui::primitive::{ActionableState, ModalArea, Picture, TreeElement, TreeOwner};
use torchsnap_ui::theme;
use torchsnap_ui_kit::components::{EntrySize, placeholder_rows};
use torchsnap_ui_kit::primitives::ImageSource;
use torchsnap_ui_kit::text::Block;
use torchsnap_ui_kit::{Action, Icon, Slot};

use super::actions::{CONTENT_FOCUS, SCROLLER_FOCUS};
use super::results::PAGE_SIZE;
use super::view_owner::{self, IconPictures, Selection, ViewOwner};
use super::{FooterLevel, FooterLine, Launcher, confirmation_footer, elided_host, slots};
use crate::ports::launcher::{ActionSlot, ViewTree};
use crate::shared::launcher_parts::LauncherFooter;
use crate::shared::launcher_parts::icons::{IconKey, IconState};

/// What the card shows while a view is open: the view in the height the
/// card leaves besides the search row and the footer.
#[derive(IntoElement)]
pub(super) struct ViewPanel {
    pub(super) tree: Option<AnyElement>,
    pub(super) busy: Option<ProgressBar>,
    pub(super) footer: Option<LauncherFooter>,
    /// A link or a scrolling `div` of the view has the focus: Return and the
    /// arrows belong to it, not to the launcher's selection.
    pub(super) content_focus: bool,
    /// A scrolling `div` has the focus: the arrows and page keys scroll it.
    pub(super) scroller_focus: bool,
}

impl RenderOnce for ViewPanel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let area = div().id("view-area").debug_selector(|| "view-area".into());
        let area = match (self.content_focus, self.scroller_focus) {
            (_, true) => area.key_context(format!("{CONTENT_FOCUS} {SCROLLER_FOCUS}").as_str()),
            (true, false) => area.key_context(CONTENT_FOCUS),
            (false, false) => area,
        };
        v_flex()
            .flex_1()
            .min_h_0()
            .child(div().h(px(1.)).bg(palette.border))
            .child(
                area.relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .children(self.tree)
                    .children(self.busy.map(|bar| {
                        div()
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

/// The placeholder rows of a view waiting for its first tree, drawn under
/// a root of their own beside the view's `root`, without stops, so neither
/// the keyboard nor the pointer reaches into them.
fn waiting_rows(root: &SharedString) -> AnyElement {
    // The card gives a view the height of a page of result rows and the
    // room a footer shorter than its tallest leaves, so a row more than a
    // page fills it; the area clips the rest.
    let rows = placeholder_rows(EntrySize::Single, PAGE_SIZE + 1);
    TreeElement::new(
        format!("{root}:waiting"),
        Rc::new(rows),
        Rc::new(WaitingOwner) as Rc<dyn TreeOwner<String>>,
    )
    .no_stops()
    .into_any_element()
}

/// The owner of the placeholder rows: they hold nothing to run, select,
/// load or open.
struct WaitingOwner;

impl TreeOwner<String> for WaitingOwner {
    fn run(&self, _: &str, _: Slot, _: &Action<String>, _: &mut Window, _: &mut App) {}

    fn dismiss(&self, _: &str, _: &String, _: &mut Window, _: &mut App) {}

    fn actionable_state(&self, _: &str) -> ActionableState {
        ActionableState::default()
    }

    fn selected_index(&self, _: &str) -> Option<u32> {
        None
    }

    fn image(&self, _: &str, _: &ImageSource) -> Picture {
        Picture::Failed
    }

    fn icon_image(&self, _: &Icon, _: f32) -> Picture {
        Picture::Failed
    }

    fn document(&self, _: &str, _: &Block) -> Option<Arc<Document>> {
        None
    }

    fn open_link(&self, _: &str, _: usize, _: &str, _: &mut Window, _: &mut App) {}

    fn pointed(&self, _: &str, _: Point<Pixels>, _: &mut Window, _: &mut App) {}

    fn now(&self) -> Now {
        SystemClock.now()
    }
}

impl Launcher {
    /// The open view in the result list's place: its tree in the height
    /// the card leaves, the busy indicator while it works on what the user
    /// sent, and the footer with what is wrong.
    pub(super) fn view_panel(&mut self, window: &Window, cx: &mut Context<Self>) -> ViewPanel {
        let in_content = self.content_focused(window, cx);
        let open = self
            .view
            .as_ref()
            .expect("render_view runs while a view shows");
        let busy = self
            .view_busy(cx)
            .then(|| ProgressBar::new("view-busy", "Working").pulsing());
        let content_focus = open.keyboard.content_stop_focused(window);
        let scroller_focus = open.keyboard.scroller_focused(window);
        let shown = open
            .tree
            .as_ref()
            .filter(|_| open.shown_tree().is_some())
            .map(|(version, tree)| {
                let launcher = cx.weak_entity();
                let owner =
                    self.view_owner(launcher.clone(), *version, Arc::clone(tree), window, cx);
                // TODO: `TreeElement` takes its tree behind an `Rc`, so each
                // frame copies the view's tree once; sharing the host's
                // `Arc` needs the element to take one.
                TreeElement::new(
                    open.keyboard.root().clone(),
                    Rc::new(tree.tree.clone()),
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
        // Before the first tree, the rows a list shows for the rows it has
        // not been sent stand in for it. A first tree the host refused
        // leaves the area to the footer's reason, as nothing is on its way.
        let tree = match shown {
            Some(tree) => Some(tree),
            None if open.tree.is_none() && open.trouble.is_none() => {
                Some(waiting_rows(open.keyboard.root()))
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
        ViewPanel {
            tree,
            busy,
            footer,
            content_focus,
            scroller_focus,
        }
    }

    /// The owner of this frame of the view's tree `version`.
    fn view_owner(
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
        let focused = match keyboard.report.focused_stop(window) {
            Some(FocusedStop::Stop(path)) => keyboard
                .keyboard
                .stop_at(&path)
                .filter(|&stop| {
                    matches!(
                        keyboard.keyboard.stops()[stop],
                        TabStop::Group { .. } | TabStop::Collection { .. }
                    )
                })
                .and_then(|stop| keyboard.keyboard.current(stop))
                .map(|current| current.path),
            _ => None,
        };
        let requests = view_owner::image_requests(&keyboard.report, window.scale_factor());
        let shown = self
            .content_images
            .read(cx)
            .shown(&open.session.gadget, &open.images);
        ViewOwner {
            launcher,
            session: open.session.id,
            version,
            root: keyboard.root().clone(),
            selection: Selection {
                members: keyboard.keyboard.selected_members(),
                focused,
                rows: keyboard.keyboard.selected_rows(),
                reveals: keyboard.keyboard.reveals(),
            },
            images: view_owner::shown_by_path(&requests, &shown),
            icons: self.icon_pictures(&tree.tree, &tree.icons, window),
            time_source: self.time_source.clone(),
            tree,
            card: self.card_bounds.get().map(|bounds| ModalArea {
                bounds,
                corner_radius: px(Card::CORNER_RADIUS),
            }),
        }
    }

    /// The picture icons of `content` the icon cache holds, at the sizes
    /// the content draws them.
    pub(super) fn icon_pictures(
        &self,
        content: &torchsnap_ui_kit::Primitive<String>,
        entries: &std::collections::HashMap<
            torchsnap_ui_kit::Icon,
            crate::ports::launcher::EntryIcon,
        >,
        window: &Window,
    ) -> IconPictures {
        let scale = window.scale_factor();
        let pictures = view_owner::tree_icons(content)
            .into_iter()
            .filter_map(|(icon, side)| {
                let entry = entries.get(&icon)?;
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
            entries: entries.clone(),
            pictures,
            scale,
        }
    }

    /// The hints of the open view's footer: the selected actionable's slots,
    /// Ctrl+D and Ctrl+U while the detail overflows, and Escape's.
    pub(super) fn view_footer(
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
        let mut state = open.footer_state(window);
        // Return belongs to a focused control of the card then; on a link,
        // it opens the link, and the footer says where it goes.
        if in_content {
            let link = window
                .and_then(|window| open.keyboard.focused_link(window))
                .and_then(|(path, index)| {
                    let tree = open.shown_tree()?;
                    let link = tree.actions.link(open.keyboard.host_path(&path), index)?;
                    Some(link.host().to_owned())
                });
            state.primary = link.map(|host| slots::Hint {
                combo: slots::slot_key(ActionSlot::Primary),
                also: None,
                label: format!("Opens {}", elided_host(&host)),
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
            label: self.escape_hint(in_content, cx),
        });
        state
    }
}
