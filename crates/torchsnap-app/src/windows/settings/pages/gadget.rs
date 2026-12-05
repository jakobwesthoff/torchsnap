// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One gadget's page: its name, the enable switch, then the page the
//! gadget declares (architecture section 8.5).
//!
//! The card that says a gadget failed to start belongs to the window
//! shell, which draws it above every gadget page, so this page does not
//! draw one. A gadget that declares no page ends after the switch.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, ElementId, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, Styled as _, Window, div, px,
};
use serde_json::json;
use torchsnap_core::gadgets::PrefixClaim;
use torchsnap_core::settings::page::Item;
use torchsnap_platform::MainThreadPlatform;
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::shortcut_recorder::KeySource;
use torchsnap_ui::controls::switch::Switch;
use torchsnap_ui::layout::row::Row;
use torchsnap_ui::layout::section::Section;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;

use crate::app_state;
use crate::install;
use crate::models::gadgets::{GadgetsModel, prefix_conflict_text};
use crate::shared::shortcut_section::{ShortcutSection, ShortcutSpec};
use crate::shell::key_source::PlatformKeySource;
use crate::shortcuts;
use crate::windows::settings::Settings;
use crate::windows::settings::page_view::{PageSource, PageView, ShortcutRenderer};
use crate::windows::settings::pages::gadgets;
use crate::windows::settings::routes::heading;
use crate::windows::settings::sources::gadget::GadgetSource;

/// The page of the gadget `id`.
pub fn render(id: &str, window: &mut Window, cx: &mut Context<Settings>) -> AnyElement {
    let models = app_state::models(cx);
    let (name, description, declared) = {
        let gadgets = models.gadgets.read(cx);
        match gadgets.gadgets().iter().find(|gadget| gadget.id == id) {
            Some(gadget) => (
                gadget.name.clone(),
                gadget.description.clone(),
                gadget.settings_page.clone(),
            ),
            None => (id.to_owned(), String::new(), None),
        }
    };
    let enabled = models.gadgets.read(cx).is_enabled(id, cx);
    let loaded = models
        .gadgets
        .read(cx)
        .gadgets()
        .iter()
        .any(|gadget| gadget.id == id);
    let change =
        install::try_model(cx).and_then(|installs| installs.read(cx).pending().get(id).cloned());
    let switch_disabled = gadgets::switch_disabled(loaded, change.as_ref());

    let palette = theme::palette(cx);
    let heading = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(heading(
            SharedString::from(format!("page-title-{id}")),
            name.clone(),
            cx,
        ))
        .child(
            div()
                .text_size(px(13.))
                .text_color(palette.text_secondary)
                .child(a11y_text::text(
                    &ElementId::from(SharedString::from(format!("gadget-page-{id}"))),
                    "description",
                    description,
                )),
        );

    let enabled_key = format!("enabled.{id}");
    let settings = models.settings.clone();
    let switch = div()
        .debug_selector(|| "gadget-enabled-switch".into())
        .child(
            Switch::new(
                SharedString::from(format!("gadget-enabled-{id}")),
                enabled,
                format!("Enable {name}"),
            )
            .disabled(switch_disabled)
            .on_change(move |value, _, cx| {
                settings.update(cx, |settings, cx| {
                    settings.set_raw(&enabled_key, json!(*value), cx);
                });
            }),
        );
    let enable_section = Section::new(SharedString::from(format!("gadget-enable-{id}")))
        .child(Row::new("gadget-enable-row", "Enabled").control(switch));

    let mut column = div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(heading)
        .child(enable_section);
    for prefixes in prefix_sections(id, &models.gadgets, cx) {
        column = column.child(prefixes);
    }
    if let Some(page) = declared {
        let key = SharedString::from(format!("gadget-page-{id}"));
        let gadget = id.to_owned();
        let view = window.use_keyed_state(key, cx, move |window, cx| {
            let source: Rc<dyn PageSource> = Rc::new(GadgetSource::new(
                gadget.clone(),
                models.settings.clone(),
                models.gadgets.clone(),
            ));
            PageView::new(gadget.clone(), page, source, window, cx)
                .with_shortcut_renderer(shortcut_renderer(gadget, cx))
        });
        column = column.child(view);
    }
    column.into_any_element()
}

// =========================================================
// Prefixes
// =========================================================

/// The prefixes the running gadget answers to, one row each: the search
/// prefixes in one section, the prefixes that open a view in another. A
/// prefix another gadget owns is listed too, with the owner's name, so
/// the user sees why typing it does not reach this gadget.
fn prefix_sections(id: &str, gadgets: &Entity<GadgetsModel>, cx: &App) -> Vec<AnyElement> {
    let model = gadgets.read(cx);
    let owner_name = |owner: &str| {
        model
            .gadgets()
            .iter()
            .find(|gadget| gadget.id == owner)
            .map_or_else(|| owner.to_owned(), |gadget| gadget.name.clone())
    };
    let (views, searches): (Vec<_>, Vec<_>) = model
        .prefixes(id)
        .into_iter()
        .partition(|claim| claim.view.is_some());
    let mut sections = Vec::new();
    if !searches.is_empty() {
        let rows = searches.iter().map(|claim| {
            let owner = claim.lost_to.as_deref().map(owner_name);
            let description = owner.as_deref().map(prefix_conflict_text);
            prefix_row(
                id,
                "gadget-prefix",
                &claim.prefix,
                description,
                owner.is_some(),
            )
        });
        sections.push(prefix_section(
            id,
            "gadget-prefixes",
            "Search prefixes",
            rows,
        ));
    }
    if !views.is_empty() {
        let rows = views.iter().map(|claim| {
            let owner = claim.lost_to.as_deref().map(owner_name);
            let description = view_prefix_text(shown_view_name(claim), owner.as_deref());
            prefix_row(
                id,
                "gadget-view-prefix",
                &claim.prefix,
                Some(description),
                owner.is_some(),
            )
        });
        sections.push(prefix_section(
            id,
            "gadget-view-prefixes",
            "View prefixes",
            rows,
        ));
    }
    sections
}

/// The name a view prefix's row gives the view it opens: what people call
/// it, else its name.
pub(crate) fn shown_view_name(claim: &PrefixClaim) -> &str {
    claim
        .view_title
        .as_deref()
        .filter(|title| !torchsnap_gadget_ui::ui::is_blank(title))
        .or(claim.view.as_deref())
        .unwrap_or_default()
}

/// What a view prefix's row says under the prefix: the view it opens, and
/// the gadget that owns it instead when this one lost it.
pub(crate) fn view_prefix_text(view: &str, owner: Option<&str>) -> String {
    let opens = format!("Opens the {view} view");
    match owner {
        Some(owner) => format!("{opens}. {}", prefix_conflict_text(owner)),
        None => opens,
    }
}

fn prefix_section(
    id: &str,
    kind: &str,
    title: &'static str,
    rows: impl Iterator<Item = AnyElement>,
) -> AnyElement {
    let selector = format!("{kind}-{id}");
    let mut section = Section::new(SharedString::from(selector.clone())).title(title);
    for row in rows {
        section = section.child(row);
    }
    div()
        .debug_selector(move || selector.clone())
        .child(section)
        .into_any_element()
}

/// One prefix's row. `kind` names it for the tests: `<kind>-<prefix>`, and
/// `<kind>-conflict-<prefix>` when another gadget owns it.
fn prefix_row(
    id: &str,
    kind: &str,
    prefix: &str,
    description: Option<String>,
    lost: bool,
) -> AnyElement {
    let mut row = Row::new(
        SharedString::from(format!("{kind}-row-{id}-{prefix}")),
        prefix.to_owned(),
    );
    if let Some(description) = description {
        row = row.description(description);
    }
    let listed = format!("{kind}-{prefix}");
    let conflict = format!("{kind}-conflict-{prefix}");
    let entry = div().debug_selector(move || listed.clone());
    if lost {
        entry
            .child(div().debug_selector(move || conflict.clone()).child(row))
            .into_any_element()
    } else {
        entry.child(row).into_any_element()
    }
}

// =========================================================
// Shortcut items
// =========================================================

fn shortcut_spec(gadget: &str, item: &Item) -> Option<ShortcutSpec> {
    let Item::Shortcut { key, label, .. } = item else {
        return None;
    };
    Some(ShortcutSpec {
        id: format!("gadget-shortcut-{gadget}-{key}").into(),
        label: label.clone().into(),
        show_label: false,
        settings_key: format!("gadgets.{gadget}.{key}"),
    })
}

/// The recorder's key source over the main thread's services. It reaches
/// the shortcuts model, which exists once the app has started.
fn key_source(cx: &App) -> Rc<dyn KeySource> {
    let main_thread = MainThreadPlatform::current().unwrap_or_else(MainThreadPlatform::unsupported);
    Rc::new(PlatformKeySource::new(
        main_thread.key_capture,
        main_thread.hotkeys,
        shortcuts::model(cx).read(cx).port(),
    ))
}

/// Draws a `shortcut` item as the shared shortcut section, which records
/// the keys and shows why the host could not register them. The item's
/// row already shows the label, so the section only uses it as the
/// recorder's accessible name.
fn shortcut_renderer(gadget: String, cx: &mut App) -> ShortcutRenderer {
    let models = app_state::models(cx);
    Rc::new(move |item: &Item, window: &mut Window, cx: &mut App| {
        let Item::Shortcut { key, .. } = item else {
            return div().into_any_element();
        };
        let id = SharedString::from(format!("gadget-shortcut-{gadget}-{key}"));
        let spec = shortcut_spec(&gadget, item).expect("matched as a shortcut item above");
        let settings = models.settings.clone();
        let section = window.use_keyed_state(id.clone(), cx, move |window, cx| {
            ShortcutSection::new(
                spec,
                key_source(cx),
                settings,
                shortcuts::model(cx),
                window,
                cx,
            )
        });

        // The recorder is told once per change: telling it on every frame
        // would notify it, and so redraw the window, without end.
        let disabled = !models.gadgets.read(cx).is_enabled(&gadget, cx);
        let applied =
            window.use_keyed_state(SharedString::from(format!("{id}-disabled")), cx, |_, _| {
                false
            });
        if *applied.read(cx) != disabled {
            applied.update(cx, |applied, _| *applied = disabled);
            section.update(cx, |section, cx| section.set_disabled(disabled, cx));
        }
        section.into_any_element()
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext};
    use serde_json::json;
    use torchsnap_core::settings::page::{Item, Section as PageSection, SettingsPage};
    use torchsnap_core::shortcuts::ShortcutProblem;
    use torchsnap_platform::Platform;

    use super::*;
    use crate::app_state::{AppState, Models};
    use crate::models::launcher_session::LauncherSession;
    use crate::ports::gadgets::GadgetDescription;
    use crate::shell::registry;
    use crate::shell::spec::OpenRequest;
    use crate::test_support::gadgets::{FakeGadgets, gadgets_model, native};
    use crate::test_support::settings::{FakeSettings, settings_model};
    use crate::test_support::shortcuts::FakeShortcuts;

    const SHORTCUT_KEY: &str = "gadgets.calculator.shortcut.open";

    /// `calculator` declares a page of one shortcut and one switch,
    /// `bangs` declares none.
    fn app(
        problems: &[(&'static str, ShortcutProblem)],
        cx: &mut TestAppContext,
    ) -> (Arc<FakeSettings>, Arc<FakeGadgets>) {
        let page = SettingsPage {
            sections: vec![PageSection {
                title: None,
                items: vec![
                    Item::Shortcut {
                        key: "shortcut.open".to_owned(),
                        label: "Open".to_owned(),
                        description: None,
                    },
                    Item::Toggle {
                        key: "scientific".to_owned(),
                        label: "Scientific mode".to_owned(),
                        description: None,
                        enabled_when: Vec::new(),
                    },
                ],
            }],
        };
        let declaring = GadgetDescription {
            settings_page: Some(page),
            description: "Evaluates expressions".to_owned(),
            ..native("calculator", "Calculator")
        };
        let fake = FakeGadgets::new(vec![declaring, native("bangs", "Bangs")]);
        let store = FakeSettings::new([]);
        let problems: Vec<_> = problems.to_vec();
        cx.update(|cx| {
            let settings = settings_model(store.clone(), cx);
            let gadgets = gadgets_model(fake.clone(), settings.clone(), cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let mut state = AppState::new(Platform::unsupported());
            state.models = Some(Models {
                settings,
                gadgets,
                launcher_session,
            });
            cx.set_global(state);
            crate::shortcuts::init(FakeShortcuts::new(problems), cx);
            super::super::super::init(cx);
        });
        (store, fake)
    }

    fn open_at(cx: &mut TestAppContext, section: &str) -> VisualTestContext {
        let request = OpenRequest::Settings {
            section: Some(section.to_owned()),
        };
        cx.update(|cx| registry::open(request, cx)).expect("opens");
        let handle = cx
            .update(|cx| registry::window_handle::<Settings>(cx))
            .expect("the window is open");
        let visual = VisualTestContext::from_window(handle.into(), cx);
        visual.run_until_parked();
        visual
    }

    /// Lets the settings model write what it holds to the store.
    fn settle(cx: &mut VisualTestContext) {
        cx.executor()
            .advance_clock(crate::models::settings::QUIET_PERIOD);
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_switch_turns_the_gadget_off_and_on(cx: &mut TestAppContext) {
        let (store, _) = app(&[], cx);
        let mut cx = open_at(cx, "calculator");
        let switch = cx
            .debug_bounds("gadget-enabled-switch")
            .expect("the switch is drawn");
        cx.simulate_click(switch.center(), Modifiers::none());
        settle(&mut cx);
        assert_eq!(store.stored("enabled.calculator"), Some(json!(false)));

        cx.simulate_click(switch.center(), Modifiers::none());
        settle(&mut cx);
        assert_eq!(store.stored("enabled.calculator"), Some(json!(true)));
    }

    #[gpui::test]
    fn the_switch_is_off_limits_while_the_gadget_waits_to_be_removed(cx: &mut TestAppContext) {
        let (store, _) = app(&[], cx);
        cx.update(|cx| {
            let fake = crate::test_support::install::FakeInstall::new(
                Vec::new(),
                vec![(
                    "calculator",
                    crate::test_support::install::pending_gadget(
                        torchsnap_core::gadget_install::pending::PendingKind::Uninstalled,
                    ),
                )],
            );
            crate::install::provide(crate::test_support::install::install_model(fake, cx), cx);
        });
        let mut cx = open_at(cx, "calculator");
        let switch = cx
            .debug_bounds("gadget-enabled-switch")
            .expect("the switch is drawn");
        cx.simulate_click(switch.center(), Modifiers::none());
        settle(&mut cx);
        assert_eq!(store.stored("enabled.calculator"), None);
    }

    #[gpui::test]
    fn a_gadget_without_a_page_has_the_switch_and_nothing_more(cx: &mut TestAppContext) {
        app(&[], cx);
        let mut cx = open_at(cx, "bangs");
        assert!(cx.debug_bounds("gadget-enabled-switch").is_some());
        assert!(cx.debug_bounds("control-0-0").is_none());
    }

    #[gpui::test]
    fn the_declared_page_follows_the_switch(cx: &mut TestAppContext) {
        let (store, _) = app(&[], cx);
        let mut cx = open_at(cx, "calculator");
        // The shortcut is the page's first item, the switch its second.
        let toggle = cx.debug_bounds("control-0-1").expect("the declared switch");
        cx.simulate_click(toggle.center(), Modifiers::none());
        settle(&mut cx);
        assert_eq!(
            store.stored("gadgets.calculator.scientific"),
            Some(json!(true))
        );
    }

    #[gpui::test]
    fn a_shortcut_item_shows_the_problem_of_its_settings_key(cx: &mut TestAppContext) {
        let problem = ShortcutProblem::TakenBy {
            label: "Launcher".to_owned(),
        };
        app(&[(SHORTCUT_KEY, problem)], cx);
        let mut cx = open_at(cx, "calculator");
        assert!(
            cx.debug_bounds("gadget-shortcut-calculator-shortcut.open-problem-slot")
                .is_some(),
            "the sentence under the shortcut"
        );
    }

    #[gpui::test]
    fn a_shortcut_without_a_problem_shows_no_sentence(cx: &mut TestAppContext) {
        app(&[], cx);
        let mut cx = open_at(cx, "calculator");
        assert!(
            cx.debug_bounds("gadget-shortcut-calculator-shortcut.open-problem-slot")
                .is_none()
        );
    }

    #[test]
    fn a_shortcut_item_names_its_recorder_but_draws_no_label() {
        let item = Item::Shortcut {
            key: "shortcut.open".to_owned(),
            label: "Open".to_owned(),
            description: None,
        };
        let spec = shortcut_spec("calculator", &item).expect("a shortcut item");
        assert_eq!(spec.label, "Open");
        assert!(!spec.show_label, "the row already shows the label");
        assert_eq!(spec.settings_key, SHORTCUT_KEY);
    }
}
