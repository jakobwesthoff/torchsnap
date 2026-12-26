// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The settings window: a sidebar of pages and the page of the selected
//! one.
//!
//! This module is the shell. It owns the window's size and chrome, the
//! sidebar, which page is shown, and what every gadget page shares (the
//! failed-start card). What a page shows is decided in [`routes`]: one
//! function with one arm per [`Destination`], so the package that builds a
//! page replaces its arm and touches nothing else here.
//!
//! The selected page lives in the window. A reopened window keeps it when
//! the request names none, and a closed window forgets it: the next one
//! starts on [`Destination::START`].

use gpui::{
    App, Context, ElementId, Entity, FocusHandle, Focusable, IntoElement, ParentElement, Render,
    ScrollHandle, SharedString, Styled, Subscription, Window, div, point, prelude::*, px,
};
use torchsnap_ui::actions::{FocusCycling as _, focus_keys, keep_focus};
use torchsnap_ui::flex::v_flex;
use torchsnap_ui::key_table::KeyTable;
use torchsnap_ui::layout::banner::{Banner, BannerKind};
use torchsnap_ui::layout::window_chrome::{Chrome, WindowChrome};
use torchsnap_ui::overlay::modal::BehindModal;
use torchsnap_ui::scroll::scroll_view::ScrollView;
use torchsnap_ui::theme;

use crate::app_state;
use crate::models::gadgets::{GadgetsModel, crash_banner_text, problem_banner_text};
use crate::models::install::InstallRequestArrived;
use crate::models::settings::{RETRYING_SAVE, SaveState, SettingsModel};
use crate::shell::chrome::window_chrome;
use crate::shell::registry;
use crate::shell::spec::WindowId;

mod destination;
mod navigation;
mod page_frame;
mod routes;
mod window;

pub mod install;
pub mod page_view;
pub mod pages;
pub mod sources;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod screenshots;

pub use destination::Destination;

/// The key context of the window root.
pub const CONTEXT: &str = "Settings";

/// The window's size and the smallest it can be resized to.
pub const WINDOW_SIZE: (f32, f32) = (720.0, 520.0);
pub const MINIMUM_SIZE: (f32, f32) = (600.0, 400.0);

/// The space around the page, which keeps its first line below the
/// title bar. The top is larger than the sides so the page
/// starts where the sidebar's first item does.
const PAGE_PADDING: (f32, f32, f32, f32) = (48.0, 32.0, 24.0, 24.0);

/// The page column's spacing between the failure card and the page.
const PAGE_GAP: f32 = 16.0;

/// Tab and Shift+Tab. The pages' own keys come with their components.
pub fn keys() -> KeyTable {
    focus_keys(CONTEXT)
}

/// Makes the window known to the registry.
pub fn init(cx: &mut App) {
    registry::register::<Settings>(cx);
}

/// The bar above the page about settings that could not be saved.
#[derive(Debug, Clone, PartialEq)]
struct SaveBar {
    id: ElementId,
    kind: BannerKind,
    message: SharedString,
    /// The bar offers Retry; not while one runs.
    retry: bool,
    /// See [`Banner::announcement`].
    announcement: Option<u64>,
}

pub struct Settings {
    destination: Destination,
    gadgets: Entity<GadgetsModel>,
    settings: Entity<SettingsModel>,
    /// Whether the settings could not be written and a Retry runs. Copied
    /// from the model so the window renders again only when it changes.
    save: SaveState,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl Settings {
    pub(crate) fn new(
        start: Option<String>,
        gadgets: Entity<GadgetsModel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let installs = crate::install::try_model(cx);
        let requests_wait = installs
            .as_ref()
            .is_some_and(|installs| !installs.read(cx).requests().is_empty());
        let destination = match start {
            Some(id) => Destination::resolve(&id, gadgets.read(cx).gadgets()),
            // Requests that wait when the window opens are reviewed on
            // the Gadgets page.
            None if requests_wait => Destination::Gadgets,
            None => Destination::START,
        };

        let settings = app_state::models(cx).settings;
        let save = settings.read(cx).save_state();
        // Every setting of every page is saved through this model, so a
        // failed save is shown by the window, not by a page.
        let on_settings = cx.observe(&settings, |this, settings, cx| {
            let save = settings.read(cx).save_state();
            if this.save != save {
                this.save = save;
                cx.notify();
            }
        });
        // Gadgets appear and fail while the window is open.
        let on_gadgets = cx.observe(&gadgets, |_, _, cx| cx.notify());
        // Focus goes back to the window when the element that held it
        // leaves: Retry turning into a notice, the restart bar going, the
        // install review closing.
        let focus = cx.focus_handle();
        let on_focus_lost = keep_focus(&focus, window, cx);
        let mut subscriptions = vec![on_settings, on_gadgets, on_focus_lost];
        if let Some(installs) = &installs {
            // The Gadgets page lists what installs left pending and the
            // errors of uninstalling.
            subscriptions.push(cx.observe(installs, |_, _, cx| cx.notify()));
            subscriptions.push(
                cx.subscribe(installs, |this, _, _: &InstallRequestArrived, cx| {
                    this.show_install_queue(cx)
                }),
            );
        }

        // Without a focused element Tab and the keymap have no window
        // to reach.
        window.focus(&focus, cx);

        Self {
            destination,
            gadgets,
            settings,
            save,
            focus,
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    /// The page shown. A gadget page whose gadget left the host's list
    /// shows [`Destination::FALLBACK`] instead.
    pub fn destination(&self, cx: &App) -> Destination {
        match &self.destination {
            Destination::Gadget(id) => {
                Destination::resolve(id.as_str(), self.gadgets.read(cx).gadgets())
            }
            fixed => fixed.clone(),
        }
    }

    pub fn select(&mut self, destination: Destination, cx: &mut Context<Self>) {
        if self.destination != destination {
            self.destination = destination;
            // A new page starts at its top.
            self.scroll.set_offset(point(px(0.), px(0.)));
        }
        cx.notify();
    }

    /// An install request arrived while none was waiting: the Gadgets page
    /// shows it. The install queue's model calls this when its queue goes
    /// from empty to non-empty.
    pub fn show_install_queue(&mut self, cx: &mut Context<Self>) {
        self.select(Destination::Gadgets, cx);
    }

    /// The failed-start card of the gadget whose page is shown, if it
    /// failed to start.
    fn start_failure(&self, destination: &Destination, cx: &mut Context<Self>) -> Option<Banner> {
        let Destination::Gadget(id) = destination else {
            return None;
        };
        let model = self.gadgets.read(cx);
        let name = model
            .gadgets()
            .iter()
            .find(|gadget| gadget.id == *id)
            .map_or_else(|| id.to_string(), |gadget| gadget.name.clone());
        let Some(reason) = model.enable_failure(id).map(str::to_owned) else {
            // A gadget that runs says what it reported as wrong. A crashed
            // gadget is off; its page says why until it is turned on
            // again.
            if model.is_enabled(id, cx) {
                return model.problem(id).map(|text| {
                    Banner::new("problem", BannerKind::Error, problem_banner_text(text))
                });
            }
            model.crash(id)?;
            return Some(Banner::new(
                "crash",
                BannerKind::Error,
                crash_banner_text(&name),
            ));
        };
        if model.is_retrying(id) {
            return Some(Banner::new(
                "start-failure",
                BannerKind::Notice,
                format!("Retrying {name}..."),
            ));
        }
        let banner = Banner::new(
            "start-failure",
            BannerKind::Error,
            format!("{name} failed to start: {reason}"),
        );
        let loaded = model.gadgets().iter().any(|gadget| gadget.id == *id);
        let change = crate::install::try_model(cx)
            .and_then(|installs| installs.read(cx).pending().get(id).cloned());
        if pages::gadgets::switch_disabled(loaded, change.as_ref()) {
            // A gadget that cannot be switched has no start to retry.
            return Some(banner);
        }
        let gadgets = self.gadgets.clone();
        let id = id.clone();
        Some(banner.action("Retry", move |_, cx| {
            gadgets.update(cx, |model, cx| model.retry_enable(&id, cx));
        }))
    }

    /// What the bar for a settings file that cannot be written says.
    fn save_bar(&self) -> Option<SaveBar> {
        let error = self.save.failure.as_ref()?;
        if self.save.retrying {
            return Some(SaveBar {
                id: "save-retrying".into(),
                kind: BannerKind::Notice,
                message: RETRYING_SAVE.into(),
                retry: false,
                announcement: None,
            });
        }
        Some(SaveBar {
            id: "save-failure".into(),
            kind: BannerKind::Error,
            message: error.to_string().into(),
            retry: true,
            // A failed Retry brings back the same message. A new
            // announcement makes it a new alert node, which assistive
            // technology announces.
            announcement: Some(self.save.alerts),
        })
    }

    /// The bar for a settings file that cannot be written. It sits above
    /// the scrolling page so it stays in view on a long page.
    fn save_failure_banner(&self) -> Option<Banner> {
        let bar = self.save_bar()?;
        let mut banner = Banner::new(bar.id, bar.kind, bar.message).selector("save-failure");
        if let Some(count) = bar.announcement {
            banner = banner.announcement(count);
        }
        if !bar.retry {
            return Some(banner);
        }
        let settings = self.settings.clone();
        Some(banner.action("Retry", move |_, cx| {
            settings.update(cx, |settings, cx| settings.retry_save(cx));
        }))
    }

    /// The handler of every action of the window, on its root.
    pub(crate) fn on_actions<E: InteractiveElement>(element: E, cx: &mut Context<Self>) -> E {
        element.focus_cycling(cx)
    }
}

impl Focusable for Settings {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        let corners = Chrome::of(window, cx).corner_radii();
        let destination = self.destination(cx);
        let listed = self.gadgets.read(cx).gadgets().to_vec();
        let sidebar = navigation::sidebar(
            &destination,
            &listed,
            &self.gadgets,
            window.scale_factor(),
            cx,
        )
        .window_corners(corners);
        let failure = self.start_failure(&destination, cx);
        let save_failure = self.save_failure_banner();
        let page = routes::page(&destination, window, cx);
        let (top, right, bottom, left) = PAGE_PADDING;
        // The banner takes the first line's place below the title bar, so
        // the page starts a gap below it.
        let page_top = if save_failure.is_some() {
            PAGE_GAP
        } else {
            top
        };

        // The page scrolls under the title bar, so its bar starts below
        // it, and stops above the window's rounded corners. With the save
        // banner above, the scroll area already starts below the title
        // bar.
        let track_top = if save_failure.is_some() {
            0.0
        } else {
            WindowChrome::TITLE_HEIGHT
        };

        // The title bar's strip of the page column stays empty: an opaque
        // strip covers the page that scrolls under it, so the drawn window
        // buttons never sit on the page's text.
        let title_bar_cover = div()
            .debug_selector(|| "settings-title-bar-cover".into())
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(px(WindowChrome::TITLE_HEIGHT))
            .bg(palette.surface)
            .rounded_tr(corners.top_right)
            .occlude();

        // A review that waits for the person takes the window over. The
        // sidebar and the page are then out of reach of a screen reader,
        // not just of the keyboard.
        let review = install::review_modal(cx);
        let content = BehindModal::new("settings-behind-review", review.is_some())
            .size_full()
            .flex()
            .flex_row()
            .child(sidebar)
            .child(
                div()
                    .debug_selector(|| "settings-content".into())
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .children(save_failure.map(|banner| {
                        div()
                            .debug_selector(|| "save-failure".into())
                            .flex_none()
                            .pt(px(top))
                            .pr(px(right))
                            .pl(px(left))
                            .child(banner)
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .debug_selector(|| "settings-page-scroll".into())
                            .child(
                                ScrollView::new("settings-page")
                                    .aria_label("Settings page")
                                    .track(&self.scroll)
                                    .inset_track(track_top, WindowChrome::CORNER_RADIUS)
                                    .size_full()
                                    .child(
                                        v_flex()
                                            .gap(px(PAGE_GAP))
                                            .pt(px(page_top))
                                            .pr(px(right))
                                            .pb(px(bottom))
                                            .pl(px(left))
                                            .children(failure.map(|banner| {
                                                div()
                                                    .debug_selector(|| "gadget-banner".into())
                                                    .child(banner)
                                            }))
                                            .child(page),
                                    ),
                            ),
                    )
                    .child(title_bar_cover),
            );
        let root = theme::window_root(cx)
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .child(
                window_chrome(WindowId::Settings)
                    .child(content)
                    // Next to the content, as the modal's scrim covers
                    // the parent it is placed in.
                    .children(review),
            );
        Self::on_actions(root, cx)
    }
}

/// The models the window reads, from the app's state. Panics before the
/// models exist, when no window can be open.
fn gadgets_model(cx: &App) -> Entity<GadgetsModel> {
    app_state::models(cx).gadgets
}
