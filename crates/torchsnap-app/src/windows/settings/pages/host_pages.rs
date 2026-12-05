// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The host's own pages over the page model: Appearance, Frecency and
//! Website Metadata.
//!
//! Each page is a [`SettingsPage`] built here and drawn by the page
//! renderer over a [`HostSource`]. Keys are the host's settings keys as
//! stored; the statistics and the clear actions go to the maintenance
//! model through [`MaintenanceCalls`].

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{App, Entity, SharedString, Task, Window};
use serde_json::{Value, json};
use torchsnap_core::error::SharedError;
use torchsnap_core::settings::keys::{
    FrecencyEnabled, MascotMode, RandomMascots, SettingKey, ShowNsfwMascots,
    WebsiteMetadataCacheTtlDays, to_stored,
};
use torchsnap_core::settings::page::{
    ActionStyle, ChoiceOption, Condition, Item, Section, SettingsPage, Test, ValueFormat,
};

use crate::app_state;
use crate::models::maintenance::{self, Line, MaintenanceModel};
use crate::ports::PortError;
use crate::windows::settings::page_view::{ActionOutcome, PageSource, PageView, StatLine};
use crate::windows::settings::sources::host::{HostCalls, HostSource};

/// The names the host pages give their statistics and actions. They go
/// through [`HostCalls`] to the maintenance model.
pub const FRECENCY_STATS: &str = "frecency.stats";
pub const FRECENCY_CLEAR: &str = "frecency.clear";
pub const WEBSITE_METADATA_STATS: &str = "websiteMetadata.stats";
pub const WEBSITE_METADATA_CLEAR: &str = "websiteMetadata.clear";

/// The stored values of `mascotMode` are the old `center`, `sidekick`
/// and `off`, so a profile from the Tauri build keeps working. The page
/// calls `center` "Full".
const MASCOT_OFF: &str = "off";
const MASCOT_FULL: &str = "center";
const MASCOT_SIDEKICK: &str = "sidekick";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostPage {
    Appearance,
    Frecency,
    WebsiteMetadata,
}

impl HostPage {
    /// Names the page's elements and its window state.
    fn id(self) -> &'static str {
        match self {
            Self::Appearance => "host-appearance",
            Self::Frecency => "host-frecency",
            Self::WebsiteMetadata => "host-website-metadata",
        }
    }

    pub fn page(self) -> SettingsPage {
        match self {
            Self::Appearance => appearance(),
            Self::Frecency => frecency(),
            Self::WebsiteMetadata => website_metadata(),
        }
    }
}

/// The view of a host page. It is window state under the page's id, so
/// it lives while a frame draws it and goes, with its tasks, in the
/// first frame that does not.
pub fn page_view(which: HostPage, window: &mut Window, cx: &mut App) -> Entity<PageView> {
    let settings = app_state::models(cx).settings;
    let maintenance = maintenance::model(cx);
    window.use_keyed_state(SharedString::from(which.id()), cx, |window, cx| {
        let source: Rc<dyn PageSource> = Rc::new(
            HostSource::new(settings, Rc::new(MaintenanceCalls::new(maintenance)))
                .with_defaults(defaults()),
        );
        PageView::new(which.id(), which.page(), source, window, cx)
    })
}

// =========================================================
// Calls
// =========================================================

/// Answers the host pages' statistics and actions from the maintenance
/// model.
pub struct MaintenanceCalls {
    model: Entity<MaintenanceModel>,
}

impl MaintenanceCalls {
    pub fn new(model: Entity<MaintenanceModel>) -> Self {
        Self { model }
    }
}

/// A call name the page asked for that the host pages do not answer.
#[derive(Debug, thiserror::Error)]
#[error("unknown call \"{name}\"")]
struct UnknownCall {
    name: String,
}

fn unknown(name: &str) -> PortError {
    PortError::caused_by(
        "The page asked for something Torchsnap does not provide",
        SharedError::new(UnknownCall {
            name: name.to_owned(),
        }),
    )
}

fn stat_lines(lines: Vec<Line>) -> Vec<StatLine> {
    lines
        .into_iter()
        .map(|line| StatLine {
            label: line.label,
            value: line.value,
        })
        .collect()
}

impl HostCalls for MaintenanceCalls {
    fn stats(&self, source: &str, cx: &mut App) -> Task<Result<Vec<StatLine>, PortError>> {
        let model = self.model.read(cx);
        let lines = match source {
            FRECENCY_STATS => model.frecency_stats(cx),
            WEBSITE_METADATA_STATS => model.website_metadata_stats(cx),
            other => return Task::ready(Err(unknown(other))),
        };
        cx.background_executor()
            .spawn(async move { lines.await.map(stat_lines) })
    }

    fn run(&self, action: &str, cx: &mut App) -> Task<Result<ActionOutcome, PortError>> {
        let model = self.model.read(cx);
        let cleared = match action {
            FRECENCY_CLEAR => model.clear_frecency(cx),
            WEBSITE_METADATA_CLEAR => model.clear_website_metadata(cx),
            other => return Task::ready(Err(unknown(other))),
        };
        cx.background_executor()
            .spawn(async move { cleared.await.map(|()| ActionOutcome::default()) })
    }
}

// =========================================================
// Defaults
// =========================================================

/// What the host's keys read as while unset or of the wrong type.
fn default_of<K: SettingKey>() -> (String, Value) {
    (K::KEY.to_owned(), to_stored::<K>(&K::default()))
}

pub fn defaults() -> HashMap<String, Value> {
    HashMap::from([
        default_of::<MascotMode>(),
        default_of::<RandomMascots>(),
        default_of::<ShowNsfwMascots>(),
        default_of::<FrecencyEnabled>(),
        default_of::<WebsiteMetadataCacheTtlDays>(),
    ])
}

// =========================================================
// The pages
// =========================================================

fn is_not(key: &str, value: Value) -> Condition {
    Condition {
        key: key.to_owned(),
        test: Test::IsNot(value),
    }
}

fn is(key: &str, value: Value) -> Condition {
    Condition {
        key: key.to_owned(),
        test: Test::Is(value),
    }
}

fn note(text: &str) -> Item {
    Item::Note {
        text: text.to_owned(),
        link: None,
    }
}

fn option(value: &str, label: &str) -> ChoiceOption {
    ChoiceOption {
        value: value.to_owned(),
        label: label.to_owned(),
    }
}

/// The theme row of the Tauri build is not here: the theme follows the
/// system until a decision on a stored preference is made.
fn appearance() -> SettingsPage {
    SettingsPage {
        sections: vec![
            Section {
                title: None,
                items: vec![note(
                    "Configure the Snappy mascot of the launcher to your liking.",
                )],
            },
            Section {
                title: Some("Mascot".to_owned()),
                items: vec![
                    Item::Choice {
                        key: MascotMode::KEY.to_owned(),
                        label: "Show Snappy".to_owned(),
                        description: None,
                        options: vec![
                            option(MASCOT_OFF, "Off"),
                            option(MASCOT_FULL, "Full"),
                            option(MASCOT_SIDEKICK, "Sidekick"),
                        ],
                        enabled_when: Vec::new(),
                    },
                    Item::Toggle {
                        key: RandomMascots::KEY.to_owned(),
                        label: "Let Snappy do Cosplay".to_owned(),
                        description: Some(
                            "Show a different Snappy each time the launcher opens".to_owned(),
                        ),
                        enabled_when: vec![is_not(MascotMode::KEY, json!(MASCOT_OFF))],
                    },
                    Item::Toggle {
                        key: ShowNsfwMascots::KEY.to_owned(),
                        label: "Enable non family-friendly mascots".to_owned(),
                        description: Some(
                            "Some Snappy variants carry swords, daggers, or similar.".to_owned(),
                        ),
                        enabled_when: vec![
                            is_not(MascotMode::KEY, json!(MASCOT_OFF)),
                            is(RandomMascots::KEY, json!(true)),
                        ],
                    },
                ],
            },
        ],
    }
}

fn frecency() -> SettingsPage {
    SettingsPage {
        sections: vec![
            Section {
                title: None,
                items: vec![
                    note(
                        "Frecency combines frequency and recency to learn which results you \
                         use most, automatically ranking them higher over time.",
                    ),
                    Item::Toggle {
                        key: FrecencyEnabled::KEY.to_owned(),
                        label: "Enable frecency tracking".to_owned(),
                        description: None,
                        enabled_when: Vec::new(),
                    },
                ],
            },
            Section {
                title: None,
                items: vec![Item::Stats {
                    label: Some("Statistics".to_owned()),
                    source: FRECENCY_STATS.to_owned(),
                    refresh: true,
                }],
            },
            Section {
                title: None,
                items: vec![Item::Action {
                    label: "Clear history".to_owned(),
                    description: Some("Permanently delete all frecency data".to_owned()),
                    action: FRECENCY_CLEAR.to_owned(),
                    style: ActionStyle::Destructive,
                    button: Some("Clear".to_owned()),
                    confirm: Some("Delete all frecency data?".to_owned()),
                    enabled_when: Vec::new(),
                }],
            },
        ],
    }
}

fn website_metadata() -> SettingsPage {
    SettingsPage {
        sections: vec![
            Section {
                title: None,
                items: vec![note(
                    "Caches website favicons and metadata (title, description) so gadgets \
                     can show enriched results without repeated network requests.",
                )],
            },
            Section {
                title: Some("Retention".to_owned()),
                items: vec![Item::Slider {
                    key: WebsiteMetadataCacheTtlDays::KEY.to_owned(),
                    label: "Keep entries for".to_owned(),
                    description: None,
                    min: 1.0,
                    max: 90.0,
                    step: 1.0,
                    integer: true,
                    format: ValueFormat {
                        unit: Some("day".to_owned()),
                        plural: Some("days".to_owned()),
                        ..ValueFormat::default()
                    },
                    enabled_when: Vec::new(),
                }],
            },
            Section {
                title: None,
                items: vec![Item::Stats {
                    label: Some("Statistics".to_owned()),
                    source: WEBSITE_METADATA_STATS.to_owned(),
                    refresh: true,
                }],
            },
            Section {
                title: None,
                items: vec![Item::Action {
                    label: "Clear cache".to_owned(),
                    description: Some("Remove all cached metadata and favicon files".to_owned()),
                    action: WEBSITE_METADATA_CLEAR.to_owned(),
                    style: ActionStyle::Destructive,
                    button: Some("Clear".to_owned()),
                    confirm: Some("Delete the cached metadata and favicons?".to_owned()),
                    enabled_when: Vec::new(),
                }],
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{
        AppContext as _, Context, IntoElement, Modifiers, MouseButton, ParentElement as _, Render,
        Styled as _, TestAppContext, VisualTestContext, WindowHandle, div, point, px,
    };
    use torchsnap_core::settings::page::{CallProblem, PageNamespace};

    use super::*;
    use crate::models::settings::SettingsModel;
    use crate::ports::maintenance::{FrecencyUsage, MetadataUsage};
    use crate::test_support::maintenance::{FakeMaintenance, maintenance_model};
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
        assert_eq!(defaults["mascotMode"], json!("center"));
        assert_eq!(defaults["randomMascots"], json!(true));
        assert_eq!(defaults["showNsfwMascots"], json!(true));
        assert_eq!(defaults["frecency.enabled"], json!(true));
        assert_eq!(defaults["websiteMetadata.cacheTtlDays"], json!(30));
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
        fake: Arc<FakeMaintenance>,
    }

    fn rig(page: HostPage, stored: &[(&'static str, Value)], cx: &mut TestAppContext) -> Rig {
        let fake = FakeMaintenance::new();
        fake.set_frecency(Ok(FrecencyUsage {
            total_events: 12,
            unique_items: 5,
            by_gadget: vec![("calculator".to_owned(), 8), ("bangs".to_owned(), 4)],
            oldest_event_ms: Some(NOW - 3 * DAY_MS),
        }));
        fake.set_metadata(Ok(MetadataUsage {
            domains: 42,
            favicon_bytes: 3 * 1024 * 1024,
        }));
        let settings =
            cx.update(|cx| settings_model(FakeSettings::new(stored.iter().cloned()), cx));
        let model = cx.update(|cx| maintenance_model(fake.clone(), || NOW, cx));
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
            fake,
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
        let mut rig = rig(HostPage::Appearance, &[("mascotMode", json!("center"))], cx);
        rig.click("segment-2");
        assert_eq!(rig.stored("mascotMode"), Some(json!("sidekick")));
        rig.click("segment-0");
        assert_eq!(rig.stored("mascotMode"), Some(json!("off")));
        rig.click("segment-1");
        assert_eq!(
            rig.stored("mascotMode"),
            Some(json!("center")),
            "Full is what the old page called center"
        );
    }

    #[gpui::test]
    fn cosplay_is_off_limits_while_the_mascot_is_off(cx: &mut TestAppContext) {
        let mut rig = rig(
            HostPage::Appearance,
            &[("mascotMode", json!("off")), ("randomMascots", json!(true))],
            cx,
        );
        rig.click("control-1-1");
        assert_eq!(rig.stored("randomMascots"), Some(json!(true)));

        rig.store("mascotMode", json!("sidekick"));
        rig.click("control-1-1");
        assert_eq!(rig.stored("randomMascots"), Some(json!(false)));
    }

    #[gpui::test]
    fn the_non_family_friendly_switch_needs_a_mascot_and_cosplay(cx: &mut TestAppContext) {
        let mut rig = rig(
            HostPage::Appearance,
            &[
                ("mascotMode", json!("center")),
                ("randomMascots", json!(false)),
                ("showNsfwMascots", json!(true)),
            ],
            cx,
        );
        rig.click("control-1-2");
        assert_eq!(
            rig.stored("showNsfwMascots"),
            Some(json!(true)),
            "cosplay is off"
        );

        rig.store("randomMascots", json!(true));
        rig.store("mascotMode", json!("off"));
        rig.click("control-1-2");
        assert_eq!(
            rig.stored("showNsfwMascots"),
            Some(json!(true)),
            "mascot off"
        );

        rig.store("mascotMode", json!("center"));
        rig.click("control-1-2");
        assert_eq!(rig.stored("showNsfwMascots"), Some(json!(false)));
    }

    #[gpui::test]
    fn a_profile_without_mascot_keys_reads_as_the_start_defaults(cx: &mut TestAppContext) {
        let mut rig = rig(HostPage::Appearance, &[], cx);
        // Defaults: mascot Full, cosplay on, so the dependent switches
        // are enabled and a click turns the default value off.
        rig.click("control-1-2");
        assert_eq!(rig.stored("showNsfwMascots"), Some(json!(false)));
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
                ("calculator", "8"),
                ("bangs", "4"),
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
    fn clearing_the_history_asks_first_then_clears_and_shows_the_empty_store(
        cx: &mut TestAppContext,
    ) {
        let mut rig = rig(HostPage::Frecency, &[], cx);
        rig.click("confirm-arm");
        assert!(
            !rig.fake.calls().contains(&"clear_frecency"),
            "the first press only asks"
        );

        rig.click("confirm-yes");

        assert!(rig.fake.calls().contains(&"clear_frecency"));
        assert_eq!(
            rig.rows((1, 0)),
            pairs(&[("Total events", "0"), ("Unique items", "0")]),
            "the statistics load again after the action"
        );
    }

    #[gpui::test]
    fn a_failed_clear_shows_its_reason_under_the_row(cx: &mut TestAppContext) {
        let mut rig = rig(HostPage::Frecency, &[], cx);
        rig.fake
            .fail_clears(PortError::new("Could not clear the frecency history"));
        rig.click("confirm-arm");
        rig.click("confirm-yes");
        assert_eq!(
            rig.action_error((2, 0)),
            Some("Could not clear the frecency history".to_owned())
        );
    }

    #[gpui::test]
    fn refresh_reads_the_store_again(cx: &mut TestAppContext) {
        let mut rig = rig(HostPage::Frecency, &[], cx);
        rig.fake.set_frecency(Ok(FrecencyUsage {
            total_events: 99,
            unique_items: 9,
            by_gadget: Vec::new(),
            oldest_event_ms: None,
        }));
        rig.click("refresh-1-0");
        assert_eq!(
            rig.rows((1, 0)),
            pairs(&[("Total events", "99"), ("Unique items", "9")])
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
            &[("websiteMetadata.cacheTtlDays", json!(30))],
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

        let stored = rig.stored("websiteMetadata.cacheTtlDays");
        assert_eq!(stored, Some(json!(31)));
        assert!(stored.is_some_and(|value| value.is_i64()));
    }

    #[gpui::test]
    fn the_retention_slider_cannot_pass_its_bounds(cx: &mut TestAppContext) {
        let mut rig = rig(
            HostPage::WebsiteMetadata,
            &[("websiteMetadata.cacheTtlDays", json!(90))],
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
        assert_eq!(rig.stored("websiteMetadata.cacheTtlDays"), Some(json!(90)));
    }

    #[gpui::test]
    fn clearing_the_cache_runs_after_the_confirmation(cx: &mut TestAppContext) {
        let mut rig = rig(HostPage::WebsiteMetadata, &[], cx);
        rig.click("confirm-arm");
        rig.click("confirm-yes");
        assert!(rig.fake.calls().contains(&"clear_metadata"));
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
        let fake = FakeMaintenance::new();
        let model = cx.update(|cx| maintenance_model(fake, || NOW, cx));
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
}
