// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Snow in the launcher during winter. Flakes fall around the card, and with
//! every opening, and for as long as the launcher stays open, more snow lies
//! on it and on the figure. Full snow slides off at the next opening.
//!
//! An ornament of its own: the launcher asks [`begin`] for the snow of a
//! window that opens and paints the [`SnowLayers`] among its own elements.
//! The snow knows a figure only as a picture and a place to stand.
//!
//! - [`cover`] counts the snow, [`season`] knows the winter.
//! - [`figure`] reads an outline, [`profile`] computes from it how high the
//!   snow lies, [`paint`] turns that into a picture. This happens when the
//!   window opens and for each further piece.
//! - [`falling`] and [`slide`] say where flakes and sliding snow are at a
//!   time, and [`pace`] when the window is drawn again.

mod cover;
mod falling;
mod figure;
mod lower_edge;
mod noise;
mod pace;
mod paint;
mod profile;
mod season;
mod slide;

use std::sync::Arc;
use std::time::Instant;

use gpui::{
    AnyElement, App, Entity, Global, ImageSource, IntoElement, ObjectFit, ParentElement as _,
    Pixels, RenderImage, Styled as _, StyledImage as _, Window, div, img, px,
};
use jiff::ZonedDateTime;
use torchsnap_base::settings::keys::LauncherSnow;
use torchsnap_ui::image::{render_image_from_rgba, rgba_from_render_image};
use torchsnap_ui::layout::Card;

use super::{CARD_TOP_OFFSET, CARD_WIDTH};
use crate::location::{TimezoneCoordinates, system_location};
use crate::models::settings::SettingsModel;
use cover::SnowCover;
use falling::Layer;
use figure::Figure;
pub use figure::Stand;
use lower_edge::LowerEdge;
use noise::Noise;
use paint::Picture;
use profile::CardSnow;

/// The lying snow has the same lumps at every opening, so that it grows
/// where it lies.
const LYING_SEED: u32 = 7;
/// How long one opening's piece takes to grow, and when it starts.
const GROW_SECONDS: f32 = 2.5;
const GROW_AFTER: f32 = 0.1;
/// How long each further piece takes that settles while the launcher stays
/// open. One follows the other, so the snow rises steadily.
const PIECE_SECONDS: f32 = 5.0;

// =========================================================
// Across openings
// =========================================================

/// The snow for as long as the app runs, in memory only.
struct WinterSnow {
    settings: Entity<SettingsModel>,
    time_zones: Arc<TimezoneCoordinates>,
    clock: fn() -> ZonedDateTime,
    /// `None` while the card is bare.
    cover: Option<SnowCover>,
    /// Counts the snowfalls, so that no two are the same.
    snowfalls: u32,
}

impl Global for WinterSnow {}

/// Lets it snow in the launchers that open from now on.
pub fn init(
    settings: Entity<SettingsModel>,
    time_zones: Arc<TimezoneCoordinates>,
    clock: fn() -> ZonedDateTime,
    cx: &mut App,
) {
    cx.set_global(WinterSnow {
        settings,
        time_zones,
        clock,
        cover: None,
        snowfalls: 0,
    });
}

impl WinterSnow {
    fn snows(&self, cx: &App) -> bool {
        self.settings.read(cx).get::<LauncherSnow>()
            && !cx.reduce_motion()
            && season::is_winter(&(self.clock)(), system_location(&self.time_zones))
    }
}

/// A figure in the launcher, as the snow needs it.
pub struct StandingFigure {
    pub image: Arc<RenderImage>,
    pub stand: Stand,
}

/// The snow of a launcher whose window opens now at `scale`, or `None` when
/// it does not snow. Snow that lay there is gone then.
pub fn begin(
    figure: Option<StandingFigure>,
    scale: f32,
    window: &Window,
    cx: &mut App,
) -> Option<Snow> {
    let snows = cx.try_global::<WinterSnow>()?.snows(cx);
    let card = profile::Card {
        width: CARD_WIDTH,
        corner_radius: Card::corner_radius(cx).as_f32(),
    };
    let opened = cx.background_executor().now();
    let winter = cx.global_mut::<WinterSnow>();
    if !snows {
        winter.cover = None;
        return None;
    }
    let cover_before = winter.cover;
    let cover_now = SnowCover::after(cover_before);
    winter.cover = Some(cover_now);
    winter.snowfalls = winter.snowfalls.wrapping_add(1);
    let snowfall = winter.snowfalls;

    let figure = figure.and_then(|figure| {
        let pixels = rgba_from_render_image(&figure.image)?;
        Some(Figure::read(&pixels, figure.stand))
    });
    let place = Place {
        card,
        figure,
        scale,
    };
    let before = cover_before.map_or(Before::Bare, |cover| {
        if cover.is_full() {
            Before::Slides(place.settled(cover, true))
        } else {
            Before::Stays(place.settled(cover, false))
        }
    });
    let after = match before {
        Before::Slides(_) => slide::NEXT_SNOW_AFTER,
        Before::Bare | Before::Stays(_) => GROW_AFTER,
    };
    pace::keep_drawing(window, cx);
    Some(Snow {
        opened,
        flakes: Noise::new(snowfall),
        lower_edge: None,
        before,
        lying: place.settled(cover_now, false),
        cover: cover_now,
        rise: Rise {
            after,
            seconds: GROW_SECONDS,
            slows_down: true,
        },
        place,
    })
}

// =========================================================
// In one window
// =========================================================

/// What one open launcher shows of the snow; dropped with its window.
pub struct Snow {
    /// By the executor's clock, which a test can step.
    opened: Instant,
    flakes: Noise,
    /// `None` until a card has been drawn.
    lower_edge: Option<LowerEdge>,
    before: Before,
    lying: Settled,
    /// What `lying` shows, and how it fades in.
    cover: SnowCover,
    rise: Rise,
    place: Place,
}

/// What the snow settles on, kept to paint further pieces.
struct Place {
    card: profile::Card,
    figure: Option<Figure>,
    scale: f32,
}

impl Place {
    fn settled(&self, cover: SnowCover, parted: bool) -> Settled {
        let snow = CardSnow {
            card: self.card,
            growth: cover.growth(),
            noise: Noise::new(LYING_SEED),
            figure: self.figure.as_ref(),
            parted,
        };
        Settled::paint(&snow, self.scale)
    }
}

/// How the newest piece fades in, in seconds since the opening.
struct Rise {
    after: f32,
    seconds: f32,
    /// The opening's piece starts fast, the later ones rise evenly.
    slows_down: bool,
}

impl Rise {
    /// From 0 to 1.
    fn at(&self, seconds: f32) -> f32 {
        let risen = ((seconds - self.after) / self.seconds).clamp(0.0, 1.0);
        if self.slows_down {
            1.0 - (1.0 - risen).powi(3)
        } else {
            risen
        }
    }

    fn end(&self) -> f32 {
        self.after + self.seconds
    }
}

/// What lay there when the launcher opened.
enum Before {
    Bare,
    /// Stays under the new snow, which fades in over it.
    Stays(Settled),
    /// Full snow that leaves.
    Slides(Settled),
}

/// Lying snow as pictures: behind the figure, and in front of it.
struct Settled {
    card: Placed,
    front: Option<Placed>,
}

impl Settled {
    fn paint(snow: &CardSnow, scale: f32) -> Self {
        Self {
            card: Placed::from(paint::card_picture(snow, scale)),
            front: snow.figure.map(|figure| {
                Placed::from(paint::front_picture(snow, figure, -CARD_TOP_OFFSET, scale))
            }),
        }
    }
}

struct Placed {
    area: paint::Area,
    image: Arc<RenderImage>,
}

impl From<Picture> for Placed {
    fn from(picture: Picture) -> Self {
        Self {
            area: picture.area,
            image: Arc::new(render_image_from_rgba(picture.pixels)),
        }
    }
}

impl Placed {
    fn element(&self, opacity: f32) -> AnyElement {
        self.element_at(self.area.left, self.area.top, opacity)
    }

    fn element_at(&self, left: f32, top: f32, opacity: f32) -> AnyElement {
        img(ImageSource::Render(self.image.clone()))
            .object_fit(ObjectFit::Fill)
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(self.area.width))
            .h(px(self.area.height))
            .opacity(opacity)
            .into_any_element()
    }
}

/// The snow as the launcher's root stacks it. `behind` and `in_front` fill
/// the window, the others are placed from the card's top left corner.
#[derive(Default)]
pub struct SnowLayers {
    pub behind: Option<AnyElement>,
    pub on_card: Vec<AnyElement>,
    pub on_figure: Vec<AnyElement>,
    pub in_front: Option<AnyElement>,
}

impl Snow {
    /// The snow as it is now, around a card that ended at `card_bottom` in
    /// the last frame. Before the first frame there is no such card, and
    /// no flake behind it either.
    pub fn layers(&mut self, card_bottom: Option<Pixels>, cx: &mut App) -> SnowLayers {
        let seconds = (cx.background_executor().now() - self.opened).as_secs_f32();
        self.settle_further(seconds, cx);
        let front = Layer::Front {
            card_top: px(CARD_TOP_OFFSET),
        };
        let behind = card_bottom.map(|bottom| {
            let bottom = bottom.as_f32();
            let edge = self
                .lower_edge
                .get_or_insert_with(|| LowerEdge::below(bottom));
            Layer::Back {
                lower_edge: px(edge.follow(bottom, seconds)),
            }
        });
        let grown = self.rise.at(seconds);
        let mut layers = SnowLayers {
            behind: behind
                .map(|layer| falling::flakes(layer, seconds, self.flakes).into_any_element()),
            in_front: Some(falling::flakes(front, seconds, self.flakes).into_any_element()),
            ..SnowLayers::default()
        };
        // Old snow that stays is opaque below the new, so that nothing
        // shows through while it grows.
        if let Before::Stays(before) = &self.before {
            layers.on_card.push(before.card.element(1.0));
            layers
                .on_figure
                .extend(before.front.as_ref().map(|front| front.element(1.0)));
        }
        layers.on_card.push(self.lying.card.element(grown));
        layers
            .on_figure
            .extend(self.lying.front.as_ref().map(|front| front.element(grown)));
        if let Before::Slides(full) = &self.before
            && seconds < slide::SECONDS
        {
            layers.on_card.extend(sliding(&full.card, seconds));
            let left = slide::left_on_figure(seconds);
            layers
                .on_figure
                .extend(full.front.as_ref().map(|front| front.element(left)));
        }
        layers
    }

    /// Starts the next piece once the newest has faded in. Full snow stays
    /// as it is until the next opening. A piece counts from its start, so
    /// the next opening never shows less than lay there.
    fn settle_further(&mut self, seconds: f32, cx: &mut App) {
        let after = self.rise.end();
        if seconds < after {
            return;
        }
        let Some(cover) = self.cover.with_another_piece() else {
            return;
        };
        let lying = self.place.settled(cover, false);
        self.before = Before::Stays(std::mem::replace(&mut self.lying, lying));
        self.cover = cover;
        self.rise = Rise {
            after,
            seconds: PIECE_SECONDS,
            slows_down: false,
        };
        cx.global_mut::<WinterSnow>().cover = Some(cover);
    }
}

/// The strips of both halves of `full`, each a window onto the picture.
fn sliding(full: &Placed, seconds: f32) -> Vec<AnyElement> {
    let width = full.area.width;
    let mut strips = Vec::new();
    for is_right in [false, true] {
        // The halves tip in lumps of their own.
        let noise = Noise::new(LYING_SEED + 1 + u32::from(is_right));
        for strip in slide::strips(seconds, width / 2.0, noise) {
            let (left, moved) = if is_right {
                (width - strip.from_side - strip.width, strip.away)
            } else {
                (strip.from_side, -strip.away)
            };
            let top = full.area.top + strip.down;
            strips.push(
                div()
                    .absolute()
                    .overflow_hidden()
                    .left(px(left))
                    .top(px(top))
                    .w(px(strip.width))
                    .h(px(full.area.height))
                    .child(full.element_at(moved - left, 0.0, strip.opacity))
                    .into_any_element(),
            );
        }
    }
    strips
}

#[cfg(test)]
#[path = "snow_tests.rs"]
mod tests;
