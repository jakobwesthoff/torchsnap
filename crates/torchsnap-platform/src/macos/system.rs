// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Locale and OS version.

use objc2_foundation::{NSLocale, NSProcessInfo};

use crate::{PlatformResult, SystemInfo};

pub struct MacSystemInfo;

/// The first entry of `NSLocale.preferredLanguages` is the language the
/// user ranks highest, as a BCP 47 tag such as `de-DE`.
fn first_preferred_language(languages: &[String]) -> Option<String> {
    languages.first().filter(|tag| !tag.is_empty()).cloned()
}

fn clamp_component(component: isize) -> u32 {
    u32::try_from(component).unwrap_or(0)
}

impl SystemInfo for MacSystemInfo {
    fn locale(&self) -> Option<String> {
        let languages: Vec<String> = NSLocale::preferredLanguages()
            .iter()
            .map(|language| language.to_string())
            .collect();
        first_preferred_language(&languages)
    }

    fn os_version(&self) -> PlatformResult<(u32, u32, u32)> {
        let version = NSProcessInfo::processInfo().operatingSystemVersion();
        Ok((
            clamp_component(version.majorVersion),
            clamp_component(version.minorVersion),
            clamp_component(version.patchVersion),
        ))
    }
}

#[cfg(test)]
#[path = "system_tests.rs"]
mod tests;
