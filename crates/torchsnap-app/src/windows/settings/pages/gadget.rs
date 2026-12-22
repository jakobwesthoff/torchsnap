// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One gadget's page: its name, the enable switch, then the page the
//! gadget declares (architecture section 8.5).
//!
//! The card that says a gadget failed to start belongs to the window
//! shell, which draws it above every gadget page, so this page does not
//! draw one. A gadget that declares no page ends after the switch.
//!
//! Where the app registers no global shortcut (`Features`), a `shortcut`
//! item shows the command that triggers it, for a shortcut of the desktop,
//! in place of the recorder.

use std::rc::Rc;
use torchsnap_ui::text::label::ScaleStyled;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    AnyElement, App, Context, ElementId, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, Styled as _, Window, div,
};
use serde_json::json;
use torchsnap_base::settings::page::{Item, SHORTCUT_KEY_PREFIX, SettingsPage as DeclaredPage};
use torchsnap_builtin_gadgets::PrefixClaim;
use torchsnap_gadget_runtime::manifest::GadgetId;
use torchsnap_platform::MainThreadPlatform;
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::copy_button::CopyButton;
use torchsnap_ui::controls::shortcut_recorder::KeySource;
use torchsnap_ui::controls::switch::Switch;
use torchsnap_ui::layout::row::Row;
use torchsnap_ui::layout::section::Section;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;

use crate::app_state::{self, AppState};
use crate::install;
use crate::models::gadgets::{GadgetsModel, prefix_conflict_text};
use crate::shared::shortcut_section::{ShortcutSection, ShortcutSpec, desktop_command};
use crate::shell::key_source::PlatformKeySource;
use crate::shortcuts;
use crate::single_instance;
use crate::windows::settings::Settings;
use crate::windows::settings::page_frame::SettingsPage;
use crate::windows::settings::page_view::{PageSource, PageView, ShortcutRenderer};
use crate::windows::settings::pages::gadgets;
use crate::windows::settings::sources::gadget::GadgetSource;

/// The page of the gadget `id`.
pub fn render(id: &GadgetId, window: &mut Window, cx: &mut Context<Settings>) -> AnyElement {
    let models = app_state::models(cx);
    let (name, description, declared) = {
        let gadgets = models.gadgets.read(cx);
        match gadgets.gadgets().iter().find(|gadget| gadget.id == *id) {
            Some(gadget) => (
                gadget.name.clone(),
                gadget.description.clone(),
                gadget.settings_page.clone(),
            ),
            None => (id.to_string(), String::new(), None),
        }
    };
    let enabled = models.gadgets.read(cx).is_enabled(id, cx);
    let loaded = models
        .gadgets
        .read(cx)
        .gadgets()
        .iter()
        .any(|gadget| gadget.id == *id);
    let change =
        install::try_model(cx).and_then(|installs| installs.read(cx).pending().get(id).cloned());
    let switch_disabled = gadgets::switch_disabled(loaded, change.as_ref());

    let palette = theme::palette(cx);
    let description = div()
        .text_scale_size(TextSize::Md, &torchsnap_ui::theme::metrics(cx))
        .text_color(palette.text_secondary)
        .child(a11y_text::text(
            &ElementId::from(SharedString::from(format!("gadget-page-{id}"))),
            "description",
            description,
        ));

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

    let mut column =
        SettingsPage::new(SharedString::from(format!("page-title-{id}")), name.clone())
            .description(description)
            .child(enable_section);
    for prefixes in prefix_sections(id, &models.gadgets, cx) {
        column = column.child(prefixes);
    }
    let global_shortcut = cx.global::<AppState>().platform.features.global_shortcut;
    let declared = declared.map(|page| {
        if global_shortcut {
            page
        } else {
            with_trigger_commands(id, page)
        }
    });
    if let Some(page) = declared {
        let key = SharedString::from(format!("gadget-page-{id}"));
        let gadget = id.clone();
        let view = window.use_keyed_state(key, cx, move |window, cx| {
            let source: Rc<dyn PageSource> = Rc::new(GadgetSource::new(
                gadget.clone(),
                models.settings.clone(),
                models.gadgets.clone(),
            ));
            let shortcuts = if global_shortcut {
                shortcut_renderer(gadget.clone(), cx)
            } else {
                command_renderer(gadget.clone())
            };
            PageView::new(gadget.to_string(), page, source, window, cx)
                .with_shortcut_renderer(shortcuts)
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
fn prefix_sections(id: &GadgetId, gadgets: &Entity<GadgetsModel>, cx: &App) -> Vec<AnyElement> {
    let model = gadgets.read(cx);
    let owner_name = |owner: &GadgetId| {
        model
            .gadgets()
            .iter()
            .find(|gadget| gadget.id == *owner)
            .map_or_else(|| owner.to_string(), |gadget| gadget.name.clone())
    };
    let (views, searches): (Vec<_>, Vec<_>) = model
        .prefixes(id)
        .into_iter()
        .partition(|claim| claim.view.is_some());
    let mut sections = Vec::new();
    if !searches.is_empty() {
        let rows = searches.iter().map(|claim| {
            let owner = claim.lost_to.as_ref().map(owner_name);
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
            let owner = claim.lost_to.as_ref().map(owner_name);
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
        .filter(|title| !torchsnap_ui_kit::text::is_blank(title))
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
    id: &GadgetId,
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
    id: &GadgetId,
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

/// `page` with the instruction to bind the trigger command below each
/// `shortcut` item, after what the gadget says about it.
fn with_trigger_commands(gadget: &GadgetId, mut page: DeclaredPage) -> DeclaredPage {
    for item in page
        .sections
        .iter_mut()
        .flat_map(|section| &mut section.items)
    {
        if let Item::Shortcut {
            key, description, ..
        } = item
        {
            let instruction = desktop_command(&trigger_command_of(gadget, key));
            *description = Some(match description.take() {
                Some(own) => format!("{own}\n{instruction}"),
                None => instruction,
            });
        }
    }
    page
}

/// The command that triggers the shortcut whose combo is stored under
/// `key`.
fn trigger_command_of(gadget: &GadgetId, key: &str) -> String {
    let shortcut = key.strip_prefix(SHORTCUT_KEY_PREFIX).unwrap_or(key);
    single_instance::trigger_command(gadget.as_str(), shortcut)
}

/// Draws a `shortcut` item as a button that copies its trigger command.
fn command_renderer(gadget: GadgetId) -> ShortcutRenderer {
    Rc::new(move |item: &Item, _: &mut Window, _: &mut App| {
        let Item::Shortcut { key, .. } = item else {
            return div().into_any_element();
        };
        CopyButton::new(
            SharedString::from(format!("gadget-trigger-{gadget}-{key}")),
            trigger_command_of(&gadget, key),
            "Copy command",
            "Copied",
        )
        .into_any_element()
    })
}

fn shortcut_spec(gadget: &GadgetId, item: &Item) -> Option<ShortcutSpec> {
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
fn shortcut_renderer(gadget: GadgetId, cx: &mut App) -> ShortcutRenderer {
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
#[path = "gadget_tests.rs"]
mod tests;
