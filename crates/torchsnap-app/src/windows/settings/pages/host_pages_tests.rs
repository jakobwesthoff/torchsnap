// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{
    AppContext as _, Context, IntoElement, Modifiers, MouseButton, ParentElement as _, Render,
    Styled as _, TestAppContext, VisualTestContext, WindowHandle, div, point, px,
};
use torchsnap_base::settings::page::{CallProblem, PageNamespace};

use super::*;
use crate::models::settings::SettingsModel;
use crate::test_support::maintenance::{MaintenanceStores, maintenance_model};
use crate::test_support::settings::{FakeSettings, settings_model};

// =========================================================
// The pages against the host's key table
// =========================================================

/// The host's keys and call names, as a page of the host may use
/// them.
struct HostNamespace(HashMap<String, Value>);

impl PageNamespace for HostNamespace {
    fn default_value(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    fn is_shortcut_key(&self, _key: &str) -> bool {
        false
    }

    fn check_call(&self, name: &str) -> Result<(), CallProblem> {
        let known = [
            FRECENCY_STATS,
            FRECENCY_CLEAR,
            WEBSITE_METADATA_STATS,
            WEBSITE_METADATA_CLEAR,
        ];
        known
            .contains(&name)
            .then_some(())
            .ok_or_else(|| CallProblem::UnknownHostCall {
                name: name.to_string(),
            })
    }
}

#[test]
fn every_host_page_is_valid_against_the_hosts_keys() {
    let namespace = HostNamespace(defaults());
    for page in [
        HostPage::Appearance,
        HostPage::Frecency,
        HostPage::WebsiteMetadata,
    ] {
        page.page()
            .validate(&namespace)
            .unwrap_or_else(|error| panic!("{page:?}: {error}"));
    }
}

#[test]
fn the_statistics_of_a_host_page_are_set_in_the_statistics_size() {
    use torchsnap_ui_kit::Primitive;
    use torchsnap_ui_kit::components::STATS_TEXT_SIZE;
    let tree = stats_tree(vec![Line {
        label: "Entries".to_owned(),
        value: "12".to_owned(),
    }]);
    let mut sizes = Vec::new();
    tree.walk(&mut |node| {
        if let Primitive::Text(text) = node {
            sizes.push(text.size);
        }
    });
    assert_eq!(sizes, [STATS_TEXT_SIZE; 2], "the label and the value");
}

#[test]
fn the_clear_actions_of_the_maintenance_pages_say_clear_on_their_button() {
    for page in [HostPage::Frecency, HostPage::WebsiteMetadata] {
        let built = page.page();
        let captions: Vec<_> = built
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .filter_map(|item| match item {
                Item::Action { button, .. } => Some(button.as_deref()),
                _ => None,
            })
            .collect();
        assert_eq!(captions, [Some("Clear")], "{page:?}");
    }
}

#[test]
fn the_defaults_are_the_hosts_start_values() {
    let defaults = defaults();
    assert_eq!(defaults["mascot_mode"], json!("center"));
    assert_eq!(defaults["random_mascots"], json!(true));
    assert_eq!(defaults["show_nsfw_mascots"], json!(true));
    assert_eq!(defaults["launcher_snow"], json!(true));
    assert_eq!(defaults["launcher_snow_slides"], json!(true));
    assert_eq!(defaults["frecency.enabled"], json!(true));
    assert_eq!(defaults["website_metadata.cache_ttl_days"], json!(30));
}

// =========================================================
// Rig
// =========================================================

const NOW: i64 = 1_800_000_000_000;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

struct Harness {
    page: Entity<PageView>,
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(640.)).child(self.page.clone())
    }
}

struct Rig {
    cx: VisualTestContext,
    _window: WindowHandle<Harness>,
    view: Entity<PageView>,
    settings: Entity<SettingsModel>,
    stores: MaintenanceStores,
}

fn rig(page: HostPage, stored: &[(&'static str, Value)], cx: &mut TestAppContext) -> Rig {
    let stores = MaintenanceStores::new();
    // Twelve events of five items: eight of the calculator, four of bangs,
    // the oldest three days old.
    for (gadget, item, events) in [
        ("app-torchsnap-calculator", "a", 3),
        ("app-torchsnap-calculator", "b", 3),
        ("app-torchsnap-calculator", "c", 2),
        ("app-torchsnap-bangs", "a", 2),
        ("app-torchsnap-bangs", "b", 2),
    ] {
        for event in 0..events {
            stores.add_event(gadget, item, NOW - 3 * DAY_MS + event);
        }
    }
    stores.add_domains(42);
    stores.add_favicon(3 * 1024 * 1024);
    let settings = cx.update(|cx| settings_model(FakeSettings::new(stored.iter().cloned()), cx));
    let model = cx.update(|cx| maintenance_model(&stores, || NOW, cx));
    let source: Rc<dyn PageSource> = Rc::new(
        HostSource::new(settings.clone(), Rc::new(MaintenanceCalls::new(model)))
            .with_defaults(defaults()),
    );
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| PageView::new(page.id(), page.page(), source, window, cx));
        Harness { page: view }
    });
    let visual = VisualTestContext::from_window(window.into(), cx);
    let view = window
        .read_with(&visual, |harness, _| harness.page.clone())
        .expect("the window is open");
    visual.run_until_parked();
    Rig {
        cx: visual,
        _window: window,
        view,
        settings,
        stores,
    }
}

impl Rig {
    fn stored(&mut self, key: &str) -> Option<Value> {
        self.settings
            .read_with(&self.cx, |settings, _| settings.get_raw(key).cloned())
    }

    fn store(&mut self, key: &str, value: Value) {
        self.settings.update(&mut self.cx, |settings, cx| {
            settings.set_raw(key, value, cx)
        });
        self.cx.run_until_parked();
    }

    fn click(&mut self, selector: &'static str) {
        let bounds = self.cx.debug_bounds(selector).expect(selector);
        self.cx.simulate_click(bounds.center(), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn rows(&mut self, pos: (usize, usize)) -> Vec<(String, String)> {
        self.view.read_with(&self.cx, |view, _| {
            view.stat_rows(pos)
                .into_iter()
                .map(|row| (row.label, row.value))
                .collect()
        })
    }

    fn action_error(&mut self, pos: (usize, usize)) -> Option<String> {
        self.view
            .read_with(&self.cx, |view, _| view.action_error(pos))
    }
}

fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|(label, value)| ((*label).to_owned(), (*value).to_owned()))
        .collect()
}

// =========================================================
// Appearance
// =========================================================

// Items: the mascot choice (1, 0), cosplay (1, 1), non family-friendly
// (1, 2). Segments: Off, Full, Sidekick.

#[gpui::test]
fn the_mascot_choice_writes_the_stored_names_of_the_old_modes(cx: &mut TestAppContext) {
    let mut rig = rig(
        HostPage::Appearance,
        &[("mascot_mode", json!("center"))],
        cx,
    );
    rig.click("segment-2");
    assert_eq!(rig.stored("mascot_mode"), Some(json!("sidekick")));
    rig.click("segment-0");
    assert_eq!(rig.stored("mascot_mode"), Some(json!("off")));
    rig.click("segment-1");
    assert_eq!(
        rig.stored("mascot_mode"),
        Some(json!("center")),
        "Full is what the old page called center"
    );
}

#[gpui::test]
fn cosplay_is_off_limits_while_the_mascot_is_off(cx: &mut TestAppContext) {
    let mut rig = rig(
        HostPage::Appearance,
        &[
            ("mascot_mode", json!("off")),
            ("random_mascots", json!(true)),
        ],
        cx,
    );
    rig.click("control-1-1");
    assert_eq!(rig.stored("random_mascots"), Some(json!(true)));

    rig.store("mascot_mode", json!("sidekick"));
    rig.click("control-1-1");
    assert_eq!(rig.stored("random_mascots"), Some(json!(false)));
}

#[gpui::test]
fn the_non_family_friendly_switch_needs_a_mascot_and_cosplay(cx: &mut TestAppContext) {
    let mut rig = rig(
        HostPage::Appearance,
        &[
            ("mascot_mode", json!("center")),
            ("random_mascots", json!(false)),
            ("show_nsfw_mascots", json!(true)),
        ],
        cx,
    );
    rig.click("control-1-2");
    assert_eq!(
        rig.stored("show_nsfw_mascots"),
        Some(json!(true)),
        "cosplay is off"
    );

    rig.store("random_mascots", json!(true));
    rig.store("mascot_mode", json!("off"));
    rig.click("control-1-2");
    assert_eq!(
        rig.stored("show_nsfw_mascots"),
        Some(json!(true)),
        "mascot off"
    );

    rig.store("mascot_mode", json!("center"));
    rig.click("control-1-2");
    assert_eq!(rig.stored("show_nsfw_mascots"), Some(json!(false)));
}

#[gpui::test]
fn the_snow_switch_is_on_at_first_and_needs_no_mascot(cx: &mut TestAppContext) {
    let mut rig = rig(HostPage::Appearance, &[("mascot_mode", json!("off"))], cx);
    rig.click("control-2-0");
    assert_eq!(rig.stored("launcher_snow"), Some(json!(false)));
    rig.click("control-2-0");
    assert_eq!(rig.stored("launcher_snow"), Some(json!(true)));
}

#[gpui::test]
fn the_slide_switch_is_on_at_first_and_needs_the_snow(cx: &mut TestAppContext) {
    let mut rig = rig(HostPage::Appearance, &[], cx);
    rig.click("control-2-1");
    assert_eq!(rig.stored("launcher_snow_slides"), Some(json!(false)));
    rig.store("launcher_snow", json!(false));
    rig.click("control-2-1");
    assert_eq!(rig.stored("launcher_snow_slides"), Some(json!(false)));
}

#[gpui::test]
fn a_profile_without_mascot_keys_reads_as_the_start_defaults(cx: &mut TestAppContext) {
    let mut rig = rig(HostPage::Appearance, &[], cx);
    // Defaults: mascot Full, cosplay on, so the dependent switches
    // are enabled and a click turns the default value off.
    rig.click("control-1-2");
    assert_eq!(rig.stored("show_nsfw_mascots"), Some(json!(false)));
}

// =========================================================
// Frecency
// =========================================================

// Items: the switch (0, 1), the statistics (1, 0), the clear action
// (2, 0).

#[gpui::test]
fn the_frecency_page_shows_the_counts_per_gadget_and_the_age_of_the_oldest(
    cx: &mut TestAppContext,
) {
    let mut rig = rig(HostPage::Frecency, &[], cx);
    assert_eq!(
        rig.rows((1, 0)),
        pairs(&[
            ("Total events", "12"),
            ("Unique items", "5"),
            ("app-torchsnap-calculator", "8"),
            ("app-torchsnap-bangs", "4"),
            ("Oldest event", "3 days ago"),
        ])
    );
}

#[gpui::test]
fn the_frecency_switch_writes_its_key(cx: &mut TestAppContext) {
    let mut rig = rig(HostPage::Frecency, &[("frecency.enabled", json!(true))], cx);
    rig.click("control-0-1");
    assert_eq!(rig.stored("frecency.enabled"), Some(json!(false)));
}

#[gpui::test]
fn clearing_the_history_asks_first_then_clears_and_shows_the_empty_store(cx: &mut TestAppContext) {
    let mut rig = rig(HostPage::Frecency, &[], cx);
    rig.click("confirm-arm");
    assert_eq!(
        rig.rows((1, 0))[0],
        ("Total events".to_owned(), "12".to_owned()),
        "the first press only asks"
    );

    rig.click("confirm-yes");

    assert_eq!(
        rig.rows((1, 0)),
        pairs(&[("Total events", "0"), ("Unique items", "0")]),
        "the statistics load again after the action"
    );
}

#[gpui::test]
fn a_failed_clear_shows_its_reason_under_the_row(cx: &mut TestAppContext) {
    let mut rig = rig(HostPage::Frecency, &[], cx);
    rig.stores.break_frecency();
    rig.click("confirm-arm");
    rig.click("confirm-yes");
    let error = rig.action_error((2, 0)).expect("the row shows the failure");
    assert!(
        error.starts_with("Could not clear the frecency history: ")
            && error.contains("frecency_events"),
        "the sentence and the store's own reason: {error}"
    );
}

#[gpui::test]
fn refresh_reads_the_store_again(cx: &mut TestAppContext) {
    let mut rig = rig(HostPage::Frecency, &[], cx);
    rig.stores.add_event("clock", "now", NOW);
    rig.click("refresh-1-0");
    assert_eq!(
        rig.rows((1, 0)),
        pairs(&[
            ("Total events", "13"),
            ("Unique items", "6"),
            ("app-torchsnap-calculator", "8"),
            ("app-torchsnap-bangs", "4"),
            ("clock", "1"),
            ("Oldest event", "3 days ago"),
        ])
    );
}

// =========================================================
// Website metadata
// =========================================================

// Items: the retention slider (1, 0), the statistics (2, 0), the clear
// action (3, 0).

#[gpui::test]
fn the_metadata_page_shows_the_domains_and_the_favicon_size(cx: &mut TestAppContext) {
    let mut rig = rig(HostPage::WebsiteMetadata, &[], cx);
    assert_eq!(
        rig.rows((2, 0)),
        pairs(&[("Cached domains", "42"), ("Favicon storage", "3.0 MB")])
    );
}

#[gpui::test]
fn the_retention_slider_steps_by_one_day_and_writes_an_integer(cx: &mut TestAppContext) {
    let mut rig = rig(
        HostPage::WebsiteMetadata,
        &[("website_metadata.cache_ttl_days", json!(30))],
        cx,
    );
    let track = rig.cx.debug_bounds("slider-track").expect("the track");
    let thumb = torchsnap_ui::controls::slider::Slider::THUMB;
    let travel = f32::from(track.size.width) - thumb;
    // The thumb of 30 of 1..=90 sits at 29/89 of the travel.
    let on_thumb = point(
        track.origin.x + px(thumb / 2.0 + travel * 29.0 / 89.0),
        track.center().y,
    );
    rig.cx.simulate_click(on_thumb, Modifiers::none());
    rig.cx.run_until_parked();
    rig.cx.simulate_keystrokes("right");
    rig.cx.run_until_parked();

    let stored = rig.stored("website_metadata.cache_ttl_days");
    assert_eq!(stored, Some(json!(31)));
    assert!(stored.is_some_and(|value| value.is_i64()));
}

#[gpui::test]
fn the_retention_slider_cannot_pass_its_bounds(cx: &mut TestAppContext) {
    let mut rig = rig(
        HostPage::WebsiteMetadata,
        &[("website_metadata.cache_ttl_days", json!(90))],
        cx,
    );
    let track = rig.cx.debug_bounds("slider-track").expect("the track");
    let thumb = torchsnap_ui::controls::slider::Slider::THUMB;
    let end = point(
        track.origin.x + px(thumb / 2.0 + f32::from(track.size.width) - thumb),
        track.center().y,
    );
    rig.cx
        .simulate_mouse_down(end, MouseButton::Left, Modifiers::none());
    rig.cx
        .simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    rig.cx.simulate_keystrokes("right");
    rig.cx.run_until_parked();
    assert_eq!(
        rig.stored("website_metadata.cache_ttl_days"),
        Some(json!(90))
    );
}

#[gpui::test]
fn clearing_the_cache_runs_after_the_confirmation(cx: &mut TestAppContext) {
    let mut rig = rig(HostPage::WebsiteMetadata, &[], cx);
    rig.click("confirm-arm");
    rig.click("confirm-yes");
    assert_eq!(
        rig.rows((2, 0)),
        pairs(&[("Cached domains", "0"), ("Favicon storage", "0 B")])
    );
}

// =========================================================
// Unknown calls
// =========================================================

#[gpui::test]
async fn a_call_the_host_does_not_know_is_an_error(cx: &mut TestAppContext) {
    let stores = MaintenanceStores::new();
    let model = cx.update(|cx| maintenance_model(&stores, || NOW, cx));
    let calls = MaintenanceCalls::new(model);

    let stats = cx.update(|cx| calls.stats("frecency.nope", cx)).await;
    let run = cx.update(|cx| calls.run("frecency.nope", cx)).await;

    assert_eq!(
        stats.expect_err("unknown").detail().as_deref(),
        Some("unknown call \"frecency.nope\"")
    );
    assert_eq!(
        run.expect_err("unknown").to_string(),
        "The page asked for something Torchsnap does not provide: \
             unknown call \"frecency.nope\""
    );
}
