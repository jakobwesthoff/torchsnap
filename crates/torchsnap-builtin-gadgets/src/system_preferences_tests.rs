// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::platform::settings_discovery::SettingsDiscoveryError;
use std::sync::Mutex;
use std::time::Instant;
use torchsnap_host_api::host::HostError;

use torchsnap_caps::OpenerCap;
use torchsnap_host_api::commands::types::Action;

#[test]
fn pane_opens_on_enter() {
    let actions = pane_actions("com.apple.Wi-Fi-Settings.extension");
    assert_eq!(
        actions.primary,
        Some(Action::labeled(
            "Open",
            Command::OpenPane("com.apple.Wi-Fi-Settings.extension".into())
        ))
    );
    assert_eq!(actions.iter().count(), 1);
}

/// Discovery stand-in: every pane opens as `fake:<id>` unless it
/// is told to fail.
struct FakeDiscovery {
    opens: bool,
}

impl SettingsDiscovery for FakeDiscovery {
    fn discover(&self) -> Result<Vec<SettingsPane>, SettingsDiscoveryError> {
        Ok(Vec::new())
    }

    fn icon(
        &self,
        _source: &std::path::Path,
    ) -> Result<Option<image::DynamicImage>, SettingsDiscoveryError> {
        Ok(None)
    }

    fn pane_url(&self, pane_id: &str) -> Result<String, SettingsDiscoveryError> {
        if self.opens {
            Ok(format!("fake:{pane_id}"))
        } else {
            Err(SettingsDiscoveryError::PaneUrl(
                format!("cannot open {pane_id}").into(),
            ))
        }
    }
}

/// A gadget whose opener records the URLs it is asked to open.
fn gadget_with(discovery: FakeDiscovery) -> (SystemPreferencesGadget, Arc<Mutex<Vec<String>>>) {
    let opened = Arc::new(Mutex::new(Vec::new()));
    let recorder = Arc::clone(&opened);
    let opener = OpenerCap::from_closures(
        OpenerPermissions {
            schemes: vec!["*".into()],
            open_path: false,
            reveal_path: false,
        },
        Box::new(move |url: &str, _: &torchsnap_host_api::host::OpenLimit| {
            recorder
                .lock()
                .expect("recorder not poisoned")
                .push(url.to_string());
            Ok(())
        }),
        Box::new(|_, _| Err(HostError::OpenPath("open_path unused".into()))),
        Box::new(|_, _| Err(HostError::RevealPath("reveal_path unused".into()))),
    );
    let caps = ProvisionedCaps {
        opener: Some(Arc::new(opener)),
        http: None,
        filesystem: None,
        command: None,
        clipboard: None,
        sql_storage: None,
        website_metadata: None,
        icon_cache: None,
        settings: None,
        frecency: None,
        path_resolver: None,
    };
    (
        SystemPreferencesGadget::new(Arc::new(caps), discovery),
        opened,
    )
}

#[test]
fn executing_opens_the_url_the_platform_names() {
    let (gadget, opened) = gadget_with(FakeDiscovery { opens: true });

    let outcome = gadget
        .execute(Command::OpenPane("network".into()))
        .expect("the pane opens");

    assert_eq!(outcome, NativeOutcome::dismiss());
    assert_eq!(
        *opened.lock().expect("recorder not poisoned"),
        ["fake:network"]
    );
}

#[test]
fn a_pane_waits_for_the_system_at_most_open_wait() {
    let limits = Arc::new(Mutex::new(Vec::new()));
    let keep = Arc::clone(&limits);
    let opener = OpenerCap::from_closures(
        OpenerPermissions {
            schemes: vec!["*".into()],
            open_path: false,
            reveal_path: false,
        },
        Box::new(move |_: &str, limit: &OpenLimit| {
            keep.lock()
                .expect("the limits are not poisoned")
                .push(limit.clone());
            Ok(())
        }),
        Box::new(|_, _| Err(HostError::OpenPath("open_path unused".into()))),
        Box::new(|_, _| Err(HostError::RevealPath("reveal_path unused".into()))),
    );
    let caps = ProvisionedCaps {
        opener: Some(Arc::new(opener)),
        http: None,
        filesystem: None,
        command: None,
        clipboard: None,
        sql_storage: None,
        website_metadata: None,
        icon_cache: None,
        settings: None,
        frecency: None,
        path_resolver: None,
    };
    let gadget = SystemPreferencesGadget::new(Arc::new(caps), FakeDiscovery { opens: true });

    let before = Instant::now();
    gadget
        .execute(Command::OpenPane("network".into()))
        .expect("the pane opens");
    let after = Instant::now();

    let limits = limits.lock().expect("the limits are not poisoned");
    assert_eq!(limits.len(), 1, "one open reached the opener");
    assert!(limits[0].cancel.is_none(), "nothing cancels the open");
    let deadline = limits[0].deadline.expect("the open has a deadline");
    assert!(
        before + OPEN_WAIT <= deadline && deadline <= after + OPEN_WAIT,
        "the deadline is OPEN_WAIT after the call"
    );
}

#[test]
fn a_pane_the_platform_cannot_open_fails_without_opening_anything() {
    let (gadget, opened) = gadget_with(FakeDiscovery { opens: false });

    let error = gadget
        .execute(Command::OpenPane("network".into()))
        .expect_err("the platform refuses the pane");

    assert!(format!("{error:#}").contains("cannot open network"));
    assert!(opened.lock().expect("recorder not poisoned").is_empty());
}

#[test]
fn a_refused_open_names_the_step_and_shows_what_the_host_reported() {
    let opener = OpenerCap::from_closures(
        OpenerPermissions {
            schemes: vec!["*".into()],
            open_path: false,
            reveal_path: false,
        },
        Box::new(|_, _| Err(HostError::OpenUrl("no handler".into()))),
        Box::new(|_, _| Ok(())),
        Box::new(|_, _| Ok(())),
    );
    let caps = ProvisionedCaps {
        opener: Some(Arc::new(opener)),
        http: None,
        filesystem: None,
        command: None,
        clipboard: None,
        sql_storage: None,
        website_metadata: None,
        icon_cache: None,
        settings: None,
        frecency: None,
        path_resolver: None,
    };
    let gadget = SystemPreferencesGadget::new(Arc::new(caps), FakeDiscovery { opens: true });

    let error = gadget
        .execute(Command::OpenPane("network".into()))
        .expect_err("the opener refuses");

    assert_eq!(
        format!("{error:#}"),
        "open settings pane: backend failure: no handler"
    );
}
