// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The welcome window: four pages that set up the shortcut, launch at
//! login and automatic update checks, and end with the user pressing the
//! shortcut.
//!
//! Where the app registers no global shortcut (`Features`), the shortcut
//! page explains the desktop's shortcut in place of the recorder and the
//! last page asks for that one. Without a login item the third page
//! holds only the update switch.
//!
//! Every page is prefilled, so going forward through all of them is a
//! valid way through. The forward button sits centred below the content
//! and names the next page, a back arrow sits top left from the second
//! page on, and every page fades in. The window cannot be closed before
//! it finished (see [`crate::welcome`]).

use std::rc::Rc;
use std::sync::Arc;
use torchsnap_ui::flex::v_flex;
use torchsnap_ui::text::label::{Label, ScaleStyled};
use torchsnap_ui_kit::components::ButtonKind;
use torchsnap_ui_kit::tokens::Scale;
use torchsnap_ui_kit::tokens::{Color, TextSize};

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, AppContext as _, Context, ElementId, Entity,
    FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    RenderImage, Stateful, Styled, Subscription, Window, div, prelude::FluentBuilder as _, px,
};
use torchsnap_base::settings::keys::UpdatesAutomaticChecks;
use torchsnap_gadget_services::host_api::shortcuts::ShortcutProblem;
use torchsnap_platform::{Features, MainThreadPlatform};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::a11y_text;
use torchsnap_ui::actions::{FocusCycling as _, focus_keys, keep_focus};
use torchsnap_ui::assets::HeroIconAssets;
use torchsnap_ui::controls::{Button, ShortcutKeys};
use torchsnap_ui::icon::Icon;
use torchsnap_ui::key_table::KeyTable;
use torchsnap_ui::keys::{caps_of_accelerator, spoken_of_accelerator};
use torchsnap_ui::layout::section::Section;
use torchsnap_ui::layout::{SwitchRow, selectable};
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme::{self, Metrics, Theme};

use self::model::{Page, WelcomeModel};
use self::pages::{PAGE_FADE_DURATION, fade_step};
use crate::app_state::{self, AppState};
use crate::models::settings::SettingsModel;
use crate::models::shortcuts::ShortcutsModel;
use crate::shared::launcher_parts::mascot;
use crate::shared::shortcut_section::{
    DESKTOP_SHORTCUT, ShortcutSection, ShortcutSpec, problem_sentence,
};
use crate::shell::chrome::window_chrome;
use crate::shell::key_source::PlatformKeySource;
use crate::shell::registry;
use crate::shell::spec::WindowId;
use crate::shortcuts;

pub mod model;
mod pages;
mod preview;
mod window;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod screenshots;

/// The key context of the window root.
pub const CONTEXT: &str = "Welcome";

/// The window's size and the smallest it can be resized to.
pub const WINDOW_SIZE: (f32, f32) = (640.0, 520.0);
pub const MINIMUM_SIZE: (f32, f32) = (560.0, 480.0);

/// The settings key of the launcher shortcut.
const SHORTCUT_KEY: &str = "global_shortcut";

/// The space around the page, below the title strip.
const PAGE_PADDING: (f32, f32, f32, f32) = (12.0, 40.0, 16.0, 40.0);

/// The size of Snappy on the last page.
const DONE_MASCOT_SIZE: f32 = 96.0;

/// Tab and Shift+Tab.
pub fn keys() -> KeyTable {
    focus_keys(CONTEXT)
}

/// Makes the window known to the registry.
pub fn init(cx: &mut App) {
    registry::register::<Welcome>(cx);
}

pub struct Welcome {
    model: Entity<WelcomeModel>,
    settings: Entity<SettingsModel>,
    /// What the platform offers, which decides the pages' rows and words.
    features: Features,
    /// The recorder, `None` where the app registers no global shortcut.
    shortcut: Option<Entity<ShortcutSection>>,
    shortcuts: Entity<ShortcutsModel>,
    focus: FocusHandle,
    /// The forward button, which holds focus so Return advances.
    forward_focus: FocusHandle,
    /// The heading of the last page, which has no forward button.
    heading_focus: FocusHandle,
    /// The last page's column. Focus lands on it, and not on the window,
    /// when the focused button of the page goes away.
    done_focus: FocusHandle,
    shown_page: Page,
    /// Snappy at the size of the last page, `None` when the export is
    /// missing or does not decode.
    mascot: Option<Arc<RenderImage>>,
    _subscriptions: Vec<Subscription>,
}

impl Welcome {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = app_state::models(cx).settings;
        let stored_checks = settings.read(cx).get::<UpdatesAutomaticChecks>();
        let platform = &cx.global::<AppState>().platform;
        let features = platform.features;
        let login_item = features.login_item.then(|| platform.login_item.clone());
        let state = crate::welcome::state(cx);
        let model = cx.new(|cx| WelcomeModel::new(state, login_item, stored_checks, cx));

        let shortcuts_model = shortcuts::model(cx);
        let shortcut = features.global_shortcut.then(|| {
            let keys =
                MainThreadPlatform::current().unwrap_or_else(MainThreadPlatform::unsupported);
            let shortcuts_port = shortcuts_model.read(cx).port();
            let key_source = Rc::new(PlatformKeySource::new(
                keys.key_capture,
                keys.hotkeys,
                shortcuts_port,
            ));
            let spec = ShortcutSpec {
                id: "welcome-shortcut".into(),
                label: "Global Shortcut".into(),
                show_label: true,
                settings_key: SHORTCUT_KEY.to_owned(),
            };
            let section = settings.clone();
            let section_shortcuts = shortcuts_model.clone();
            cx.new(|cx| {
                ShortcutSection::new(spec, key_source, section, section_shortcuts, window, cx)
            })
        });

        // Without a focused element Tab and the keymap have no window to
        // reach.
        let focus = cx.focus_handle();
        let forward_focus = cx.focus_handle();
        let heading_focus = cx.focus_handle();
        let done_focus = cx.focus_handle();
        window.focus(&forward_focus, cx);

        let subscriptions = vec![
            // The way back on the last page appears and goes with the
            // shortcut's problem. When the element that has focus goes,
            // focus returns to the window so that its keys keep working.
            keep_focus(&focus, window, cx),
            cx.observe_in(&model, window, |this, model, window, cx| {
                let page = model.read(cx).page();
                if page != this.shown_page {
                    this.shown_page = page;
                    let choose_another =
                        model.update(cx, |model, _| model.take_change_shortcut_request());
                    let section = this.shortcut.clone();
                    let focused_change = choose_another
                        && page == Page::Shortcut
                        && section.is_some_and(|section| {
                            section.update(cx, |section, cx| section.focus_change(window, cx))
                        });
                    if !focused_change {
                        this.focus_page_start(window, cx);
                    }
                }
                cx.notify();
            }),
            // The last page shows the shortcut as stored and whether it
            // works.
            cx.observe(&settings, |_, _, cx| cx.notify()),
            cx.observe(&shortcuts_model, |_, _, cx| cx.notify()),
        ];

        let shown_page = model.read(cx).page();

        let mascot = load_mascot(DONE_MASCOT_SIZE, window, cx);
        Self {
            model,
            settings,
            features,
            shortcut,
            shortcuts: shortcuts_model,
            focus,
            forward_focus,
            heading_focus,
            done_focus,
            shown_page,
            mascot,
            _subscriptions: subscriptions,
        }
    }

    /// The stored launcher shortcut, empty while none is stored.
    fn shortcut(&self, cx: &App) -> String {
        self.settings
            .read(cx)
            .get_raw(SHORTCUT_KEY)
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned()
    }

    /// The launcher shortcut as key caps, empty while none is stored.
    fn shortcut_caps(&self, cx: &App) -> Vec<String> {
        caps_of_accelerator(&self.shortcut(cx))
    }

    /// Why the launcher shortcut does not work, as the sentence the
    /// shortcut page shows for it. A missing shortcut counts as a problem.
    /// The desktop's shortcut, where the app registers none, is out of the
    /// app's sight and counts as working.
    fn launcher_problem(&self, cx: &App) -> Option<String> {
        if !self.features.global_shortcut {
            return None;
        }
        match self.shortcuts.read(cx).problem(SHORTCUT_KEY) {
            Some(problem) => Some(problem_sentence(problem)),
            None if self.shortcut_caps(cx).is_empty() => {
                Some(problem_sentence(&ShortcutProblem::Missing))
            }
            None => None,
        }
    }

    /// The heading of `page`: the last page says "Almost set" while the
    /// launcher shortcut does not work. The page, its announcement and the
    /// snapshot all take their heading from here.
    fn heading_text(&self, page: Page, cx: &App) -> &'static str {
        page.heading_for(self.launcher_problem(cx).is_none(), self.features)
    }

    /// Moves focus to where a page starts: the forward button, so Return
    /// goes to the next page. The last page has none, and its heading
    /// takes focus instead of a button, so that a second Return cannot
    /// open the launcher and finish the welcome before the shortcut was
    /// tried.
    fn focus_page_start(&self, window: &mut Window, cx: &mut App) {
        let handle = if self.shown_page.forward_label(self.features).is_some() {
            &self.forward_focus
        } else {
            &self.heading_focus
        };
        window.focus(handle, cx);
    }
}

/// Snappy, the plain one, at `size` points on this window's display.
fn load_mascot(size: f32, window: &Window, cx: &App) -> Option<Arc<RenderImage>> {
    let store = mascot::open_store(cx.global::<AppState>().platform.resources.as_ref())?;
    let file_size = mascot::file_size_for(size, window.scale_factor());
    let name = mascot::image_name(crate::mascot::pools::ORIGINAL_MASCOT, file_size);
    match mascot::decode(&store, &name, false) {
        Ok(image) => Some(image),
        Err(error) => {
            log::warn!("the welcome shows no mascot: {error:#}");
            None
        }
    }
}

impl Focusable for Welcome {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

// =========================================================
// Rendering
// =========================================================

impl Render for Welcome {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.model.read(cx).page();
        let (top, right, bottom, left) = PAGE_PADDING;

        let content = div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .pt(px(top))
            .pr(px(right))
            .pb(px(bottom))
            .pl(px(left))
            .children((page != Page::Welcome).then(|| self.back_button()))
            .child(self.page_area(page, cx))
            .child(dots(page, cx))
            .child(page_status(
                page,
                self.launcher_problem(cx).is_none(),
                self.features,
            ));

        let root = theme::window_root(cx)
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .child(
                window_chrome(WindowId::Welcome)
                    .title(Page::Welcome.heading())
                    .closable(crate::welcome::state(cx).may_close())
                    .child(content),
            );
        root.focus_cycling(cx)
    }
}

impl Welcome {
    fn back_button(&self) -> impl IntoElement {
        let model = self.model.clone();
        let chevron = Icon::hero(&HeroIconAssets::new(), "chevron-left");
        div()
            .debug_selector(|| "welcome-back".into())
            .absolute()
            .top(px(8.))
            .left(px(16.))
            .child(
                Button::icon("welcome-back-button", chevron, "Back").on_click(move |_, cx| {
                    model.update(cx, |model, cx| model.back(cx));
                }),
            )
    }

    /// The page, centred, with its forward button below it. It fades in
    /// each time the page changes, unless the system asks for less
    /// motion.
    fn page_area(&self, page: Page, cx: &App) -> impl IntoElement {
        let body = match page {
            Page::Welcome => self.welcome_page(cx).into_any_element(),
            Page::Shortcut => self.shortcut_page(cx).into_any_element(),
            Page::Choices => self.choices_page(cx).into_any_element(),
            Page::Done => self.done_page(cx).into_any_element(),
        };
        let forward = page.forward_label(self.features).map(|label| {
            let model = self.model.clone();
            let focus = self.forward_focus.clone();
            div()
                .debug_selector(|| "welcome-forward".into())
                .mt(px(24.))
                .child(
                    Button::new("welcome-forward-button", label)
                        .track_focus(&focus)
                        .kind(ButtonKind::Filled(Scale::Accent))
                        .on_click(move |_, cx| {
                            model.update(cx, |model, cx| model.forward(cx));
                        }),
                )
        });

        let area = div()
            .id(ElementId::from(("welcome-page", page.number())))
            .debug_selector(|| "welcome-page".into())
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .text_center()
            .child(body)
            .children(forward);

        if Theme::of(cx).reduce_motion {
            return area.into_any_element();
        }
        area.with_animation(
            ElementId::from(("welcome-fade", page.number())),
            Animation::new(PAGE_FADE_DURATION),
            |area, progress| {
                let (opacity, offset) = fade_step(progress);
                area.opacity(opacity).top(px(offset))
            },
        )
        .into_any_element()
    }

    fn welcome_page(&self, cx: &App) -> impl IntoElement {
        v_flex()
            .items_center()
            .child(preview::launcher_preview(self.mascot.clone(), cx))
            .child(
                heading(
                    Page::Welcome,
                    Page::Welcome.heading(),
                    &torchsnap_ui::theme::metrics(cx),
                )
                .mt(px(20.)),
            )
            .child(
                prose("intro", pages::INTRO, TextSize::Base, Color::TextSecondary)
                    .mt(px(8.))
                    .max_w(px(448.)),
            )
    }

    fn shortcut_page(&self, cx: &App) -> impl IntoElement {
        v_flex()
            .items_center()
            .w_full()
            .max_w(px(512.))
            .child(heading(
                Page::Shortcut,
                Page::Shortcut.heading(),
                &torchsnap_ui::theme::metrics(cx),
            ))
            .child(self.shortcut_intro())
            .children(self.shortcut.clone().map(|section| {
                div()
                    .debug_selector(|| "welcome-shortcut-section".into())
                    .w_full()
                    .text_left()
                    .child(section)
            }))
    }

    /// The text under the shortcut page's heading: how to use the
    /// recorder below it, or without one how to set up the desktop's
    /// shortcut.
    fn shortcut_intro(&self) -> AnyElement {
        let text = match self.shortcut {
            Some(_) => pages::SHORTCUT_INTRO,
            None => DESKTOP_SHORTCUT,
        };
        let intro = prose("shortcut-intro", text, TextSize::Base, Color::TextSecondary)
            .mt(px(8.))
            .mb(px(16.));
        match self.shortcut {
            Some(_) => intro.into_any_element(),
            None => selectable("welcome-desktop-shortcut", intro).into_any_element(),
        }
    }

    fn choices_page(&self, cx: &App) -> impl IntoElement {
        let model = self.model.read(cx);
        let (login, checks) = (model.launch_at_login(cx), model.automatic_checks());
        let login_error = model.login_error(cx);
        let has_login_item = model.has_login_item();
        let login_model = self.model.clone();
        let checks_model = self.model.clone();

        let login_row = has_login_item.then(|| {
            SwitchRow::new(
                "welcome-login-row",
                "welcome-login-switch",
                pages::LOGIN_LABEL,
                login == Some(true),
            )
            .description(pages::LOGIN_DESCRIPTION)
            .selector("welcome-login-switch")
            .disabled(login.is_none())
            .on_change(move |enabled, _, cx| {
                login_model.update(cx, |model, cx| model.set_launch_at_login(enabled, cx));
            })
        });
        let checks_row = SwitchRow::new(
            "welcome-checks-row",
            "welcome-checks-switch",
            pages::CHECKS_LABEL,
            checks,
        )
        .description(pages::CHECKS_DESCRIPTION)
        .selector("welcome-checks-switch")
        .on_change(move |enabled, _, cx| {
            checks_model.update(cx, |model, cx| model.set_automatic_checks(enabled, cx));
        });

        v_flex()
            .items_center()
            .w_full()
            .max_w(px(512.))
            .child(heading(
                Page::Choices,
                self.heading_text(Page::Choices, cx),
                &torchsnap_ui::theme::metrics(cx),
            ))
            .child(
                div().mt(px(16.)).w_full().text_left().child(
                    Section::new("welcome-choices")
                        .children(login_row)
                        .children(login_error.map(|error| login_error_row(error, cx)))
                        .child(checks_row),
                ),
            )
            .child(
                prose(
                    "choices-note",
                    if has_login_item {
                        pages::CHOICES_NOTE
                    } else {
                        pages::CHOICES_NOTE_UPDATES_ONLY
                    },
                    TextSize::Sm,
                    Color::TextMuted,
                )
                .mt(px(12.)),
            )
    }

    fn done_page(&self, cx: &App) -> impl IntoElement {
        let mascot = self.mascot.clone().map(|image| {
            gpui::img(gpui::ImageSource::Render(image))
                .size(px(DONE_MASCOT_SIZE))
                .flex_none()
        });
        let instruction = match self.launcher_problem(cx) {
            None if !self.features.global_shortcut => desktop_instruction().into_any_element(),
            None => self.press_instruction(cx).into_any_element(),
            Some(problem) => self.shortcut_problem(problem, cx).into_any_element(),
        };
        div()
            .track_focus(&self.done_focus)
            .flex()
            .flex_col()
            .items_center()
            .children(mascot.map(|image| {
                div()
                    .debug_selector(|| "welcome-mascot".into())
                    .child(image)
            }))
            .child(
                heading(
                    Page::Done,
                    self.heading_text(Page::Done, cx),
                    &torchsnap_ui::theme::metrics(cx),
                )
                .track_focus(&self.heading_focus)
                .mt(px(8.)),
            )
            .child(instruction)
            .child(
                div()
                    .debug_selector(|| "welcome-open-launcher".into())
                    .mt(px(20.))
                    .child(
                        Button::new("welcome-open-launcher-button", pages::OPEN_LAUNCHER)
                            .small()
                            .on_click(|_, cx| {
                                // The click runs inside the window that
                                // finishing closes.
                                cx.defer(|cx| {
                                    crate::welcome::finish_from_link(cx);
                                });
                            }),
                    ),
            )
    }

    /// `"Press <keys> now to open the launcher."`, for a shortcut that works.
    fn press_instruction(&self, cx: &App) -> impl IntoElement {
        v_flex()
            .items_center()
            .child(
                prose(
                    "done-before-keys",
                    pages::DONE_BEFORE_KEYS,
                    TextSize::Base,
                    Color::TextSecondary,
                )
                .mt(px(12.)),
            )
            .child(
                div()
                    .debug_selector(|| "welcome-keys".into())
                    .mt(px(8.))
                    .child(ShortcutKeys::new(self.shortcut_caps(cx)).spoken(
                        "welcome-keys-spoken",
                        spoken_of_accelerator(&self.shortcut(cx)),
                    )),
            )
            .child(
                prose(
                    "done-after-keys",
                    pages::DONE_AFTER_KEYS,
                    TextSize::Base,
                    Color::TextSecondary,
                )
                .mt(px(16.)),
            )
    }

    /// Why the launcher shortcut does not work, with the way back to the
    /// shortcut page, in place of the instruction to press it.
    fn shortcut_problem(&self, problem: String, cx: &App) -> impl IntoElement {
        let model = self.model.clone();
        v_flex()
            .items_center()
            .child(
                a11y_text::alert("welcome-done-problem", problem)
                    .debug_selector(|| "welcome-done-problem".into())
                    .mt(px(12.))
                    .max_w(px(448.))
                    .text_scale_size(TextSize::Base, &torchsnap_ui::theme::metrics(cx))
                    .text_color(theme::palette(cx).danger_text),
            )
            .child(
                div()
                    .debug_selector(|| "welcome-go-back-to-shortcut".into())
                    .mt(px(16.))
                    .child(
                        Button::new("welcome-go-back-button", pages::GO_BACK_TO_SHORTCUT)
                            .kind(ButtonKind::Filled(Scale::Accent))
                            .on_click(move |_, cx| {
                                model.update(cx, |model, cx| model.back_to_shortcut(cx));
                            }),
                    ),
            )
    }
}

/// The last page's instruction where the desktop's shortcut opens the
/// launcher: the app knows neither its keys nor whether it works.
fn desktop_instruction() -> impl IntoElement {
    selectable(
        "welcome-desktop-instruction",
        prose(
            "done-desktop-shortcut",
            pages::DONE_DESKTOP_SHORTCUT,
            TextSize::Base,
            Color::TextSecondary,
        )
        .mt(Metrics::space(3.0)),
    )
}

/// The page's heading. Only one page is in the tree at a time, so the
/// page number alone keeps the id unique.
fn heading(page: Page, text: &'static str, metrics: &Metrics) -> Stateful<gpui::Div> {
    a11y_text::heading(("welcome-heading", page.number()), 1, text)
        .text_scale_size(TextSize::TwoXl, metrics)
        .font_weight(FontWeight::SEMIBOLD)
}

/// A paragraph of a welcome page. `part` names its text node within the
/// welcome window.
fn prose(part: &'static str, string: &'static str, size: TextSize, color: Color) -> Label {
    Label::part(&ElementId::from("welcome"), part, string)
        .size(size)
        .color(color)
}

/// The refusal as an alert, named by its text.
fn login_error_alert(error: String) -> Stateful<gpui::Div> {
    a11y_text::alert("welcome-login-error", error)
}

/// The reason macOS refused to change launch at login, as an alert named
/// by its text, in the error colour. It stands as a row of the choices
/// card, below the switch it belongs to.
fn login_error_row(error: String, cx: &App) -> impl IntoElement {
    login_error_alert(error)
        .debug_selector(|| "welcome-login-error".into())
        .text_scale(TextSize::Sm, &torchsnap_ui::theme::metrics(cx))
        .text_color(theme::palette(cx).danger_text)
}

/// The page indicator: one dot per page, the current one in the accent
/// colour.
fn dots(page: Page, cx: &App) -> impl IntoElement {
    let palette = theme::palette(cx);
    div()
        .id("welcome-dots")
        .debug_selector(|| "welcome-dots".into())
        .mt(px(16.))
        .flex()
        .justify_center()
        .gap(px(6.))
        .children((1..=Page::COUNT).map(move |number| {
            let colour = if number == page.number() {
                palette.accent
            } else {
                torchsnap_ui::primitive::style::tint(palette.text_muted, 0.3)
            };
            div().size(px(6.)).rounded_full().bg(colour)
        }))
        .map(|dots| {
            Accessible::labelled(
                Role::Group,
                format!("Page {} of {}", page.number(), Page::COUNT),
            )
            .apply(dots)
        })
}

/// A node without size that says which page is showing. It is new with
/// every page, so a reader announces it as a change. GPUI 0.3.0 has no
/// live region, so `Role::Status` is the closest announcement.
fn page_status(page: Page, shortcut_works: bool, features: Features) -> impl IntoElement {
    Accessible::labelled(
        Role::Status,
        pages::announcement(page, shortcut_works, features),
    )
    .apply(
        div()
            .id(ElementId::from(("welcome-page-status", page.number())))
            .size(px(0.))
            .overflow_hidden(),
    )
}
