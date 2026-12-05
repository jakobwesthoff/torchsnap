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
use crate::network::website_metadata::LookupResult;
use crate::wasm::bindings;

use super::super::GadgetState;
use super::super::requests::{Kind, Outcome, Stop, Work};
use super::requests::busy;
use crate::wasm::bindings::torchsnap::host::requests::{RequestId, StartError};

pub(super) const TARGET: &str = "gadget.cap.website-metadata";

/// What the gadget and the record say when the manifest declares no
/// website-metadata permission.
pub(super) const NOT_DECLARED: &str =
    "gadget manifest does not declare permissions.website-metadata = true";

impl bindings::torchsnap::host::website_metadata::Host for GadgetState {
    fn lookup(
        &mut self,
        domain: String,
    ) -> Result<
        bindings::torchsnap::host::website_metadata::LookupResult,
        bindings::torchsnap::host::website_metadata::WebsiteMetadataError,
    > {
        use bindings::torchsnap::host::website_metadata::WebsiteMetadataError as WitError;

        let Some(cap) = self.caps.website_metadata.as_ref() else {
            self.log_cap_error(TARGET, "lookup", &NOT_DECLARED);
            return Err(WitError::Other(NOT_DECLARED.into()));
        };

        self.logged(TARGET, "lookup", cap.lookup_cached(&domain))
            .map(bindings::torchsnap::host::website_metadata::LookupResult::from)
            .map_err(WitError::from)
    }

    fn start_fetch(&mut self, domain: String) -> Result<RequestId, StartError> {
        use bindings::torchsnap::host::website_metadata::WebsiteMetadataError as WitError;

        let (table, owner) = self.table_for_start()?;
        let Some(cap) = self.caps.website_metadata.clone() else {
            debug_assert!(
                false,
                "the gate refuses an import of `website-metadata` without the grant"
            );
            self.log_cap_error(TARGET, "start", &NOT_DECLARED);
            return Err(StartError::Other(NOT_DECLARED.to_owned()));
        };
        let started = cap.fetch_async(&domain);
        let future = match self.logged(TARGET, "start", started) {
            Ok(future) => future,
            // The domain is judged when the fetch starts, so a refusal here
            // is the input's fault whichever case names it.
            Err(error @ WebsiteMetadataCapError::InvalidDomain(_)) => {
                return Err(StartError::InvalidArgument(error.to_string()));
            }
        };
        let work = Work {
            kind: Kind::Metadata,
            future: Box::pin(async move {
                Outcome::Metadata(
                    future
                        .await
                        .map(bindings::torchsnap::host::website_metadata::LookupResult::from)
                        .map_err(WitError::from),
                )
            }),
            stop: Stop::RunsOn,
        };
        table.start(work, self.call_stamp, owner).map_err(busy)
    }

    fn take_fetch(
        &mut self,
        request: RequestId,
    ) -> Option<
        Result<
            bindings::torchsnap::host::website_metadata::LookupResult,
            bindings::torchsnap::host::website_metadata::WebsiteMetadataError,
        >,
    > {
        match self.table_for_take()?.take(request, Kind::Metadata)? {
            Outcome::Metadata(result) => Some(result),
            _ => None,
        }
    }
}

// =========================================================
// Type conversions
// =========================================================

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
                props: Vec::new(),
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
                Box::new(|_, _| {
                    Err(crate::host::HostError::OpenUrl(
                        "opener not initialized".into(),
                    ))
                }),
                Box::new(|_, _| {
                    Err(crate::host::HostError::OpenPath(
                        "opener not initialized".into(),
                    ))
                }),
                Box::new(|_, _| {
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
    ) -> Result<wit::LookupResult, wit::WebsiteMetadataError> {
        <GadgetState as wit::Host>::lookup(state, domain.to_string())
    }

    /// Fills the cache for `domain` the way a gadget's `start-metadata`
    /// does, then lets a test read it with `lookup`.
    async fn fill_cache(state: &GadgetState, domain: &str) {
        state
            .caps
            .website_metadata
            .as_ref()
            .expect("the cap is on")
            .fetch_async(domain)
            .expect("the domain is valid")
            .await
            .expect("an answer");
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

        let err = lookup_sync(&mut env.state, "x.test").unwrap_err();
        match err {
            wit::WebsiteMetadataError::Other(_) => {}
            other => panic!("expected Other, got {other:?}"),
        }

        mock.assert_calls(0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shim_rejects_invalid_domain() {
        let mut env = make_env(true);
        let err = lookup_sync(&mut env.state, "https://example.com").unwrap_err();
        match err {
            wit::WebsiteMetadataError::InvalidDomain(_) => {}
            other => panic!("expected InvalidDomain, got {other:?}"),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_fetch_start_for_a_domain_that_is_no_bare_host_is_an_invalid_argument() {
        use crate::wasm::bindings::torchsnap::host::requests::StartError;
        use crate::wasm::runtime::requests::{RequestAccess, RequestOwner, RequestTable};
        use std::sync::atomic::AtomicU64;

        let mut env = make_env(true);
        env.state.request_access = RequestAccess {
            start: true,
            take: true,
            cancel: true,
        };
        env.state.current_owner = Some(RequestOwner::Gadget);
        env.state.requests = Some(Arc::new(RequestTable::new(
            Arc::new(AtomicU64::new(0)),
            crate::wasm::runtime::clock::FakeClock::new(),
            |_| {},
        )));

        let error = wit::Host::start_fetch(&mut env.state, "https://example.com".into())
            .expect_err("a URL is no domain");

        assert!(matches!(error, StartError::InvalidArgument(_)), "{error:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shim_returns_a_hit_once_the_cache_is_filled() {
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

        fill_cache(&env.state, domain).await;
        let result = lookup_sync(&mut env.state, domain).expect("ok");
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
    async fn shim_returns_pending_on_a_cold_miss_and_starts_no_fetch() {
        let mut env = make_env(true);
        let domain = "wait.test";

        let page = env.server.mock(|when, then| {
            when.method(GET).path(format!("/{domain}/"));
            then.status(200)
                .header("content-type", "text/html")
                .body(html_with_icon("T", "D", "/i.png"));
        });

        let first = lookup_sync(&mut env.state, domain).unwrap();
        let second = lookup_sync(&mut env.state, domain).unwrap();

        assert!(matches!(first, wit::LookupResult::Pending));
        assert!(matches!(second, wit::LookupResult::Pending));
        page.assert_calls(0);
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

        fill_cache(&env.state, domain).await;
        let result = lookup_sync(&mut env.state, domain).unwrap();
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

        fill_cache(&env.state, domain).await;
        let result = lookup_sync(&mut env.state, domain).unwrap();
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
        lookup_sync(&mut env.state, domain).unwrap_err();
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

    #[test]
    fn only_an_asset_icon_is_a_favicon_reference_for_the_gadget() {
        let hit = |favicon| {
            wit::LookupResult::from(LookupResult::Hit(
                crate::network::website_metadata::WebsiteMetadata {
                    title: Some("Title".into()),
                    description: None,
                    favicon,
                },
            ))
        };
        let favicon_of = |result: wit::LookupResult| match result {
            wit::LookupResult::Hit(entry) => entry.favicon,
            other => panic!("expected Hit, got {other:?}"),
        };

        assert_eq!(
            favicon_of(hit(EntryIcon::AssetIcon("torchsnap-favicon://a".into()))).as_deref(),
            Some("torchsnap-favicon://a")
        );
        for stand_in in [
            EntryIcon::HeroIcon("globe-alt".into()),
            EntryIcon::DataUrl("data:image/png;base64,AA".into()),
            EntryIcon::Emoji("x".into()),
            EntryIcon::AppIcon("com.example.app".into()),
        ] {
            assert_eq!(favicon_of(hit(stand_in.clone())), None, "{stand_in:?}");
        }
    }
}
