// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The installed apps: the entries of type `Application` that menus show.

use crate::{AppDiscovery, DiscoveredApp, PlatformError, PlatformResult};

use super::DesktopEntries;
use super::keywords::keywords_of;

pub struct DesktopApps {
    entries: DesktopEntries,
}

impl DesktopApps {
    pub fn new(entries: DesktopEntries) -> Self {
        Self { entries }
    }
}

impl AppDiscovery for DesktopApps {
    /// A scan that finds no app is an error, as on macOS: the launcher
    /// would replace its list and delete its icons on an empty success.
    fn applications(&self) -> PlatformResult<Vec<DiscoveredApp>> {
        let languages = self.entries.languages();
        let apps: Vec<DiscoveredApp> = self
            .entries
            .scan()
            .into_iter()
            .filter(|entry| entry.file.type_() == Some("Application") && !entry.file.no_display())
            .filter_map(|entry| {
                let name = entry.file.name(languages)?.into_owned();
                Some(DiscoveredApp {
                    keywords: keywords_of(&entry.file, &name, languages),
                    id: entry.id,
                    name,
                    path: entry.file.path,
                    bundle_id: None,
                })
            })
            .collect();
        if apps.is_empty() {
            return Err(PlatformError::failed(
                "AppDiscovery::applications",
                "the applications folders hold no app",
            ));
        }
        Ok(apps)
    }
}
