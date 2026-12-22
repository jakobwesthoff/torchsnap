// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the tests of the gadget and of its views share: a system clipboard
//! in memory and the caps the gadget starts with.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use torchsnap_base::paths::{GadgetPaths, PlatformPaths};
use torchsnap_base::settings::{Durability, FileSettingsStore, GadgetSettings, SettingsStore};
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::caps::{PathResolverCap, ProvisionedCaps};
use torchsnap_gadget_services::host_api::clipboard::{
    ClipContent, ClipboardChange, ContentOrigin, OnChange, WatchHandle, WriteMarks,
};

use crate::ports::clipboard::SystemClipboard;

/// A clipboard whose changes a test makes. As the real one does, it calls
/// back one change at a time, and ending the watch waits for that call.
#[derive(Default)]
pub struct FakeClipboard {
    on_change: Arc<Mutex<Option<OnChange>>>,
    pub written: Mutex<Vec<(Vec<ClipContent>, WriteMarks)>>,
    /// Whether `watch` and `write` fail.
    pub broken: AtomicBool,
}

impl FakeClipboard {
    /// A copy by another app with the marks of `origin`.
    pub fn copy(&self, contents: Vec<ClipContent>, origin: ContentOrigin) {
        if let Some(on_change) = &mut *self.on_change.lock().expect("not poisoned") {
            on_change(ClipboardChange { contents, origin });
        }
    }

    /// A copy of a text without any mark.
    pub fn copy_text(&self, text: &str) {
        self.copy(
            vec![ClipContent::Text(text.to_owned())],
            ContentOrigin::default(),
        );
    }

    fn check(&self) -> anyhow::Result<()> {
        anyhow::ensure!(!self.broken.load(Ordering::SeqCst), "no clipboard here");
        Ok(())
    }
}

impl SystemClipboard for FakeClipboard {
    fn watch(&self, on_change: OnChange) -> anyhow::Result<WatchHandle> {
        self.check()?;
        *self.on_change.lock().expect("not poisoned") = Some(on_change);
        let watched = Arc::clone(&self.on_change);
        Ok(WatchHandle::new(move || {
            *watched.lock().expect("not poisoned") = None;
        }))
    }

    fn write(&self, contents: Vec<ClipContent>, marks: &WriteMarks) -> anyhow::Result<()> {
        self.check()?;
        self.written
            .lock()
            .expect("not poisoned")
            .push((contents, marks.clone()));
        Ok(())
    }
}

/// The caps `enable()` reads: the path resolver for the data directory and
/// the settings. The database lands in `sql/` of `dir`, the files in
/// `files/`.
pub fn caps_in(dir: &std::path::Path) -> Arc<ProvisionedCaps> {
    let paths = GadgetPaths {
        platform: Arc::new(PlatformPaths {
            home: dir.join("home"),
            xdg_config: dir.join("config"),
            xdg_data: dir.join("data"),
        }),
        gadget_data: dir.to_path_buf(),
        gadget_archive: dir.join("archive"),
    };
    let store: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(dir.join("settings.json"), Durability::Synced)
            .expect("a fresh directory holds a settings file"),
    );
    Arc::new(ProvisionedCaps {
        opener: None,
        http: None,
        filesystem: None,
        command: None,
        clipboard: None,
        sql_storage: None,
        website_metadata: None,
        icon_cache: None,
        settings: Some(Arc::new(GadgetSettings::new(
            store,
            &gid("app-torchsnap-clipboard-manager"),
        ))),
        frecency: None,
        path_resolver: Some(Arc::new(PathResolverCap::new(Arc::new(paths)))),
    })
}
