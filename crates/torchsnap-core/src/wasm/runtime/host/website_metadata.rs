// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Website-metadata host import
//
// Thin shim over the host's shared `WebsiteMetadataCap`.
// The cap wraps the shared service that handles caching,
// single-flight coalescing, negative-caching, and favicon
// storage. The shim's job is permission gating (via the
// Option on `ProvisionedCaps.website_metadata`) and type
// translation across the WIT boundary.
// =========================================================

use crate::caps::WebsiteMetadataCapError;
use crate::commands::types::EntryIcon;
use crate::network::website_metadata::{LookupMode, LookupResult};
use crate::wasm::bindings;

use super::super::GadgetState;

pub(super) const TARGET: &str = "gadget.cap.website-metadata";

/// What the gadget and the record say when the manifest declares no
/// website-metadata permission.
pub(super) const NOT_DECLARED: &str =
    "gadget manifest does not declare permissions.website-metadata = true";

impl bindings::torchsnap::host::website_metadata::Host for GadgetState {
    fn lookup(
        &mut self,
        domain: String,
        mode: bindings::torchsnap::host::website_metadata::LookupMode,
    ) -> Result<
        bindings::torchsnap::host::website_metadata::LookupResult,
        bindings::torchsnap::host::website_metadata::WebsiteMetadataError,
    > {
        use bindings::torchsnap::host::website_metadata::WebsiteMetadataError as WitError;

        let Some(cap) = self.caps.website_metadata.as_ref() else {
            self.log_cap_error(TARGET, "lookup", &NOT_DECLARED);
            return Err(WitError::PermissionDenied(NOT_DECLARED.into()));
        };

        let wait = self.budget.host_wait();
        let looked_up = cap.lookup(&domain, LookupMode::from(mode));
        drop(wait);
        self.logged(TARGET, "lookup", looked_up)
            .map(bindings::torchsnap::host::website_metadata::LookupResult::from)
            .map_err(WitError::from)
    }
}

// =========================================================
// Type conversions
// =========================================================

impl From<bindings::torchsnap::host::website_metadata::LookupMode> for LookupMode {
    fn from(mode: bindings::torchsnap::host::website_metadata::LookupMode) -> Self {
        use bindings::torchsnap::host::website_metadata::LookupMode as WitMode;
        match mode {
            WitMode::Cached => LookupMode::Cached,
            WitMode::Blocking => LookupMode::Blocking,
        }
    }
}

impl From<LookupResult> for bindings::torchsnap::host::website_metadata::LookupResult {
    fn from(result: LookupResult) -> Self {
        use bindings::torchsnap::host::website_metadata::{CacheEntry, LookupResult as WitResult};
        match result {
            LookupResult::Hit(meta) => WitResult::Hit(CacheEntry {
                title: meta.title,
                description: meta.description,
                // The host's stand-in icon for a site without a favicon is
                // no reference the gadget could use.
                favicon: match meta.favicon {
                    EntryIcon::AssetIcon(reference) => Some(reference),
                    _ => None,
                },
            }),
            LookupResult::ReachableNoData => WitResult::ReachableNoData,
            LookupResult::Unreachable => WitResult::Unreachable,
            LookupResult::Pending => WitResult::Pending,
        }
    }
}

impl From<WebsiteMetadataCapError>
    for bindings::torchsnap::host::website_metadata::WebsiteMetadataError
{
    fn from(err: WebsiteMetadataCapError) -> Self {
        match err {
            WebsiteMetadataCapError::InvalidDomain(d) => Self::InvalidDomain(d),
        }
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    use httpmock::MockServer;
    use httpmock::prelude::*;
    use tempfile::TempDir;

    use crate::caps::{
        ClipboardCap, HttpCap, OpenerCap, OpenerPermissions, PathResolverCap, ProvisionedCaps,
        WebsiteMetadataCap,
    };
    use crate::network::website_metadata::WebsiteMetadataService;
    use crate::paths::{GadgetPaths, PlatformPaths};
    use crate::settings::notifier::SettingsNotifier;
    use crate::wasm::bindings::torchsnap::host::website_metadata as wit;

    struct ShimEnv {
        server: MockServer,
        state: GadgetState,
        _tmp: TempDir,
        _notifier: SettingsNotifier,
    }

    fn make_env(enabled: bool) -> ShimEnv {
        use wasmtime_wasi::WasiCtxBuilder;

        let server = MockServer::start();
        let tmp = TempDir::new().expect("temp dir");
        let notifier = SettingsNotifier::new();

        let server_base = server.base_url();
        let svc = WebsiteMetadataService::new(tmp.path().to_path_buf(), &notifier, 30)
            .expect("construct service");
        let svc = Arc::new(
            svc.with_url_builder(move |domain, path| format!("{server_base}/{domain}{path}")),
        );

        let caps = Arc::new(ProvisionedCaps {
            opener: Some(Arc::new(OpenerCap::from_closures(
                OpenerPermissions {
                    schemes: Vec::new(),
                    open_path: false,
                    reveal_path: false,
                },
                Box::new(|_| {
                    Err(crate::host::HostError::OpenUrl(
                        "opener not initialized".into(),
                    ))
                }),
                Box::new(|_| {
                    Err(crate::host::HostError::OpenPath(
                        "opener not initialized".into(),
                    ))
                }),
                Box::new(|_| {
                    Err(crate::host::HostError::RevealPath(
                        "opener not initialized".into(),
                    ))
                }),
            ))),
            http: Some(Arc::new(HttpCap::new(Vec::new()))),
            filesystem: None,
            command: None,
            clipboard: Some(Arc::new(ClipboardCap::new(Box::new(|_| {
                Err(crate::host::HostError::Clipboard(
                    "clipboard not initialized".into(),
                ))
            })))),
            sql_storage: None,
            website_metadata: if enabled {
                Some(Arc::new(WebsiteMetadataCap::new(svc)))
            } else {
                None
            },
            icon_cache: None,
            settings: None,
            frecency: None,
            path_resolver: Some(Arc::new(PathResolverCap::new(Arc::new(GadgetPaths {
                platform: Arc::new(PlatformPaths {
                    home: std::path::PathBuf::from("/tmp/test-home"),
                    xdg_config: std::path::PathBuf::from("/tmp/test-xdg-config"),
                    xdg_data: std::path::PathBuf::from("/tmp/test-xdg-data"),
                }),
                gadget_data: std::path::PathBuf::from("/tmp/test-gadget-data"),
                gadget_archive: std::path::PathBuf::from("/tmp/test-gadget-archive"),
            })))),
        });

        let state = GadgetState::new(
            "test-gadget".to_string(),
            WasiCtxBuilder::new().build(),
            crate::console::Collector::new(false).log(),
            caps,
            &crate::wasm::runtime::limits::GuestLimits::default(),
        );

        ShimEnv {
            server,
            state,
            _tmp: tmp,
            _notifier: notifier,
        }
    }

    fn html_with_icon(title: &str, desc: &str, icon: &str) -> String {
        format!(
            r#"<!doctype html><html><head>
                <title>{title}</title>
                <meta name="description" content="{desc}" />
                <link rel="icon" type="image/png" href="{icon}" />
            </head></html>"#
        )
    }

    fn png_bytes() -> Vec<u8> {
        use image::{ImageBuffer, ImageFormat, Rgba};
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(16, 16, Rgba([10, 20, 30, 255]));
        let mut buf: Vec<u8> = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut buf), ImageFormat::Png)
            .expect("encode test PNG");
        buf
    }

    fn lookup_sync(
        state: &mut GadgetState,
        domain: &str,
        mode: wit::LookupMode,
    ) -> Result<wit::LookupResult, wit::WebsiteMetadataError> {
        tokio::task::block_in_place(|| {
            <GadgetState as wit::Host>::lookup(state, domain.to_string(), mode)
        })
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shim_returns_permission_denied_when_disabled() {
        let mut env = make_env(false);

        let mock = env.server.mock(|when, then| {
            when.method(GET).path("/x.test/");
            then.status(200)
                .header("content-type", "text/html")
                .body("ok");
        });

        let err = lookup_sync(&mut env.state, "x.test", wit::LookupMode::Blocking).unwrap_err();
        match err {
            wit::WebsiteMetadataError::PermissionDenied(_) => {}
            other => panic!("expected PermissionDenied, got {other:?}"),
        }

        mock.assert_calls(0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shim_rejects_invalid_domain() {
        let mut env = make_env(true);
        let err = lookup_sync(
            &mut env.state,
            "https://example.com",
            wit::LookupMode::Blocking,
        )
        .unwrap_err();
        match err {
            wit::WebsiteMetadataError::InvalidDomain(_) => {}
            other => panic!("expected InvalidDomain, got {other:?}"),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shim_returns_hit_in_blocking_mode() {
        let mut env = make_env(true);
        let domain = "happy.test";

        let _page = env.server.mock(|when, then| {
            when.method(GET).path(format!("/{domain}/"));
            then.status(200)
                .header("content-type", "text/html")
                .body(html_with_icon("My Title", "Some desc", "icon.png"));
        });
        let _icon = env.server.mock(|when, then| {
            when.method(GET).path(format!("/{domain}/icon.png"));
            then.status(200)
                .header("content-type", "image/png")
                .body(png_bytes());
        });

        let result = lookup_sync(&mut env.state, domain, wit::LookupMode::Blocking).expect("ok");
        match result {
            wit::LookupResult::Hit(entry) => {
                assert_eq!(entry.title.as_deref(), Some("My Title"));
                assert_eq!(entry.description.as_deref(), Some("Some desc"));
                let url = entry.favicon.as_deref().expect("a hit with a favicon");
                assert!(
                    url.starts_with("torchsnap-favicon://localhost/"),
                    "unexpected favicon URL: {url}"
                );
            }
            other => panic!("expected Hit, got {other:?}"),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shim_returns_pending_in_cached_mode_on_cold_miss() {
        let mut env = make_env(true);
        let domain = "wait.test";

        let _page = env.server.mock(|when, then| {
            when.method(GET).path(format!("/{domain}/"));
            then.status(200)
                .header("content-type", "text/html")
                .body(html_with_icon("T", "D", "/i.png"));
        });
        let _icon = env.server.mock(|when, then| {
            when.method(GET).path(format!("/{domain}/i.png"));
            then.status(200)
                .header("content-type", "image/png")
                .body(png_bytes());
        });

        let first = lookup_sync(&mut env.state, domain, wit::LookupMode::Cached).unwrap();
        assert!(matches!(first, wit::LookupResult::Pending));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shim_returns_reachable_no_data_for_text_response() {
        let mut env = make_env(true);
        let domain = "plain.test";

        let _page = env.server.mock(|when, then| {
            when.method(GET).path(format!("/{domain}/"));
            then.status(200)
                .header("content-type", "text/plain")
                .body("nope");
        });

        let result = lookup_sync(&mut env.state, domain, wit::LookupMode::Blocking).unwrap();
        assert!(matches!(result, wit::LookupResult::ReachableNoData));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shim_maps_native_hero_icon_to_wit_variant() {
        let mut env = make_env(true);
        let domain = "iconless.test";

        let _page = env.server.mock(|when, then| {
            when.method(GET).path(format!("/{domain}/"));
            then.status(200)
                .header("content-type", "text/html")
                .body("<html><head><title>OnlyTitle</title></head></html>");
        });

        let result = lookup_sync(&mut env.state, domain, wit::LookupMode::Blocking).unwrap();
        match result {
            wit::LookupResult::Hit(entry) => {
                assert_eq!(entry.title.as_deref(), Some("OnlyTitle"));
                assert_eq!(entry.favicon, None);
            }
            other => panic!("expected Hit, got {other:?}"),
        }
    }
    /// The records of one failed lookup, written as "test-gadget" under
    /// the operation `OP`.
    fn failure_records(
        env: &mut ShimEnv,
        domain: &str,
    ) -> Vec<std::sync::Arc<crate::console::Record>> {
        use super::super::test_support::{OP, failures};

        let collector = crate::console::Collector::new(true);
        env.state.console = collector.log().for_gadget("test-gadget");
        env.state.current_op = Some(OP);
        lookup_sync(&mut env.state, domain, wit::LookupMode::Blocking).unwrap_err();
        failures(&collector, "gadget.cap.website-metadata")
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_gadget_without_the_permission_is_denied_as_before_and_it_is_recorded() {
        let mut env = make_env(false);

        let records = failure_records(&mut env, "x.test");

        assert_eq!(records.len(), 1);
        assert_eq!(
            records[0].message,
            "lookup failed: gadget manifest does not declare permissions.website-metadata = true"
        );
        assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
        assert_eq!(records[0].op, Some(super::super::test_support::OP));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_invalid_domain_is_recorded_with_the_domain() {
        let mut env = make_env(true);

        let records = failure_records(&mut env, "https://example.com");

        assert_eq!(records.len(), 1);
        assert_eq!(
            records[0].message,
            "lookup failed: invalid domain: https://example.com"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_blocking_lookup_is_credited_as_waiting() {
        let mut env = make_env(true);
        let _slow = env.server.mock(|when, then| {
            when.method(GET).path("/x.test/");
            then.status(200)
                .header("content-type", "text/html")
                .body(html_with_icon("X", "A page", "/icon.png"))
                .delay(std::time::Duration::from_millis(300));
        });
        env.state.budget.start(
            std::time::Instant::now(),
            std::time::Duration::from_secs(1),
            std::time::Duration::from_secs(5),
        );

        lookup_sync(&mut env.state, "x.test", wit::LookupMode::Blocking).expect("an answer");

        let left = env
            .state
            .budget
            .guest_time_left(std::time::Instant::now())
            .expect("a call runs");
        assert!(
            left > std::time::Duration::from_millis(900),
            "{left:?} of 1 s are left: the 300 ms wait was charged as guest time"
        );
    }
}
