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
mod tests {
    use super::*;

    #[test]
    fn the_running_os_version_is_a_real_macos_version() {
        let (major, _minor, _patch) = MacSystemInfo.os_version().expect("NSProcessInfo answers");

        assert!(major >= 11, "major {major}");
    }

    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the test compares NSProcessInfo with the system's own sw_vers"
    )]
    fn the_running_os_version_agrees_with_sw_vers() {
        let output = std::process::Command::new("/usr/bin/sw_vers")
            .arg("-productVersion")
            .output()
            .expect("sw_vers exists on macOS");
        let text = String::from_utf8(output.stdout).expect("sw_vers prints ASCII");
        let mut parts = text.trim().split('.').map(|part| part.parse::<u32>());
        let expected = (
            parts.next().expect("major").expect("numeric"),
            parts.next().unwrap_or(Ok(0)).expect("numeric"),
            parts.next().unwrap_or(Ok(0)).expect("numeric"),
        );

        assert_eq!(MacSystemInfo.os_version().expect("answers"), expected);
    }

    #[test]
    fn the_locale_is_a_non_empty_language_tag() {
        let locale = MacSystemInfo
            .locale()
            .expect("a Mac has a preferred language");

        assert!(!locale.is_empty());
        assert!(!locale.contains(char::is_whitespace), "{locale}");
    }

    #[test]
    fn the_first_preferred_language_wins() {
        let languages = ["de-DE".to_owned(), "en-US".to_owned()];

        assert_eq!(
            first_preferred_language(&languages).as_deref(),
            Some("de-DE")
        );
    }

    #[test]
    fn no_or_an_empty_preferred_language_is_no_locale() {
        assert_eq!(first_preferred_language(&[]), None);
        assert_eq!(first_preferred_language(&[String::new()]), None);
    }

    #[test]
    fn a_negative_version_component_counts_as_zero() {
        assert_eq!(clamp_component(-1), 0);
        assert_eq!(clamp_component(15), 15);
    }
}
