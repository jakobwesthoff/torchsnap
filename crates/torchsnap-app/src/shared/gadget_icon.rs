// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's icon, for the sidebar and the Gadgets page.

use torchsnap_core::wasm::manifest::GadgetIcon;
use torchsnap_ui::assets::HeroIconAssets;
use torchsnap_ui::icon::Icon;

use crate::ports::gadgets::GadgetIconRef;

/// Which picture a gadget's icon names.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Picture<'a> {
    /// A Heroicon by its bare name, such as `puzzle-piece`.
    Hero(&'a str),
    /// No picture the app can draw.
    Fallback,
}

fn picture(icon: &GadgetIconRef) -> Picture<'_> {
    match icon {
        GadgetIconRef::Iconify(name) => match name.strip_prefix("heroicons:") {
            Some(hero) => Picture::Hero(hero),
            None => Picture::Fallback,
        },
        GadgetIconRef::Manifest(GadgetIcon::HeroIcon(name)) => Picture::Hero(name),
        // The image sits inside the gadget's archive, which the gadgets
        // port gives no way to read. Until it does, the gadget shows the
        // fallback icon.
        GadgetIconRef::Manifest(GadgetIcon::Asset(_)) => Picture::Fallback,
    }
}

/// The icon of `icon`, at the default size.
pub fn gadget_icon(assets: &HeroIconAssets, icon: &GadgetIconRef) -> Icon {
    match picture(icon) {
        Picture::Hero(name) => Icon::hero(assets, name),
        Picture::Fallback => Icon::fallback(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_native_gadgets_iconify_name_names_a_heroicon() {
        let icon = GadgetIconRef::Iconify("heroicons:cog-8-tooth");
        assert_eq!(picture(&icon), Picture::Hero("cog-8-tooth"));
    }

    #[test]
    fn an_iconify_name_of_another_set_has_no_picture() {
        let icon = GadgetIconRef::Iconify("mdi:cog");
        assert_eq!(picture(&icon), Picture::Fallback);
    }

    #[test]
    fn a_manifests_heroicon_names_a_heroicon() {
        let icon = GadgetIconRef::Manifest(GadgetIcon::HeroIcon("calculator".to_owned()));
        assert_eq!(picture(&icon), Picture::Hero("calculator"));
    }

    #[test]
    fn a_manifests_image_asset_shows_the_fallback_until_the_port_reads_it() {
        let icon = GadgetIconRef::Manifest(GadgetIcon::Asset("assets/icon.webp".to_owned()));
        assert_eq!(picture(&icon), Picture::Fallback);
    }
}
