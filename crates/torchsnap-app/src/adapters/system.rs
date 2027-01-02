// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The platform's answers to the questions core asks of the system, other
//! than the discoveries and the clipboard: where an application lives and
//! what its icon looks like, and which system actions exist and starting
//! one. The first implements core's `AppLookup` over the services of
//! `torchsnap-platform`, the second backs the app's `SystemServices`.

use std::path::Path;
use std::sync::Arc;

use anyhow::Context as _;
use image::DynamicImage;
use tokio::sync::oneshot;
use torchsnap_base::error::{Cause, Chain};
use torchsnap_gadget_manifest::permissions::SystemAction;
use torchsnap_gadget_services::host_api::host::HostError;
use torchsnap_gadget_services::images::icons::AppLookup;
use torchsnap_platform::{
    ApplicationLookup, DarkMode, DiscDrive, Features, IconImage, Icons, Platform, PlatformResult,
    ScreenSaver, Trash, UserSession,
};

/// The side in pixels the platform is asked to draw an icon at: the size
/// core's icon cache stores icons at (`TARGET_SIZE` in
/// `icons/icon_processing.rs`).
pub(super) const ICON_SIZE: u32 = 256;

/// The picture in the PNG the platform drew as the icon of `path`.
pub(super) fn decode_icon(png: &[u8], path: &Path) -> anyhow::Result<DynamicImage> {
    image::load_from_memory(png).with_context(|| format!("decode the icon of {}", path.display()))
}

/// The platform's icon for `path` as a picture, for an icon that must be
/// one: a template icon has no colours of its own to show.
fn file_icon(icons: &dyn Icons, path: &Path) -> anyhow::Result<DynamicImage> {
    match icons
        .file_icon(path, ICON_SIZE)
        .with_context(|| format!("draw the icon of {}", path.display()))?
    {
        IconImage::Png(png) => decode_icon(&png, path),
        IconImage::TemplateIcon(svg) => anyhow::bail!(
            "the icon of {} is the template icon {}, which is no picture",
            path.display(),
            svg.display()
        ),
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
        match self.applications.path_for_identifier(identifier) {
            Ok(path) => path.map(|path| path.to_string_lossy().into_owned()),
            Err(error) => {
                log::debug!(application:% = identifier, reason:% = error; "Could not look up the application {identifier}: {error}");
                None
            }
        }
    }

    fn icon_for_path(&self, path: &str) -> anyhow::Result<Option<DynamicImage>> {
        file_icon(self.icons.as_ref(), Path::new(path)).map(Some)
    }

    fn icon_theme(&self) -> Option<String> {
        self.icons.icon_theme()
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

    /// The actions this platform has, in the order of [`SystemAction::ALL`].
    pub fn offered(&self) -> Vec<SystemAction> {
        let features = self.features;
        SystemAction::ALL
            .into_iter()
            .filter(|action| match action {
                SystemAction::LockScreen => features.lock_screen,
                SystemAction::Sleep => features.sleep,
                SystemAction::Restart => features.restart,
                SystemAction::ShutDown => features.shut_down,
                SystemAction::LogOut => features.log_out,
                SystemAction::EmptyTrash => features.trash,
                SystemAction::StartScreenSaver => features.screen_saver,
                SystemAction::EjectDisc => features.disc_drive,
            })
            .collect()
    }

    /// Runs `action` and answers once the system took it on. The system may
    /// wait for the user's consent for any length of time, so the work has a
    /// thread of its own: the runtime's blocking pool would hold up a quit.
    pub fn start(&self, action: SystemAction) -> oneshot::Receiver<Result<(), HostError>> {
        on_a_thread(action.name(), HostError::SystemAction, self.work(action))
    }

    /// Whether dark mode is on, `None` where the platform has none. A read
    /// that fails is logged and answers `None` too.
    pub fn dark_mode(&self) -> Option<bool> {
        if !self.features.dark_mode {
            return None;
        }
        self.dark_mode
            .is_enabled()
            .inspect_err(|error| log::warn!(reason:% = Chain(error); "Could not read the dark mode: {}", Chain(error)))
            .ok()
    }

    /// Turns dark mode on or off, as [`Self::start`] runs an action.
    pub fn start_set_dark_mode(&self, enabled: bool) -> oneshot::Receiver<Result<(), HostError>> {
        let dark_mode = Arc::clone(&self.dark_mode);
        on_a_thread(
            "dark-mode",
            HostError::DarkMode,
            Box::new(move || dark_mode.set_enabled(enabled)),
        )
    }

    /// The call of the platform service that `action` is.
    fn work(&self, action: SystemAction) -> PlatformWork {
        let session = Arc::clone(&self.session);
        match action {
            SystemAction::LockScreen => Box::new(move || session.lock_screen()),
            SystemAction::Sleep => Box::new(move || session.sleep()),
            SystemAction::Restart => Box::new(move || session.restart()),
            SystemAction::ShutDown => Box::new(move || session.shut_down()),
            SystemAction::LogOut => Box::new(move || session.log_out()),
            SystemAction::EmptyTrash => {
                let trash = Arc::clone(&self.trash);
                Box::new(move || trash.empty())
            }
            SystemAction::StartScreenSaver => {
                let screen_saver = Arc::clone(&self.screen_saver);
                Box::new(move || screen_saver.start())
            }
            SystemAction::EjectDisc => {
                let disc_drive = Arc::clone(&self.disc_drive);
                Box::new(move || disc_drive.eject())
            }
        }
    }
}

type PlatformWork = Box<dyn FnOnce() -> PlatformResult<()> + Send>;

/// Runs `work`, which `name` stands for in the log, on a thread of its own and
/// answers with its outcome. The cause of a failure arrives in `wrap`.
fn on_a_thread(
    name: &'static str,
    wrap: fn(Cause) -> HostError,
    work: PlatformWork,
) -> oneshot::Receiver<Result<(), HostError>> {
    let (answer, receiver) = oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("torchsnap-system-action".to_owned())
        .spawn(move || {
            // The launcher shows the cause. The operation is a name of our
            // code, which only the log needs.
            let outcome = work().map_err(|error| {
                log::warn!(task:% = name, reason:% = Chain(&error); "Could not run {name}: {}", Chain(&error));
                wrap(error.into_cause())
            });
            torchsnap_base::best_effort::discard(
                answer.send(outcome),
                "the gadget may have stopped waiting",
            );
        });
    // The closure that held the sender is gone with a failed spawn, so
    // the receiver reports that no answer comes.
    if let Err(error) = spawned {
        log::error!(task:% = name, reason:% = error; "Could not start a thread for {}: {error}", name);
    }
    receiver
}

#[cfg(test)]
#[path = "system_tests.rs"]
mod tests;
