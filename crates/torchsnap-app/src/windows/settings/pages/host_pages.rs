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
use torchsnap_base::error::SharedError;
use torchsnap_base::settings::keys::{
    FrecencyEnabled, LauncherSnow, LauncherSnowSlides, MascotMode, RandomMascots, SettingKey,
    ShowNsfwMascots, WebsiteMetadataCacheTtlDays, to_stored,
};
use torchsnap_base::settings::page::{
    ActionStyle, ChoiceOption, Condition, Item, Section, SettingsPage, Test, ValueFormat,
};

use crate::app_state;
use crate::models::maintenance::{self, Line, MaintenanceModel};
use crate::ports::PortError;
use crate::windows::settings::page_view::{ActionOutcome, PageSource, PageView, StatsTree};
use crate::windows::settings::sources::host::{HostCalls, HostSource};

/// The names the host pages give their statistics and actions. They go
/// through [`HostCalls`] to the maintenance model.
pub const FRECENCY_STATS: &str = "frecency.stats";
pub const FRECENCY_CLEAR: &str = "frecency.clear";
pub const WEBSITE_METADATA_STATS: &str = "website_metadata.stats";
pub const WEBSITE_METADATA_CLEAR: &str = "website_metadata.clear";

/// The stored values of `mascot_mode` are the old `center`, `sidekick`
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

/// The maintenance model's lines as the facts a stats item shows, in
/// rows.
fn stats_tree(lines: Vec<Line>) -> StatsTree {
    use torchsnap_ui_kit::components::{Fact, FactValue, Facts, STATS_TEXT_SIZE, facts};
    use torchsnap_ui_kit::text::Line as Text;
    let facts_of = lines
        .into_iter()
        .map(|line| Fact {
            label: Text::sanitized(&line.label),
            value: FactValue::Text(Text::sanitized(&line.value)),
        })
        .collect();
    facts(Facts {
        size: STATS_TEXT_SIZE,
        ..Facts::new(facts_of)
    })
}

impl HostCalls for MaintenanceCalls {
    fn stats(&self, source: &str, cx: &mut App) -> Task<Result<StatsTree, PortError>> {
        let model = self.model.read(cx);
        let lines = match source {
            FRECENCY_STATS => model.frecency_stats(cx),
            WEBSITE_METADATA_STATS => model.website_metadata_stats(cx),
            other => return Task::ready(Err(unknown(other))),
        };
        cx.background_executor()
            .spawn(async move { lines.await.map(stats_tree) })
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
        default_of::<LauncherSnow>(),
        default_of::<LauncherSnowSlides>(),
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
                    "Configure Snappy and the snow of the launcher to your liking.",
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
            Section {
                title: Some("Winter".to_owned()),
                items: vec![
                    Item::Toggle {
                        key: LauncherSnow::KEY.to_owned(),
                        label: "Let it snow in the launcher".to_owned(),
                        description: Some(
                            "From December to February, or from June to August in the southern \
                         hemisphere. Never while the system reduces motion."
                                .to_owned(),
                        ),
                        enabled_when: Vec::new(),
                    },
                    Item::Toggle {
                        key: LauncherSnowSlides::KEY.to_owned(),
                        label: "Let full snow slide off".to_owned(),
                        description: Some(
                            "The launcher closes a little later when there is too much snow on it."
                                .to_owned(),
                        ),
                        enabled_when: vec![is(LauncherSnow::KEY, json!(true))],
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
#[path = "host_pages_tests.rs"]
mod tests;
