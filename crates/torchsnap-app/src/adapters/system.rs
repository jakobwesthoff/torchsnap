// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The platform's answers to the questions core asks of the system, other
//! than the discoveries: what the pasteboard says about its content, where
//! an application lives and what its icon looks like, and which system
//! actions exist and running them. Core defines the traits
//! (`ClipboardOrigin`, `AppLookup`, `SystemActions`) and this module
//! implements them over the services of `torchsnap-platform`.

use std::path::Path;
use std::sync::Arc;

use image::DynamicImage;
use torchsnap_builtin_gadgets::ports::clipboard::ClipboardOrigin;
use torchsnap_builtin_gadgets::ports::system_actions::{SystemAction, SystemActions};
use torchsnap_gadget_services::images::icons::AppLookup;
use torchsnap_platform::{
    ApplicationLookup, Clipboard, DarkMode, DiscDrive, Features, Icons, Platform, ScreenSaver,
    Trash, UserSession,
};

use super::discovery::file_icon;

/// The pasteboard type that password managers and other apps set on
/// sensitive content, which the clipboard gadget must not record.
const CONCEALED_TYPE: &str = "org.nspasteboard.ConcealedType";

/// The pasteboard type Torchsnap's own paste-back adds to what it writes,
/// so the watcher recognizes the change as its own.
const SELF_WRITE_TYPE: &str = "app.torchsnap.clipboard-self-write";

/// The pasteboard introspection of the clipboard gadget.
pub struct PasteboardMarks {
    clipboard: Arc<dyn Clipboard>,
}

impl PasteboardMarks {
    pub fn new(clipboard: Arc<dyn Clipboard>) -> Self {
        Self { clipboard }
    }

    /// Whether the pasteboard offers `type_name`. A pasteboard that cannot
    /// say counts as not offering it, so the watcher records the change.
    fn offers(&self, type_name: &str) -> bool {
        self.clipboard.has_type(type_name).unwrap_or_else(|error| {
            log::debug!("cannot read the pasteboard types: {error}");
            false
        })
    }
}

impl ClipboardOrigin for PasteboardMarks {
    fn is_sensitive(&self) -> bool {
        self.offers(CONCEALED_TYPE)
    }

    fn is_self_written(&self) -> bool {
        self.offers(SELF_WRITE_TYPE)
    }

    fn ownership_marker_type(&self) -> Option<&str> {
        Some(SELF_WRITE_TYPE)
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
