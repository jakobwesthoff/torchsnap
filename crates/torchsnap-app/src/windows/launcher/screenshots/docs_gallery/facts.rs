// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Facts: label and value pairs.

use super::*;
use torchsnap_ui_kit::components::{Fact, FactValue, FactsLayout, facts};

pub(super) const WEATHER: GalleryScene =
    GalleryScene::new("facts-weather", "weather lisbon", "weather ", weather);

/// The weather of a city: the temperature large, the details as facts in
/// cells and the next days as facts in rows, each part under its heading.
fn weather() -> Tree {
    let fact = |label: &str, value: &str| Fact {
        label: line(label),
        value: FactValue::Text(line(value)),
    };
    let heading = |title: &str| text(title, TextSize::Sm, Weight::Semibold, Color::TextSecondary);
    let sky = Tree::from(IconProps {
        icon: Icon::Emoji("⛅".to_owned()),
        size: IconSize::Xl,
        color: Color::Text,
        color_in: Default::default(),
        label: None,
    });
    let now = row(
        16.0,
        vec![
            sky,
            text("19°", TextSize::ThreeXl, Weight::Semibold, Color::Text),
            stacked(
                2.0,
                vec![
                    text("Partly cloudy", TextSize::Lg, Weight::Regular, Color::Text),
                    text(
                        "High 21°, low 14°",
                        TextSize::Sm,
                        Weight::Regular,
                        Color::TextSecondary,
                    ),
                ],
            ),
        ],
    );
    let today = facts(
        vec![
            fact("Feels like", "17°"),
            fact("Wind", "14 km/h NW"),
            fact("Humidity", "62 %"),
            fact("Pressure", "1018 hPa"),
            fact("UV index", "3, moderate"),
            fact("Visibility", "10 km"),
            fact("Sunrise", "07:42"),
            fact("Sunset", "17:31"),
        ],
        FactsLayout::Cells,
        TextSize::Base,
    );
    let next_days = facts(
        vec![
            fact("Tomorrow", "Sunny, 21° / 13°"),
            fact("Friday", "Light rain, 17° / 12°"),
            fact("Saturday", "Cloudy, 16° / 11°"),
            fact("Sunday", "Cloudy, 17° / 12°"),
            fact("Monday", "Sunny, 20° / 13°"),
        ],
        FactsLayout::Rows,
        TextSize::Base,
    );
    kit_column(Column {
        gap: 16.0,
        padding: padding(24.0, 20.0),
        ..Column::new(vec![
            stacked(
                12.0,
                vec![
                    text(
                        "Lisbon, Portugal",
                        TextSize::Base,
                        Weight::Medium,
                        Color::TextSecondary,
                    ),
                    now,
                ],
            ),
            horizontal_divider(),
            stacked(12.0, vec![heading("Today"), today]),
            horizontal_divider(),
            stacked(12.0, vec![heading("Next days"), next_days]),
        ])
    })
}
