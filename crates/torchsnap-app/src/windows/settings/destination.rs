// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the settings window can be: the six fixed pages and one page per
//! gadget, with the ids they carry in `OpenRequest::Settings` and in the
//! snapshot.

use crate::ports::gadgets::GadgetDescription;

/// One page of the settings window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
    General,
    Gadgets,
    Appearance,
    Frecency,
    WebsiteMetadata,
    Developer,
    /// The page of the gadget with this id.
    Gadget(String),
}

impl Destination {
    /// The page an id that names none of the others opens.
    pub const FALLBACK: Self = Self::Gadgets;

    /// The start page of a fresh window.
    pub const START: Self = Self::General;

    /// Every page that is not a gadget's, in sidebar order.
    pub const FIXED: [Self; 6] = [
        Self::General,
        Self::Gadgets,
        Self::Appearance,
        Self::Frecency,
        Self::WebsiteMetadata,
        Self::Developer,
    ];

    /// The id a caller names the page by. A gadget's page has the
    /// gadget's id.
    pub fn id(&self) -> &str {
        match self {
            Self::General => "general",
            Self::Gadgets => "gadgets",
            Self::Appearance => "appearance",
            Self::Frecency => "frecency",
            Self::WebsiteMetadata => "website-metadata",
            Self::Developer => "developer",
            Self::Gadget(id) => id,
        }
    }

    /// The page `id` names. An id that is neither a fixed page nor a
    /// listed gadget opens [`Destination::FALLBACK`], since a gadget that
    /// was removed or never existed has no page to show. A fixed page
    /// wins over a gadget that happens to share its id.
    pub fn resolve(id: &str, gadgets: &[GadgetDescription]) -> Self {
        if let Some(fixed) = Self::FIXED.iter().find(|page| page.id() == id) {
            return fixed.clone();
        }
        gadgets
            .iter()
            .find(|gadget| gadget.id == id)
            .map_or(Self::FALLBACK, |gadget| Self::Gadget(gadget.id.clone()))
    }

    /// The sidebar label of a fixed page. A gadget's label is its name.
    pub fn fixed_label(&self) -> Option<&'static str> {
        match self {
            Self::General => Some("General"),
            Self::Gadgets => Some("Gadgets"),
            Self::Appearance => Some("Appearance"),
            Self::Frecency => Some("Frecency"),
            Self::WebsiteMetadata => Some("Website Metadata"),
            Self::Developer => Some("Developer"),
            Self::Gadget(_) => None,
        }
    }

    /// The Heroicon of a fixed page's sidebar item.
    pub fn fixed_icon(&self) -> Option<&'static str> {
        match self {
            Self::General => Some("cog-6-tooth"),
            Self::Gadgets => Some("puzzle-piece"),
            Self::Appearance => Some("paint-brush"),
            Self::Frecency => Some("clock"),
            Self::WebsiteMetadata => Some("globe-alt"),
            Self::Developer => Some("code-bracket"),
            Self::Gadget(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::gadgets::native;

    fn gadgets() -> Vec<GadgetDescription> {
        vec![
            native("calculator", "Calculator"),
            native("general", "Shadows a page"),
        ]
    }

    #[test]
    fn every_fixed_page_resolves_from_its_id() {
        for page in Destination::FIXED {
            assert_eq!(Destination::resolve(page.id(), &[]), page);
        }
    }

    #[test]
    fn the_developer_page_is_the_last_fixed_page() {
        assert_eq!(Destination::FIXED.last(), Some(&Destination::Developer));
        assert_eq!(Destination::Developer.id(), "developer");
        assert_eq!(Destination::Developer.fixed_label(), Some("Developer"));
        assert_eq!(Destination::Developer.fixed_icon(), Some("code-bracket"));
    }

    #[test]
    fn a_listed_gadget_resolves_to_its_page() {
        assert_eq!(
            Destination::resolve("calculator", &gadgets()),
            Destination::Gadget("calculator".into())
        );
    }

    #[test]
    fn an_unknown_id_falls_back_to_the_gadgets_page() {
        assert_eq!(
            Destination::resolve("no-such-page", &gadgets()),
            Destination::Gadgets
        );
        assert_eq!(Destination::resolve("", &gadgets()), Destination::Gadgets);
    }

    #[test]
    fn a_fixed_page_wins_over_a_gadget_with_its_id() {
        assert_eq!(
            Destination::resolve("general", &gadgets()),
            Destination::General
        );
    }

    #[test]
    fn fixed_pages_have_a_label_and_an_icon_and_gadget_pages_neither() {
        for page in Destination::FIXED {
            assert!(page.fixed_label().is_some(), "{page:?}");
            assert!(page.fixed_icon().is_some(), "{page:?}");
        }
        let gadget = Destination::Gadget("calculator".into());
        assert_eq!(gadget.fixed_label(), None);
        assert_eq!(gadget.fixed_icon(), None);
        assert_eq!(gadget.id(), "calculator");
    }
}
