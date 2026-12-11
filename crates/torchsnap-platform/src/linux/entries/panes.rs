// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panes of the desktop's settings app: entries whose `Categories`
//! name the desktop's settings panel category. GNOME's panes carry
//! `NoDisplay=true`, as only Settings shows them, so `NoDisplay` does not
//! count here. A pane opens like an app, by starting its `.desktop` file:
//! `gnome-display-panel.desktop` runs `gnome-control-center display`, and
//! an open Settings window switches to that pane.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use crate::{AppLauncher, OpenLimit, PlatformError, PlatformResult, SettingsPane, SystemSettings};

use super::DesktopEntries;
use super::keywords::keywords_of;

/// The categories that make an entry a settings pane: GNOME's, the first
/// desktop Torchsnap supports.
const PANE_CATEGORIES: &[&str] = &["X-GNOME-Settings-Panel"];

pub struct DesktopPanes {
    entries: DesktopEntries,
    launcher: Arc<dyn AppLauncher>,
    /// The `.desktop` file of each pane the last `panes()` listed, by id.
    files: Mutex<HashMap<String, PathBuf>>,
}

impl DesktopPanes {
    pub fn new(entries: DesktopEntries, launcher: Arc<dyn AppLauncher>) -> Self {
        Self {
            entries,
            launcher,
            files: Mutex::new(HashMap::new()),
        }
    }
}

impl SystemSettings for DesktopPanes {
    /// A session without panes, such as one of a desktop other than
    /// GNOME, has an empty list.
    fn panes(&self) -> PlatformResult<Vec<SettingsPane>> {
        let languages = self.entries.languages();
        let panes: Vec<SettingsPane> = self
            .entries
            .scan()
            .into_iter()
            .filter(|entry| {
                entry.file.categories().is_some_and(|categories| {
                    categories
                        .iter()
                        .any(|category| PANE_CATEGORIES.contains(category))
                })
            })
            .filter_map(|entry| {
                let name = entry.file.name(languages)?.into_owned();
                Some(SettingsPane {
                    keywords: keywords_of(&entry.file, &name, languages),
                    id: entry.id,
                    name,
                    icon_source: entry.file.path,
                })
            })
            .collect();
        *self.files.lock().unwrap_or_else(PoisonError::into_inner) = panes
            .iter()
            .map(|pane| (pane.id.clone(), pane.icon_source.clone()))
            .collect();
        Ok(panes)
    }

    fn open(&self, pane_id: &str, limit: &OpenLimit) -> PlatformResult<()> {
        let file = self
            .files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(pane_id)
            .cloned()
            .ok_or_else(|| {
                PlatformError::failed(
                    "SystemSettings::open",
                    format!("no settings pane `{pane_id}` was listed"),
                )
            })?;
        self.launcher.launch(&file, limit)
    }
}
