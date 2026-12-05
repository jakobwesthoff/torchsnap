// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Snappy above the card: which variant to show, where it goes, and its
//! pixels.
//!
//! The data comes from the mascot export at run time, found through the
//! platform's `Resources` (`mascot/derived/` and `mascot/images/` in the
//! bundle, the React build's directories in a debug checkout). The draw is the React launcher's
//! (`src/mascot/selection.ts`) without its seasonal layer: only the
//! all-year pool takes part. Placement follows `src/launcher/placement.ts`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use error_context::Context as _;
use gpui::RenderImage;
use serde::Deserialize;
use torchsnap_platform::{ResourceName, Resources};

/// Always in the all-year pool, and the one shown with `randomMascots` off.
pub const ORIGINAL: &str = "original";

/// How many recently shown characters the launcher remembers.
const RECENT_LIMIT: usize = 20;

/// How far the centre mascot's feet reach below the card's top edge.
const CENTER_FEET_Y: f32 = 10.1;
/// How far the sidekick's feet reach below the card's top edge.
const SIDEKICK_FEET_Y: f32 = 11.0;
/// Distance of the sidekick's anchor from the card's right edge.
const SIDEKICK_ANCHOR_INSET: f32 = 48.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MascotMode {
    Center,
    Sidekick,
    Off,
}

impl MascotMode {
    /// The `mascotMode` setting; unknown values fall back to the default.
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("sidekick") => Self::Sidekick,
            Some("off") => Self::Off,
            _ => Self::Center,
        }
    }

    /// Displayed size in points.
    pub fn size(self) -> f32 {
        match self {
            Self::Center | Self::Off => 192.0,
            Self::Sidekick => 96.0,
        }
    }
}

// =========================================================
// Data
// =========================================================

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Anchor {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MascotInfo {
    pub character: String,
    pub group: String,
    pub nsfw: bool,
    pub ground_anchor: Option<Anchor>,
    pub box_left: Option<f32>,
}

#[derive(Debug, Clone, Deserialize)]
struct GroupInfo {
    #[serde(default)]
    seasonal: bool,
}

/// Every variant of the export plus the all-year pool built from it.
pub struct MascotCatalog {
    pub mascots: HashMap<String, MascotInfo>,
    /// Variants outside seasonal groups, sorted, `original` included.
    pub all_year: Vec<String>,
}

/// The two directories of the mascot export.
#[derive(Debug, Clone)]
pub struct MascotDirs {
    pub images: PathBuf,
    pub derived: PathBuf,
}

impl MascotDirs {
    /// `None` when either directory exists nowhere.
    pub fn from_resources(resources: &dyn Resources) -> Option<Self> {
        Some(Self {
            images: resources.resolve(ResourceName::MascotImages)?,
            derived: resources.resolve(ResourceName::MascotDerived)?,
        })
    }
}

impl MascotCatalog {
    /// Reads `mascots.json` and `mascot-groups.json` from `derived_dir`.
    pub fn load(derived_dir: &Path) -> Result<Self, String> {
        let read = |file: &str| {
            std::fs::read_to_string(derived_dir.join(file)).context(|| format!("read {file}"))
        };
        let mascots: HashMap<String, MascotInfo> =
            serde_json::from_str(&read("mascots.json")?).context(|| "parse mascots.json".into())?;
        let groups: HashMap<String, GroupInfo> = serde_json::from_str(&read("mascot-groups.json")?)
            .context(|| "parse mascot-groups.json".into())?;
        Ok(Self::from_data(mascots, &groups))
    }

    fn from_data(
        mascots: HashMap<String, MascotInfo>,
        groups: &HashMap<String, GroupInfo>,
    ) -> Self {
        let mut all_year: Vec<String> = mascots
            .iter()
            .filter(|(_, info)| !groups.get(&info.group).is_some_and(|group| group.seasonal))
            .map(|(variant, _)| variant.clone())
            .collect();
        if !all_year.iter().any(|variant| variant == ORIGINAL) {
            all_year.push(ORIGINAL.to_owned());
        }
        all_year.sort();
        Self { mascots, all_year }
    }

    fn character_of<'a>(&'a self, variant: &'a str) -> &'a str {
        self.mascots
            .get(variant)
            .map_or(variant, |info| info.character.as_str())
    }

    fn is_nsfw(&self, variant: &str) -> bool {
        self.mascots.get(variant).is_some_and(|info| info.nsfw)
    }
}

// =========================================================
// The draw
// =========================================================

/// Recently shown characters, newest first.
#[derive(Debug, Default, Clone)]
pub struct RecentCharacters(Vec<String>);

impl RecentCharacters {
    /// Records `character` as just shown: moved to the front, no second
    /// entry, cut to `RECENT_LIMIT`.
    pub fn push(&mut self, character: &str) {
        self.0.retain(|recent| recent != character);
        self.0.insert(0, character.to_owned());
        self.0.truncate(RECENT_LIMIT);
    }
}

/// Picks a character uniformly, leaving out the most recently shown ones,
/// then one of its variants. `random` returns values in `[0, 1)`.
pub fn draw(
    catalog: &MascotCatalog,
    allow_nsfw: bool,
    recent: &RecentCharacters,
    mut random: impl FnMut() -> f64,
) -> String {
    // Characters with their eligible variants, both sorted, so one random
    // number maps to one result.
    let mut characters: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for variant in &catalog.all_year {
        if catalog.is_nsfw(variant) && !allow_nsfw {
            continue;
        }
        characters
            .entry(catalog.character_of(variant))
            .or_default()
            .push(variant);
    }

    // Fewer than half the pool is left out: a pool of 3 drops the last one
    // shown, a pool of 1 or 2 drops none.
    let cap = characters.len().saturating_sub(1) / 2;
    let excluded: Vec<&str> = recent
        .0
        .iter()
        .filter(|character| characters.contains_key(character.as_str()))
        .take(cap)
        .map(String::as_str)
        .collect();
    let eligible: Vec<&str> = characters
        .keys()
        .copied()
        .filter(|character| !excluded.contains(character))
        .collect();

    let Some(character) = pick(&eligible, random()) else {
        return ORIGINAL.to_owned();
    };
    let variant = pick(&characters[character], random()).unwrap_or(ORIGINAL);
    variant.to_owned()
}

fn pick<'a>(items: &[&'a str], random: f64) -> Option<&'a str> {
    if items.is_empty() {
        return None;
    }
    let index = ((random * items.len() as f64) as usize).min(items.len() - 1);
    Some(items[index])
}

// =========================================================
// Placement
// =========================================================

/// The image's box relative to the card's top left corner, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MascotPlacement {
    pub left: f32,
    pub top: f32,
    pub size: f32,
    /// Sidekick only: distance from the card's right edge to the anchor,
    /// where the Escape pill centres itself.
    pub anchor_from_right: Option<f32>,
}

/// Puts the variant's ground anchor on the feet line below the card's top
/// edge: on the card's centre, or as the mirrored sidekick at a fixed inset
/// from the right edge. A missing anchor counts as bottom centre.
pub fn place(mode: MascotMode, info: Option<&MascotInfo>, card_width: f32) -> MascotPlacement {
    let anchor = info
        .and_then(|info| info.ground_anchor)
        .unwrap_or(Anchor { x: 0.5, y: 1.0 });
    let size = mode.size();
    match mode {
        MascotMode::Center | MascotMode::Off => MascotPlacement {
            left: card_width / 2.0 - size * anchor.x,
            top: CENTER_FEET_Y - size * anchor.y,
            size,
            anchor_from_right: None,
        },
        MascotMode::Sidekick => {
            // Mirrored, a source x lies `size * x` from the image's right
            // edge. Wide figures move left until their mirrored visible
            // edge sits on the card edge.
            let box_left = info.and_then(|info| info.box_left).unwrap_or(0.0);
            let right = (SIDEKICK_ANCHOR_INSET - size * anchor.x).max(-size * box_left);
            MascotPlacement {
                left: card_width - right - size,
                top: SIDEKICK_FEET_Y - size * anchor.y,
                size,
                anchor_from_right: Some(right + size * anchor.x),
            }
        }
    }
}

// =========================================================
// Pixels
// =========================================================

/// The export's sizes; each variant exists in all three.
const FILE_SIZES: [u32; 3] = [96, 192, 384];

/// The smallest exported file that covers `size` points at `scale` pixels
/// per point, which is what a browser's `1x, 2x` srcset picks.
pub fn file_size_for(size: f32, scale: f32) -> u32 {
    let needed = (size * scale).ceil() as u32;
    FILE_SIZES
        .into_iter()
        .find(|file_size| *file_size >= needed)
        .unwrap_or(FILE_SIZES[FILE_SIZES.len() - 1])
}

pub fn image_path(images_dir: &Path, variant: &str, file_size: u32) -> PathBuf {
    images_dir.join(format!("snappy-{variant}-{file_size}.webp"))
}

/// Decodes one mascot file into the BGRA frame GPUI paints. `mirrored`
/// flips it for the sidekick, since GPUI elements have no transforms.
pub fn decode(path: &Path, mirrored: bool) -> Result<Arc<RenderImage>, String> {
    let bytes = std::fs::read(path).context(|| format!("read {}", path.display()))?;
    let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::WebP)
        .context(|| format!("decode {}", path.display()))?;
    let mut rgba = decoded.into_rgba8();
    if mirrored {
        image::imageops::flip_horizontal_in_place(&mut rgba);
    }
    Ok(Arc::new(
        crate::shared::launcher_parts::icons::render_image_from_rgba(rgba),
    ))
}

/// Turns errors into `String`s with a short note of what failed.
mod error_context {
    pub trait Context<T> {
        fn context(self, what: impl FnOnce() -> String) -> Result<T, String>;
    }

    impl<T, E: std::fmt::Display> Context<T> for Result<T, E> {
        fn context(self, what: impl FnOnce() -> String) -> Result<T, String> {
            self.map_err(|error| format!("{}: {error}", what()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(character: &str, group: &str, nsfw: bool) -> MascotInfo {
        MascotInfo {
            character: character.into(),
            group: group.into(),
            nsfw,
            ground_anchor: Some(Anchor { x: 0.5, y: 0.9 }),
            box_left: Some(0.1),
        }
    }

    fn catalog(entries: &[(&str, MascotInfo)]) -> MascotCatalog {
        let groups = HashMap::from([
            ("Christmas".to_owned(), GroupInfo { seasonal: true }),
            ("Heroes".to_owned(), GroupInfo { seasonal: false }),
        ]);
        MascotCatalog::from_data(
            entries
                .iter()
                .map(|(name, info)| ((*name).to_owned(), info.clone()))
                .collect(),
            &groups,
        )
    }

    #[test]
    fn the_all_year_pool_leaves_out_seasonal_groups_and_keeps_original() {
        let catalog = catalog(&[
            ("claw", info("claw", "Heroes", false)),
            ("tree", info("tree", "Christmas", false)),
            ("stray", info("stray", "UnknownGroup", false)),
        ]);
        assert_eq!(catalog.all_year, ["claw", "original", "stray"]);
    }

    #[test]
    fn nsfw_variants_are_skipped_when_not_allowed() {
        let catalog = catalog(&[
            ("claw", info("claw", "Heroes", false)),
            ("claw-nsfw", info("claw", "Heroes", true)),
        ]);
        for step in 0..10 {
            let random = f64::from(step) / 10.0;
            let variant = draw(&catalog, false, &RecentCharacters::default(), || random);
            assert_ne!(variant, "claw-nsfw");
        }
        // The last variant of `claw` is the NSFW one when it is allowed.
        let variant = draw(&catalog, true, &RecentCharacters::default(), || 0.0);
        assert_eq!(variant, "claw");
        let mut randoms = [0.0, 0.99].into_iter();
        let variant = draw(&catalog, true, &RecentCharacters::default(), || {
            randoms.next().expect("two draws")
        });
        assert_eq!(variant, "claw-nsfw");
    }

    #[test]
    fn character_first_then_variant() {
        // `claw` has three variants, `original` one: picking the character
        // first gives each character half the draws.
        let catalog = catalog(&[
            ("claw", info("claw", "Heroes", false)),
            ("claw-b", info("claw", "Heroes", false)),
            ("claw-c", info("claw", "Heroes", false)),
        ]);
        let mut randoms = [0.6, 0.0].into_iter();
        let variant = draw(&catalog, true, &RecentCharacters::default(), || {
            randoms.next().expect("two draws")
        });
        assert_eq!(variant, ORIGINAL);
    }

    #[test]
    fn recent_characters_are_left_out_below_half_the_pool() {
        let catalog = catalog(&[
            ("a", info("a", "Heroes", false)),
            ("b", info("b", "Heroes", false)),
            ("c", info("c", "Heroes", false)),
            ("d", info("d", "Heroes", false)),
        ]);
        // Five characters (with `original`): at most two are left out.
        let mut recent = RecentCharacters::default();
        for character in ["original", "d", "c", "b", "a"] {
            recent.push(character);
        }
        let mut seen = std::collections::BTreeSet::new();
        for step in 0..30 {
            let random = f64::from(step) / 30.0;
            seen.insert(draw(&catalog, true, &recent, || random));
        }
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), ["c", "d", "original"]);
    }

    #[test]
    fn a_pool_of_two_excludes_nothing() {
        let catalog = catalog(&[("a", info("a", "Heroes", false))]);
        let mut recent = RecentCharacters::default();
        recent.push("a");
        assert_eq!(draw(&catalog, true, &recent, || 0.0), "a");
    }

    #[test]
    fn recent_list_moves_to_front_and_is_capped() {
        let mut recent = RecentCharacters::default();
        for index in 0..25 {
            recent.push(&format!("c{index}"));
        }
        recent.push("c10");
        assert_eq!(recent.0.len(), RECENT_LIMIT);
        assert_eq!(recent.0[0], "c10");
        assert_eq!(recent.0.iter().filter(|c| *c == "c10").count(), 1);
    }

    // Expected values from `src/launcher/placement.test.ts` style maths:
    // centre `left = 340 - 192 x`, `top = 10.1 - 192 y`.
    #[test]
    fn centre_placement_puts_the_anchor_on_the_card_centre() {
        let mascot = info("a", "Heroes", false);
        let placement = place(MascotMode::Center, Some(&mascot), 680.0);
        assert!((placement.left - (340.0 - 96.0)).abs() < 1e-4);
        assert!((placement.top - (10.1 - 172.8)).abs() < 1e-4);
        assert_eq!(placement.size, 192.0);
        assert_eq!(placement.anchor_from_right, None);
    }

    #[test]
    fn sidekick_placement_insets_the_anchor_and_clamps_wide_figures() {
        let mascot = info("a", "Heroes", false);
        let placement = place(MascotMode::Sidekick, Some(&mascot), 680.0);
        // right = max(48 - 48, -9.6) = 0.
        assert!((placement.left - (680.0 - 96.0)).abs() < 1e-4);
        assert!((placement.top - (11.0 - 86.4)).abs() < 1e-4);
        assert_eq!(placement.anchor_from_right, Some(48.0));

        let wide = MascotInfo {
            ground_anchor: Some(Anchor { x: 0.9, y: 1.0 }),
            box_left: Some(0.1),
            ..mascot
        };
        // right = max(48 - 86.4, -9.6) = -9.6: the figure stops at the edge.
        let placement = place(MascotMode::Sidekick, Some(&wide), 680.0);
        assert!((placement.left - (680.0 + 9.6 - 96.0)).abs() < 1e-4);
        assert!((placement.anchor_from_right.expect("sidekick") - (-9.6 + 86.4)).abs() < 1e-4);
    }

    #[test]
    fn a_missing_anchor_is_bottom_centre() {
        let placement = place(MascotMode::Center, None, 680.0);
        assert_eq!(placement.left, 340.0 - 96.0);
        assert!((placement.top - (10.1 - 192.0)).abs() < 1e-4);
    }

    #[test]
    fn mode_comes_from_the_setting() {
        assert_eq!(MascotMode::from_setting(None), MascotMode::Center);
        assert_eq!(
            MascotMode::from_setting(Some("sidekick")),
            MascotMode::Sidekick
        );
        assert_eq!(MascotMode::from_setting(Some("off")), MascotMode::Off);
        assert_eq!(MascotMode::from_setting(Some("bogus")), MascotMode::Center);
    }

    #[test]
    fn file_size_matches_a_retina_srcset() {
        assert_eq!(file_size_for(192.0, 2.0), 384);
        assert_eq!(file_size_for(192.0, 1.0), 192);
        assert_eq!(file_size_for(96.0, 2.0), 192);
        assert_eq!(file_size_for(96.0, 1.0), 96);
        assert_eq!(file_size_for(192.0, 3.0), 384);
    }

    #[test]
    fn the_shipped_export_loads() {
        let resources = torchsnap_platform::macos::resources::MacResources::new();
        let dirs = MascotDirs::from_resources(&resources).expect("the checkout has the export");
        let catalog = MascotCatalog::load(&dirs.derived).expect("the export parses");
        assert!(catalog.all_year.len() > 100);
        let variant = draw(&catalog, true, &RecentCharacters::default(), || 0.5);
        assert!(image_path(&dirs.images, &variant, 384).exists());
    }

    #[test]
    fn the_dirs_come_from_the_resolver_by_name() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let fake = torchsnap_platform::fake::Fake::new();
        assert!(MascotDirs::from_resources(&fake).is_none());
        for sub in ["mascot/images", "mascot/derived"] {
            std::fs::create_dir_all(tmp.path().join(sub)).expect("create dir");
        }
        fake.state().resource_dir = Some(tmp.path().to_owned());
        let dirs = MascotDirs::from_resources(&fake).expect("both directories exist");
        assert_eq!(dirs.images, tmp.path().join("mascot/images"));
        assert_eq!(dirs.derived, tmp.path().join("mascot/derived"));
    }

    #[test]
    fn the_catalog_reads_its_files_from_the_derived_dir() {
        let tmp = tempfile::tempdir().expect("tempdir");
        assert!(
            MascotCatalog::load(tmp.path()).is_err(),
            "no files, no catalog"
        );
        std::fs::write(
            tmp.path().join("mascots.json"),
            r#"{"original": {"character": "snappy", "group": "Heroes", "nsfw": false}}"#,
        )
        .expect("write mascots");
        std::fs::write(
            tmp.path().join("mascot-groups.json"),
            r#"{"Heroes": {"seasonal": false}}"#,
        )
        .expect("write groups");
        let catalog = MascotCatalog::load(tmp.path()).expect("both files parse");
        assert_eq!(catalog.all_year, ["original"]);
    }

    #[test]
    fn an_image_path_names_the_variant_and_size() {
        assert_eq!(
            image_path(Path::new("/res/mascot/images"), "original", 192),
            Path::new("/res/mascot/images/snappy-original-192.webp")
        );
    }
}
