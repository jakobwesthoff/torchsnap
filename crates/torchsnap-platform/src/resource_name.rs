// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The names of the shipped files the app looks up at run time, with the
//! place of each in the bundle and in the checkout.

/// A file or directory below the resource directory that the app reads:
/// `Contents/Resources` on macOS, `share/torchsnap` on Linux, both with
/// the same names (ADR 78).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceName {
    /// The mascot set: the pack `mascots.pack` in a bundle, the directory
    /// `assets/mascot/` in a checkout. `MascotStore` opens either.
    Mascots,
    /// The bundled gadget archives.
    Gadgets,
    /// The text file Settings opens as "Acknowledgements": every notice
    /// and licence text of the bundle in one file. A checkout has only
    /// `THIRD-PARTY-NOTICES`, the part of it a developer can read there.
    Acknowledgements,
    /// The colour emoji font of a Linux install, a file `fonts/TorchsnapEmoji.ttf`
    /// in the resource directory and `assets/fonts/TorchsnapEmoji.ttf` in a
    /// checkout. A macOS bundle does not ship it, so it is not in [`Self::ALL`].
    EmojiFont,
}

impl ResourceName {
    /// The names every install ships, which the macOS bundle check lists.
    pub const ALL: [ResourceName; 3] = [Self::Mascots, Self::Gadgets, Self::Acknowledgements];

    /// The place below the resource directory, as `tools/bundle-app` copies
    /// it into `Contents/Resources` (`packaging/macos/resources.manifest`).
    pub const fn bundle_path(self) -> &'static str {
        match self {
            Self::Mascots => "mascots.pack",
            Self::Gadgets => "gadgets",
            Self::Acknowledgements => "ACKNOWLEDGEMENTS.txt",
            Self::EmojiFont => "fonts/TorchsnapEmoji.ttf",
        }
    }

    /// The place below the repository root in a checkout. Debug builds read
    /// the mascot files from there without building a pack.
    pub const fn checkout_path(self) -> &'static str {
        match self {
            Self::Mascots => "assets/mascot",
            Self::Gadgets => "target/bundled-gadgets",
            Self::Acknowledgements => "THIRD-PARTY-NOTICES",
            Self::EmojiFont => "assets/fonts/TorchsnapEmoji.ttf",
        }
    }
}

/// Every path below `Contents/Resources` the app depends on. Equal to
/// `packaging/macos/required-resources.txt`, which `tools/verify-bundle`
/// checks against a built bundle.
pub const REQUIRED_RESOURCES: &[&str] = &[
    "icon.icns",
    "Assets.car",
    "gadget-document.icns",
    "gadgets/",
    "mascots.pack",
    "licenses/Inter-OFL.txt",
    "licenses/GeistMono-OFL.txt",
    "licenses/Heroicons-MIT.txt",
    "licenses/Rust-crates.txt",
    "THIRD-PARTY-NOTICES",
    "ACKNOWLEDGEMENTS.txt",
];

#[cfg(test)]
#[path = "resource_name_tests.rs"]
mod tests;
