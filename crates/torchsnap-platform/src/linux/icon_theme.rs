// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The icon theme the desktop draws app icons from, a [`Watched`] value:
//! `hicolor`, the theme every icon theme falls back to, until the desktop
//! portal's Settings interface answers with GNOME's `icon-theme` setting,
//! and every change of it after that.

use std::thread;

use ashpd::desktop::settings::Settings;
use ashpd::zbus;
use futures_lite::StreamExt as _;

use crate::watched::{Watched, WatchedSetter};

use super::LinuxSession;

/// The theme of the freedesktop icon theme specification that every theme
/// inherits from.
pub const FALLBACK_THEME: &str = "hicolor";

const NAMESPACE: &str = "org.gnome.desktop.interface";
const KEY: &str = "icon-theme";

/// The icon theme of `session`, which a background thread asks the
/// portal for. Without a session bus the value is unavailable at once.
pub fn spawn(session: &LinuxSession) -> Watched<String> {
    let (theme, setter) = Watched::new(FALLBACK_THEME.to_owned());
    let Some(address) = session.session_bus.clone() else {
        setter.unavailable();
        return theme;
    };
    let spawned = thread::Builder::new()
        .name("torchsnap-icon-theme".into())
        .spawn(move || {
            if let Err(error) = async_io::block_on(follow(&address, &setter)) {
                log::info!(theme = FALLBACK_THEME, reason:% = format_args!("{error:#}"); "Kept the icon theme {FALLBACK_THEME}: {error:#}");
                setter.unavailable();
            }
        });
    if let Err(error) = spawned {
        log::warn!(reason:% = error; "Could not start the thread that reads the icon theme: {error}");
    }
    theme
}

/// Reads the theme, then sets each change until the portal goes away.
/// Fails when the portal, its Settings interface or the key is missing.
async fn follow(address: &str, setter: &WatchedSetter<String>) -> anyhow::Result<()> {
    use anyhow::Context as _;

    let connection = zbus::connection::Builder::address(address)
        .context("read the session bus address")?
        .build()
        .await
        .context("connect to the session bus")?;
    let settings = Settings::with_connection(connection)
        .await
        .context("reach the portal's Settings interface")?;
    // Subscribed before the read, so a change between the two is not lost.
    let mut changes = settings
        .receive_setting_changed_with_args::<String>(NAMESPACE, KEY)
        .await
        .context("follow the icon theme")?;
    let theme: String = settings
        .read(NAMESPACE, KEY)
        .await
        .context("read the icon theme")?;
    setter.deliver(theme);

    while let Some(change) = changes.next().await {
        match change {
            Ok(theme) => setter.deliver(theme),
            Err(error) => {
                log::warn!(reason:% = error; "Ignored an icon theme of the portal that is no text: {error}")
            }
        }
    }
    log::debug!("Stopped following the icon theme: the portal stopped sending changes");
    Ok(())
}

#[cfg(test)]
#[path = "icon_theme_tests.rs"]
mod tests;
