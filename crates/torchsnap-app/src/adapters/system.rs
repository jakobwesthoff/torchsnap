// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The platform's answers to the questions core asks of the system, other
//! than the discoveries and the clipboard: where an application lives and
//! what its icon looks like, and which system actions exist and running
//! them. Core defines the traits (`AppLookup`, `SystemActions`) and this
//! module implements them over the services of `torchsnap-platform`.

use std::path::Path;
use std::sync::Arc;

use image::DynamicImage;
use tokio::sync::oneshot;
use torchsnap_builtin_gadgets::ports::system_actions::{SystemAction, SystemActions};
use torchsnap_gadget_manifest::permissions::SystemAction as HostAction;
use torchsnap_gadget_services::host_api::host::HostError;
use torchsnap_gadget_services::images::icons::AppLookup;
use torchsnap_platform::{
    ApplicationLookup, DarkMode, DiscDrive, Features, Icons, Platform, PlatformResult, ScreenSaver,
    Trash, UserSession,
};

use super::discovery::file_icon;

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

/// The actions of the computer, over the services whose feature this
/// platform has.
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

    /// The actions this platform has, in the order of [`HostAction::ALL`].
    pub fn offered(&self) -> Vec<HostAction> {
        let features = self.features;
        HostAction::ALL
            .into_iter()
            .filter(|action| match action {
                HostAction::LockScreen => features.lock_screen,
                HostAction::Sleep => features.sleep,
                HostAction::Restart => features.restart,
                HostAction::ShutDown => features.shut_down,
                HostAction::LogOut => features.log_out,
                HostAction::ToggleDarkMode => features.dark_mode,
                HostAction::EmptyTrash => features.trash,
                HostAction::StartScreenSaver => features.screen_saver,
                HostAction::EjectDisc => features.disc_drive,
            })
            .collect()
    }

    /// Runs `action` and answers once the system took it on. The system may
    /// wait for the user's consent for any length of time, so the work has a
    /// thread of its own: the runtime's blocking pool would hold up a quit.
    pub fn start(&self, action: HostAction) -> oneshot::Receiver<Result<(), HostError>> {
        let work = self.work(action);
        let (answer, receiver) = oneshot::channel();
        let spawned = std::thread::Builder::new()
            .name("torchsnap-system-action".to_owned())
            .spawn(move || {
                let outcome = work().map_err(|error| HostError::SystemAction(error.into()));
                torchsnap_base::best_effort::discard(
                    answer.send(outcome),
                    "the gadget may have stopped waiting",
                );
            });
        // The closure that held the sender is gone with a failed spawn, so
        // the receiver reports that no answer comes.
        if let Err(error) = spawned {
            log::error!("cannot start a thread for {}: {error}", action.name());
        }
        receiver
    }

    /// The call of the platform service that `action` is.
    fn work(&self, action: HostAction) -> Box<dyn FnOnce() -> PlatformResult<()> + Send> {
        let session = Arc::clone(&self.session);
        match action {
            HostAction::LockScreen => Box::new(move || session.lock_screen()),
            HostAction::Sleep => Box::new(move || session.sleep()),
            HostAction::Restart => Box::new(move || session.restart()),
            HostAction::ShutDown => Box::new(move || session.shut_down()),
            HostAction::LogOut => Box::new(move || session.log_out()),
            HostAction::ToggleDarkMode => {
                let dark_mode = Arc::clone(&self.dark_mode);
                Box::new(move || dark_mode.toggle())
            }
            HostAction::EmptyTrash => {
                let trash = Arc::clone(&self.trash);
                Box::new(move || trash.empty())
            }
            HostAction::StartScreenSaver => {
                let screen_saver = Arc::clone(&self.screen_saver);
                Box::new(move || screen_saver.start())
            }
            HostAction::EjectDisc => {
                let disc_drive = Arc::clone(&self.disc_drive);
                Box::new(move || disc_drive.eject())
            }
        }
    }
}

impl SystemActions for PlatformSystemActions {
    fn available(&self) -> Vec<SystemAction> {
        self.offered().into_iter().map(native_action).collect()
    }

    fn run(&self, action: SystemAction) -> anyhow::Result<()> {
        let action = HostAction::ALL
            .into_iter()
            .find(|&host| native_action(host) == action)
            .expect("every native action has a host action");
        self.work(action)().map_err(anyhow::Error::new)
    }
}

fn native_action(action: HostAction) -> SystemAction {
    match action {
        HostAction::LockScreen => SystemAction::LockScreen,
        HostAction::Sleep => SystemAction::Sleep,
        HostAction::Restart => SystemAction::Restart,
        HostAction::ShutDown => SystemAction::ShutDown,
        HostAction::LogOut => SystemAction::LogOut,
        HostAction::ToggleDarkMode => SystemAction::ToggleDarkMode,
        HostAction::EmptyTrash => SystemAction::EmptyTrash,
        HostAction::StartScreenSaver => SystemAction::StartScreenSaver,
        HostAction::EjectDisc => SystemAction::EjectDisc,
    }
}

#[cfg(test)]
#[path = "system_tests.rs"]
mod tests;
