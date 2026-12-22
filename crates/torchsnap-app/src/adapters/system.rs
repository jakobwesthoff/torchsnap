// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The platform's answers to the questions core asks of the system, other
//! than the discoveries: the clipboard of the clipboard history, where
//! an application lives and what its icon looks like, and which system
//! actions exist and running them. Core defines the traits
//! (`SystemClipboard`, `AppLookup`, `SystemActions`) and this module
//! implements them over the services of `torchsnap-platform`.

use std::path::Path;
use std::sync::Arc;

use image::DynamicImage;
use torchsnap_builtin_gadgets::ports::clipboard::SystemClipboard;
use torchsnap_builtin_gadgets::ports::system_actions::{SystemAction, SystemActions};
use torchsnap_gadget_services::images::icons::AppLookup;
use torchsnap_platform::{
    ApplicationLookup, ClipContent, Clipboard, DarkMode, DiscDrive, Features, Icons, OnChange,
    Platform, ScreenSaver, Trash, UserSession, WatchHandle, WriteMarks,
};

use super::discovery::file_icon;

/// The system clipboard of the clipboard gadget.
pub struct PlatformClipboard(pub Arc<dyn Clipboard>);

impl SystemClipboard for PlatformClipboard {
    fn watch(&self, on_change: OnChange) -> anyhow::Result<WatchHandle> {
        Ok(self.0.watch(on_change)?)
    }

    fn write(&self, contents: Vec<ClipContent>, marks: &WriteMarks) -> anyhow::Result<()> {
        Ok(self.0.write(contents, marks)?)
    }
}

/// The application lookup of core's icon cache: LaunchServices for the
/// location, the icon Finder draws for the picture.
pub struct PlatformAppLookup {
    applications: Arc<dyn ApplicationLookup>,
    icons: Arc<dyn Icons>,
}

impl PlatformAppLookup {
    pub fn new(applications: Arc<dyn ApplicationLookup>, icons: Arc<dyn Icons>) -> Self {
        Self {
            applications,
            icons,
        }
    }
}

impl AppLookup for PlatformAppLookup {
    fn path_for_identifier(&self, identifier: &str) -> Option<String> {
        match self.applications.path_for_bundle_identifier(identifier) {
            Ok(path) => path.map(|path| path.to_string_lossy().into_owned()),
            Err(error) => {
                log::debug!("cannot look up the application {identifier}: {error}");
                None
            }
        }
    }

    fn icon_for_path(&self, path: &str) -> anyhow::Result<Option<DynamicImage>> {
        file_icon(self.icons.as_ref(), Path::new(path)).map(Some)
    }
}

/// The system actions of the system commands gadget: the actions of each
/// service whose feature this platform has.
pub struct PlatformSystemActions {
    features: Features,
    session: Arc<dyn UserSession>,
    dark_mode: Arc<dyn DarkMode>,
    trash: Arc<dyn Trash>,
    screen_saver: Arc<dyn ScreenSaver>,
    disc_drive: Arc<dyn DiscDrive>,
}

impl PlatformSystemActions {
    pub fn new(platform: &Platform) -> Self {
        Self {
            features: platform.features,
            session: Arc::clone(&platform.session),
            dark_mode: Arc::clone(&platform.dark_mode),
            trash: Arc::clone(&platform.trash),
            screen_saver: Arc::clone(&platform.screen_saver),
            disc_drive: Arc::clone(&platform.disc_drive),
        }
    }
}

impl SystemActions for PlatformSystemActions {
    fn available(&self) -> Vec<SystemAction> {
        let features = self.features;
        let mut actions = Vec::new();
        if features.user_session {
            actions.extend([
                SystemAction::LockScreen,
                SystemAction::Sleep,
                SystemAction::Restart,
                SystemAction::ShutDown,
                SystemAction::LogOut,
            ]);
        }
        let others = [
            (features.dark_mode, SystemAction::ToggleDarkMode),
            (features.trash, SystemAction::EmptyTrash),
            (features.screen_saver, SystemAction::StartScreenSaver),
            (features.disc_drive, SystemAction::EjectDisc),
        ];
        actions.extend(
            others
                .into_iter()
                .filter_map(|(exists, action)| exists.then_some(action)),
        );
        actions
    }

    fn run(&self, action: SystemAction) -> anyhow::Result<()> {
        let result = match action {
            SystemAction::LockScreen => self.session.lock_screen(),
            SystemAction::Sleep => self.session.sleep(),
            SystemAction::Restart => self.session.restart(),
            SystemAction::ShutDown => self.session.shut_down(),
            SystemAction::LogOut => self.session.log_out(),
            SystemAction::ToggleDarkMode => self.dark_mode.toggle(),
            SystemAction::EmptyTrash => self.trash.empty(),
            SystemAction::StartScreenSaver => self.screen_saver.start(),
            SystemAction::EjectDisc => self.disc_drive.eject(),
        };
        result.map_err(anyhow::Error::new)
    }
}

#[cfg(test)]
#[path = "system_tests.rs"]
mod tests;
