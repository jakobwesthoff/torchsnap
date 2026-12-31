// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `MaintenanceStores`: core's frecency store and website metadata service
//! over a temporary directory, with ways to fill and to break them.

#![expect(
    clippy::disallowed_types,
    reason = "builds core's stores, whose start needs a `SettingsNotifier`, for the maintenance model's tests"
)]

use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext as _, Entity, Global};
use tempfile::TempDir;
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
use torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService;
use torchsnap_storage::{FileStorage, SqlStorage, SqlValue, StorageKey};

use crate::adapters::core::open_settings;
use crate::bridge::call::BlockingPool;
use crate::models::maintenance::{self, MaintenanceModel};

/// Migration lists that make `SqlStorage::open` accept a database a real
/// store created: each holds as many steps as that store's list, so none
/// runs again, and the text is never executed.
const FRECENCY_ALREADY_MIGRATED: &[&str] = &["SELECT 1", "SELECT 1", "SELECT 1"];
const METADATA_ALREADY_MIGRATED: &[&str] = &["SELECT 1"];

pub struct MaintenanceStores {
    dir: TempDir,
    pub frecency: Arc<FrecencyStore>,
    pub metadata: Arc<WebsiteMetadataService>,
}

impl Default for MaintenanceStores {
    fn default() -> Self {
        Self::new()
    }
}

impl MaintenanceStores {
    /// Both stores, empty.
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let settings = open_settings(dir.path()).expect("the settings open");
        let notifier = SettingsNotifier::new();
        let frecency = Arc::new(
            FrecencyStore::open(dir.path(), &notifier, settings.as_ref())
                .expect("the frecency store opens"),
        );
        let metadata = Arc::new(
            WebsiteMetadataService::new(dir.path().join("website-metadata"), &notifier, 30)
                .expect("the metadata service starts"),
        );
        Self {
            dir,
            frecency,
            metadata,
        }
    }

    fn frecency_db(&self) -> SqlStorage {
        SqlStorage::open(
            self.dir.path().join("frecency.sqlite3"),
            FRECENCY_ALREADY_MIGRATED,
        )
        .expect("a second connection to the frecency database")
    }

    fn metadata_db(&self) -> SqlStorage {
        SqlStorage::open(
            self.metadata_dir().join("metadata.sqlite3"),
            METADATA_ALREADY_MIGRATED,
        )
        .expect("a second connection to the metadata database")
    }

    fn metadata_dir(&self) -> PathBuf {
        self.dir.path().join("website-metadata")
    }

    /// An event of `gadget` on `item` at `timestamp_unix_ms`, as if it had
    /// happened then.
    pub fn add_event(&self, gadget: &str, item: &str, timestamp_unix_ms: i64) {
        self.frecency_db()
            .execute(
                "INSERT INTO frecency_events (gadget_id, item_id, timestamp) VALUES (?, ?, ?)",
                &[
                    SqlValue::Text(gadget.to_owned()),
                    SqlValue::Text(item.to_owned()),
                    SqlValue::Integer(timestamp_unix_ms),
                ],
            )
            .expect("the event is stored");
    }

    /// `count` cached domains.
    pub fn add_domains(&self, count: u32) {
        let db = self.metadata_db();
        for number in 0..count {
            db.execute(
                "INSERT INTO website_metadata (domain) VALUES (?)",
                &[SqlValue::Text(format!("site-{number}.example"))],
            )
            .expect("the domain is stored");
        }
    }

    /// A favicon file that reports `bytes` bytes. It is sparse, so a large
    /// one writes nothing.
    pub fn add_favicon(&self, bytes: u64) {
        let favicons = FileStorage::new(self.metadata_dir().join("favicons"));
        let key = StorageKey::new("a-favicon");
        favicons
            .store(&key, &[], "png")
            .expect("the favicon is stored");
        File::options()
            .write(true)
            .open(favicons.resolve(&key, "png"))
            .and_then(|file| file.set_len(bytes))
            .expect("the favicon takes its size");
    }

    /// The frecency database loses its table, so every call on it fails.
    pub fn break_frecency(&self) {
        self.frecency_db()
            .execute("DROP TABLE frecency_events", &[])
            .expect("the table drops");
    }

    /// The metadata database loses its table, so clearing the cache fails.
    pub fn break_metadata(&self) {
        self.metadata_db()
            .execute("DROP TABLE website_metadata", &[])
            .expect("the table drops");
    }
}

/// A maintenance model over `stores`, its calls on GPUI's test executor
/// and its clock fixed at `now_unix_ms`.
pub fn maintenance_model(
    stores: &MaintenanceStores,
    now_unix_ms: fn() -> i64,
    cx: &mut App,
) -> Entity<MaintenanceModel> {
    let (frecency, metadata) = (stores.frecency.clone(), stores.metadata.clone());
    cx.new(|_| {
        MaintenanceModel::with_pool(frecency, metadata, BlockingPool::TEST_EXECUTOR, now_unix_ms)
    })
}

/// Keeps the stores of [`install_stores`] alive with the app.
struct Installed(
    #[expect(dead_code, reason = "held so the directory outlives the model")] MaintenanceStores,
);

impl Global for Installed {}

/// Makes a maintenance model over empty stores the process-wide one, for
/// tests of windows that show the pages that need it. The clock stands
/// still.
pub fn install_stores(cx: &mut App) {
    install_seeded(MaintenanceStores::new(), || 0, cx);
}

/// Makes a maintenance model over `stores`, which the caller filled, the
/// process-wide one. Its clock stands at `now_unix_ms`.
pub fn install_seeded(stores: MaintenanceStores, now_unix_ms: fn() -> i64, cx: &mut App) {
    let model = maintenance_model(&stores, now_unix_ms, cx);
    maintenance::install(model, cx);
    cx.set_global(Installed(stores));
}
