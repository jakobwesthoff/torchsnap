// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The names of the shipped files the app looks up at run time, with the
//! place of each in the bundle and in the checkout.

/// A file or directory below `Contents/Resources` that the app reads.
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
}

impl ResourceName {
    pub const ALL: [ResourceName; 3] = [Self::Mascots, Self::Gadgets, Self::Acknowledgements];

    /// The place below `Contents/Resources`, as `tools/bundle-app` copies it
    /// (`packaging/macos/resources.manifest`).
    pub const fn bundle_path(self) -> &'static str {
        match self {
            Self::Mascots => "mascots.pack",
            Self::Gadgets => "gadgets",
            Self::Acknowledgements => "ACKNOWLEDGEMENTS.txt",
        }
    }

    /// The place below the repository root in a checkout. Debug builds read
    /// the mascot files from there without building a pack.
    pub const fn checkout_path(self) -> &'static str {
        match self {
            Self::Mascots => "assets/mascot",
            Self::Gadgets => "target/bundled-gadgets",
            Self::Acknowledgements => "THIRD-PARTY-NOTICES",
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
mod tests {
    use super::*;

    #[test]
    fn required_resources_equal_the_packaging_list() {
        let file = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../packaging/macos/required-resources.txt"
        ))
        .expect("the packaging list exists in the checkout");
        let listed: Vec<&str> = file
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect();
        assert_eq!(listed, REQUIRED_RESOURCES);
    }

    #[test]
    fn every_name_is_required_by_the_bundle_check() {
        for name in ResourceName::ALL {
            let covered = REQUIRED_RESOURCES.iter().any(|required| {
                required.trim_end_matches('/') == name.bundle_path()
                    || required.starts_with(&format!("{}/", name.bundle_path()))
            });
            assert!(covered, "{name:?} is not in REQUIRED_RESOURCES");
        }
    }

    #[test]
    fn bundle_paths_equal_the_destinations_of_the_manifest() {
        let manifest = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../packaging/macos/resources.manifest"
        ))
        .expect("the manifest exists in the checkout");
        for name in ResourceName::ALL {
            let has_line = manifest
                .lines()
                .filter(|line| !line.starts_with('#'))
                .filter_map(|line| line.split_whitespace().nth(1))
                .any(|destination| {
                    // A directory is the destination itself, a single file lands
                    // below it.
                    destination == name.bundle_path()
                        || destination.starts_with(&format!("{}/", name.bundle_path()))
                });
            assert!(
                has_line,
                "{name:?} has no destination in resources.manifest"
            );
        }
    }
}
