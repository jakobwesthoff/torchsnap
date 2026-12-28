// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_manifest::ItemId;
use torchsnap_gadget_manifest::test_support::gid;

// =====================================================
// The search response: two trees and a wake
// =====================================================

use torchsnap_gadget_ui::wire::TreeJson;

fn response(results: Option<String>, inline: Option<String>) -> wit::QueryResponse {
    wit::QueryResponse {
        results,
        inline,
        wake_gadget: false,
    }
}

#[test]
fn a_response_lifts_its_two_trees_as_the_text_the_gadget_sent() {
    let (answer, wake) = lift_search_response(response(
        Some(r#"{"items":[]}"#.to_owned()),
        Some(r#"{"key":"k","title":"t","content":{"text":{}}}"#.to_owned()),
    ));

    assert!(!wake);
    assert_eq!(answer.results, Some(TreeJson::from_json(r#"{"items":[]}"#)));
    assert_eq!(
        answer.inline,
        Some(TreeJson::from_json(
            r#"{"key":"k","title":"t","content":{"text":{}}}"#
        ))
    );
}

#[test]
fn a_response_without_trees_lifts_into_an_answer_without_tables() {
    let (answer, wake) = lift_search_response(response(None, None));
    assert!(answer.results.is_none());
    assert!(answer.inline.is_none());
    assert!(!wake);
}

#[test]
fn only_the_wake_gadget_field_asks_for_a_call() {
    let asking = |wake_gadget: bool| {
        lift_search_response(wit::QueryResponse {
            wake_gadget,
            ..response(None, None)
        })
        .1
    };

    assert!(asking(true));
    assert!(!asking(false));
}

// =====================================================
// PostAction conversion
// =====================================================

#[test]
fn every_wit_effect_decodes_to_the_model_effect_of_the_same_case() {
    use torchsnap::gadget::ui_types::{
        Effect as Wit, Extension, ExtensionArg, ExtensionValue, ViewRequest,
    };
    use torchsnap_gadget_ui::{Effect, ViewRequest as ModelRequest};

    let wit = vec![
        Wit::Dismiss,
        Wit::CloseView,
        Wit::OpenView(ViewRequest {
            view: "history".into(),
            argument: Some("42".into()),
            query: Some("abc".into()),
        }),
        Wit::OpenView(ViewRequest {
            view: "plain".into(),
            argument: None,
            query: None,
        }),
        Wit::OpenSettings,
        Wit::ShowMessage("done".into()),
        Wit::SetQuery("q".into()),
        Wit::Select(torchsnap::gadget::ui_types::SelectTarget {
            stop_key_path: None,
            key: "k".into(),
        }),
        Wit::Select(torchsnap::gadget::ui_types::SelectTarget {
            stop_key_path: Some("pane/rows".into()),
            key: "k".into(),
        }),
        Wit::RerunQuery,
        Wit::ReportProblem("lost the daemon".into()),
        Wit::ClearProblem,
    ];

    let outcome = outcome_of(
        wit,
        &torchsnap_base::console::Collector::new(true).log(),
        None,
    );

    assert_eq!(outcome.host, None);
    assert_eq!(
        outcome.effects,
        [
            Effect::Dismiss,
            Effect::CloseView,
            Effect::OpenView(ModelRequest::named("history").argument("42").query("abc")),
            Effect::OpenView(ModelRequest::named("plain")),
            Effect::OpenSettings,
            Effect::ShowMessage("done".into()),
            Effect::SetQuery("q".into()),
            Effect::Select("k".into()),
            Effect::Select(torchsnap_gadget_ui::SelectTarget::in_stop("pane/rows", "k")),
            Effect::RerunQuery,
            Effect::ReportProblem("lost the daemon".into()),
            Effect::ClearProblem,
        ]
    );

    // An extension converts like the other cases, though `outcome_of` drops it.
    let extension = Wit::Extension(Extension {
        kind: "future".into(),
        args: vec![ExtensionArg {
            name: "n".into(),
            value: ExtensionValue::Int(3),
        }],
    });
    assert_eq!(
        Effect::from(extension),
        Effect::Extension {
            kind: "future".into(),
            args: vec![torchsnap_gadget_ui::ExtensionArg::new(
                "n",
                torchsnap_gadget_ui::ExtensionValue::Int(3)
            )],
        }
    );
}

fn extension(kind: &str) -> torchsnap::gadget::ui_types::Effect {
    use torchsnap::gadget::ui_types::{Effect as Wit, Extension};
    Wit::Extension(Extension {
        kind: kind.into(),
        args: Vec::new(),
    })
}

/// The host's records convert field by field in both directions.
#[test]
fn a_host_record_converts_field_by_field() {
    use torchsnap::host::{command, filesystem, frecency, http, website_metadata};

    // What a gadget sends.
    let request = http::HttpRequest {
        url: "https://a.test/".into(),
        method: http::HttpMethod::Get,
        headers: vec![],
        body: None,
        timeout_ms: Some(5),
        max_body_bytes: Some(6),
        insecure_tls: true,
    };
    let native: torchsnap_gadget_services::caps::HttpRequest = request.into();
    assert_eq!(native.url, "https://a.test/");
    assert_eq!(native.timeout_ms, Some(5));
    assert_eq!(native.max_body_bytes, Some(6));
    assert!(native.insecure_tls);

    let options = command::CommandOptions {
        args: vec!["a".into()],
        cwd: None,
        env: vec![],
        stdin: None,
        timeout_ms: Some(7),
        max_output_bytes: Some(8),
    };
    let native: torchsnap_gadget_services::caps::CommandOptions = options.into();
    assert_eq!(native.args, ["a"]);
    assert_eq!(native.timeout_ms, Some(7));

    // What the host sends.
    let response: http::HttpResponse = torchsnap_gadget_services::caps::HttpResponse {
        status: 200,
        headers: vec![],
        body: vec![1],
    }
    .into();
    assert_eq!(response.status, 200);

    let result: command::CommandResult = torchsnap_gadget_services::caps::CommandResult {
        exit_code: Some(0),
        signal: None,
        stdout: vec![],
        stderr: vec![],
        output_incomplete: false,
    }
    .into();
    assert_eq!(result.exit_code, Some(0));

    let metadata: filesystem::FileMetadata = torchsnap_gadget_services::caps::FileMetadata {
        size: 3,
        modified_unix_ms: 4,
        is_symlink: false,
    }
    .into();
    assert_eq!((metadata.size_bytes, metadata.modified_unix_ms), (3, 4));

    let hit: website_metadata::LookupResult =
        torchsnap_gadget_services::network::website_metadata::LookupResult::Hit(
            torchsnap_gadget_services::network::website_metadata::WebsiteMetadata {
                title: Some("t".into()),
                description: None,
                favicon: torchsnap_ui_kit::Icon::AssetIcon("f".into()),
            },
        )
        .into();
    let website_metadata::LookupResult::Hit(entry) = hit else {
        panic!("a hit stays a hit");
    };
    assert_eq!(entry.title.as_deref(), Some("t"));

    let item: frecency::FrecencyItem =
        torchsnap_gadget_services::host_api::frecency::FrecencyItem {
            item_id: "k".into(),
            score: 9,
        }
        .into();
    assert_eq!(item.key, "k");
}

fn extension_records(
    collector: &torchsnap_base::console::Collector,
) -> Vec<std::sync::Arc<torchsnap_base::console::Record>> {
    collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.effect")
        .collect()
}

#[test]
fn an_unknown_extension_is_dropped_alone_beside_the_effects_it_came_with() {
    use torchsnap::gadget::ui_types::Effect as Wit;
    use torchsnap_gadget_ui::Effect;

    let collector = torchsnap_base::console::Collector::new(true);
    let answer = vec![
        Wit::ShowMessage("copied".into()),
        Wit::Dismiss,
        extension("notify"),
    ];

    let outcome = outcome_of(answer, &collector.log().for_gadget("things"), None);

    assert_eq!(
        outcome.effects,
        [Effect::ShowMessage("copied".into()), Effect::Dismiss]
    );
    let records = extension_records(&collector);
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, torchsnap_base::console::Level::Warn);
    assert!(
        records[0].message.contains("`notify`"),
        "{}",
        records[0].message
    );
}

#[test]
fn the_record_of_dropped_extensions_joins_the_operation_the_outcome_names() {
    let collector = torchsnap_base::console::Collector::new(true);
    let call = collector.log().op("gadget.update");
    let op = call.id();
    assert!(op.is_some(), "an enabled console numbers its operations");

    let outcome = outcome_of(vec![extension("later")], &collector.log(), op);
    call.finish("done");

    assert_eq!(outcome.op, op);
    let record = extension_records(&collector)
        .into_iter()
        .next()
        .expect("the drop is written");
    assert_eq!(record.op, op);
}

#[test]
fn several_dropped_extensions_make_one_record_with_the_count_and_the_first_kind() {
    use torchsnap::gadget::ui_types::Effect as Wit;
    use torchsnap_gadget_ui::Effect;

    let collector = torchsnap_base::console::Collector::new(true);
    let answer = vec![
        extension("a"),
        Wit::Dismiss,
        extension("b"),
        extension("a"),
        Wit::RerunQuery,
    ];

    let outcome = outcome_of(answer, &collector.log(), None);

    assert_eq!(outcome.effects, [Effect::Dismiss, Effect::RerunQuery]);
    let records = extension_records(&collector);
    assert_eq!(records.len(), 1, "{records:#?}");
    let message = &records[0].message;
    assert!(message.contains("Dropped 3 effect(s)"), "{message}");
    assert!(message.contains("`a`"), "{message}");
    assert!(!message.contains("`b`"), "{message}");
}

#[test]
fn an_extension_marked_optional_is_dropped_like_any_other() {
    use torchsnap::gadget::ui_types::{Effect as Wit, Extension, ExtensionArg, ExtensionValue};

    let collector = torchsnap_base::console::Collector::new(true);
    let marked = Wit::Extension(Extension {
        kind: "later".into(),
        args: vec![ExtensionArg {
            name: "optional".into(),
            value: ExtensionValue::Flag(true),
        }],
    });

    let outcome = outcome_of(vec![marked], &collector.log(), None);

    assert!(outcome.effects.is_empty());
    assert_eq!(extension_records(&collector).len(), 1);
}

#[test]
fn a_long_kind_is_cut_in_the_record_of_dropped_extensions() {
    let collector = torchsnap_base::console::Collector::new(true);
    let outcome = outcome_of(vec![extension(&"y".repeat(500))], &collector.log(), None);
    assert!(outcome.effects.is_empty());
    let records = extension_records(&collector);
    let message = &records.first().expect("a record").message;
    assert!(message.len() < 300, "{} bytes", message.len());
}

#[test]
fn an_answer_without_an_extension_keeps_its_effects_in_order_and_writes_no_record() {
    use torchsnap::gadget::ui_types::Effect as Wit;
    use torchsnap_gadget_ui::Effect;

    let collector = torchsnap_base::console::Collector::new(true);
    let answer = vec![Wit::Dismiss, Wit::RerunQuery, Wit::ShowMessage("m".into())];
    let outcome = outcome_of(answer, &collector.log(), None);
    assert_eq!(
        outcome.effects,
        [
            Effect::Dismiss,
            Effect::RerunQuery,
            Effect::ShowMessage("m".into())
        ]
    );
    assert!(extension_records(&collector).is_empty());
}

#[test]
fn an_empty_wit_answer_is_an_outcome_without_effects() {
    let console = torchsnap_base::console::Collector::new(true).log();
    assert_eq!(
        outcome_of(vec![], &console, None),
        native::NativeOutcome::none()
    );
}

#[test]
fn every_wit_extension_value_kind_decodes_to_the_model_value_of_the_same_kind() {
    use torchsnap::gadget::ui_types::ExtensionValue as Wit;
    use torchsnap_gadget_ui::ExtensionValue as Value;
    let cases = [
        (Wit::Text("a".into()), Value::Text("a".into())),
        (Wit::Int(-1), Value::Int(-1)),
        (Wit::Float(1.5), Value::Float(1.5)),
        (Wit::Flag(true), Value::Flag(true)),
        (Wit::Texts(vec!["x".into()]), Value::Texts(vec!["x".into()])),
        (Wit::Ints(vec![3]), Value::Ints(vec![3])),
        (Wit::Floats(vec![0.5]), Value::Floats(vec![0.5])),
        (Wit::Data(vec![9]), Value::Data(vec![9])),
    ];
    for (wit, model) in cases {
        assert_eq!(Value::from(wit), model);
    }
}

// =====================================================
// resolve_entry_icon
// =====================================================

/// A gadget with no permission an icon needs.
fn grants(gadget: &GadgetId) -> IconGrants<'_> {
    IconGrants {
        gadget,
        app_icons: None,
        favicons: false,
    }
}

/// A gadget with the `app-icons` permission.
fn with_apps<'a>(gadget: &'a GadgetId, apps: &'a dyn ResolveAppIcon) -> IconGrants<'a> {
    IconGrants {
        app_icons: Some(apps),
        ..grants(gadget)
    }
}

/// A gadget with the `website-metadata` permission.
fn with_favicons(gadget: &GadgetId) -> IconGrants<'_> {
    IconGrants {
        favicons: true,
        ..grants(gadget)
    }
}

#[test]
fn relative_asset_path_is_rewritten_to_protocol_url() {
    let mut slot = Some(torchsnap_ui_kit::Icon::AssetIcon("assets/icon.svg".into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, &grants(&gid("zerotier")), &mut warnings);
    match slot {
        Some(torchsnap_ui_kit::Icon::AssetIcon(p)) => {
            assert_eq!(p, "torchsnap-gadget://localhost/zerotier/assets/icon.svg");
        }
        other => panic!("expected AssetIcon, got {other:?}"),
    }
    assert!(
        warnings.is_empty(),
        "no warnings expected, got {warnings:?}"
    );
}

#[test]
fn absolute_unix_path_drops_icon_and_warns() {
    let mut slot = Some(torchsnap_ui_kit::Icon::AssetIcon(
        "/var/cache/favicon.png".into(),
    ));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, &grants(&gid("any-gadget")), &mut warnings);
    assert!(slot.is_none(), "absolute path must drop the icon");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("/var/cache/favicon.png"));
    assert!(warnings[0].contains("absolute"));
}

#[test]
fn absolute_windows_path_drops_icon_and_warns() {
    let mut slot = Some(torchsnap_ui_kit::Icon::AssetIcon(
        "C:\\cache\\fav.png".into(),
    ));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, &grants(&gid("any-gadget")), &mut warnings);
    assert!(slot.is_none(), "absolute path must drop the icon");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("C:\\cache\\fav.png"));
}

#[test]
fn already_qualified_url_drops_icon_and_warns() {
    // Layering: gadgets must not reach across to other
    // gadgets' archives by hand-crafting protocol URLs.
    let mut slot = Some(torchsnap_ui_kit::Icon::AssetIcon(
        "torchsnap-gadget://localhost/other/secret.svg".into(),
    ));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, &grants(&gid("zerotier")), &mut warnings);
    assert!(slot.is_none());
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("torchsnap-gadget://"));
    assert!(warnings[0].contains("URL"));
}

#[test]
fn a_template_icon_of_a_wasm_gadget_drops_the_icon_and_warns() {
    // The scheme is the host's own gadgets': a WASM gadget must not name
    // an arbitrary host file through it.
    let mut slot = Some(torchsnap_ui_kit::Icon::AssetIcon(
        "torchsnap-template-icon:///etc/secret.svg".into(),
    ));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, &grants(&gid("zerotier")), &mut warnings);
    assert!(slot.is_none());
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("torchsnap-template-icon://"));
}

#[test]
fn parent_segments_drop_the_icon_and_warn() {
    for path in [
        "../secret.svg",
        "assets/../../secret.svg",
        "assets/..",
        "..",
        "assets\\..\\secret.svg",
    ] {
        let mut slot = Some(torchsnap_ui_kit::Icon::AssetIcon(path.into()));
        let mut warnings = Vec::new();
        resolve_entry_icon(&mut slot, &grants(&gid("any-gadget")), &mut warnings);
        assert!(slot.is_none(), "`{path}` must drop the icon");
        assert_eq!(warnings.len(), 1, "`{path}`: {warnings:?}");
        assert!(warnings[0].contains("`..`"), "{}", warnings[0]);
    }
}

#[test]
fn a_backslash_drops_the_icon_and_warns() {
    for path in ["assets\\icon.svg", "icon.svg\\", "\\icon.svg"] {
        let mut slot = Some(torchsnap_ui_kit::Icon::AssetIcon(path.into()));
        let mut warnings = Vec::new();
        resolve_entry_icon(&mut slot, &grants(&gid("any-gadget")), &mut warnings);
        assert!(slot.is_none(), "`{path}` must drop the icon");
        assert_eq!(warnings.len(), 1, "`{path}`: {warnings:?}");
        assert!(warnings[0].contains("backslash"), "{}", warnings[0]);
    }
}

#[test]
fn a_colon_before_the_first_slash_drops_the_icon_and_warns() {
    for path in ["C:icon.svg", "a:b/c.svg", "data:image/png", "x:"] {
        let mut slot = Some(torchsnap_ui_kit::Icon::AssetIcon(path.into()));
        let mut warnings = Vec::new();
        resolve_entry_icon(&mut slot, &grants(&gid("any-gadget")), &mut warnings);
        assert!(slot.is_none(), "`{path}` must drop the icon");
        assert_eq!(warnings.len(), 1, "`{path}`: {warnings:?}");
        assert!(warnings[0].contains("colon"), "{}", warnings[0]);
    }
}

#[test]
fn a_colon_after_the_first_slash_is_part_of_a_file_name() {
    let path = "assets/12:30.svg";
    let mut slot = Some(torchsnap_ui_kit::Icon::AssetIcon(path.into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, &grants(&gid("any-gadget")), &mut warnings);
    assert!(
        matches!(&slot, Some(torchsnap_ui_kit::Icon::AssetIcon(p)) if p.ends_with(path)),
        "{slot:?}"
    );
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn dots_inside_a_segment_are_not_a_parent_segment() {
    for path in [
        "assets/..hidden/icon.svg",
        "assets/icon..svg",
        "assets/a../b.svg",
    ] {
        let mut slot = Some(torchsnap_ui_kit::Icon::AssetIcon(path.into()));
        let mut warnings = Vec::new();
        resolve_entry_icon(&mut slot, &grants(&gid("any-gadget")), &mut warnings);
        assert!(
            matches!(&slot, Some(torchsnap_ui_kit::Icon::AssetIcon(p)) if p.ends_with(path)),
            "`{path}` stays a relative asset path, got {slot:?}"
        );
        assert!(warnings.is_empty(), "`{path}`: {warnings:?}");
    }
}

#[test]
fn non_asset_icon_variants_are_untouched() {
    let mut slot = Some(torchsnap_ui_kit::Icon::HeroIcon("globe-alt".into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, &grants(&gid("zerotier")), &mut warnings);
    assert!(matches!(&slot, Some(torchsnap_ui_kit::Icon::HeroIcon(s)) if s == "globe-alt"));
    assert!(warnings.is_empty());
}

#[test]
fn a_data_url_over_the_size_limit_is_dropped_with_a_warning() {
    let mut slot = Some(torchsnap_ui_kit::Icon::DataUrl("x".repeat(
        torchsnap_gadget_services::host_api::commands::types::MAX_DATA_URL_BYTES + 1,
    )));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, &grants(&gid("zerotier")), &mut warnings);
    assert_eq!(slot, None);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("data URL"), "{warnings:?}");
}

#[test]
fn a_data_url_at_the_size_limit_passes_unchanged() {
    let url = "x".repeat(torchsnap_gadget_services::host_api::commands::types::MAX_DATA_URL_BYTES);
    let mut slot = Some(torchsnap_ui_kit::Icon::DataUrl(url.clone()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, &grants(&gid("zerotier")), &mut warnings);
    assert_eq!(slot, Some(torchsnap_ui_kit::Icon::DataUrl(url)));
    assert!(warnings.is_empty());
}

#[test]
fn host_favicon_url_passes_through_unchanged() {
    // Regression: host-issued favicons travel as
    // `torchsnap-favicon://localhost/<key>.<ext>` URLs from
    // the website-metadata service through the gadget's
    // search response back to the host. The resolver must
    // pass these through unchanged — they're host-managed,
    // not gadget-issued. Before this rule existed, the
    // generic `://` arm classified them as `QualifiedUrl`
    // and dropped the icon, leaving the launcher to render
    // the `command-line` HeroIcon fallback for every URL/
    // bang result.
    let key = torchsnap_storage::StorageKey::new("https://example.test/icon.png");
    let original =
        torchsnap_gadget_services::network::website_metadata::favicon_url::host_favicon_url(
            &key, "webp",
        );
    let original = original.as_str();
    let mut slot = Some(torchsnap_ui_kit::Icon::AssetIcon(original.into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, &with_favicons(&gid("any-gadget")), &mut warnings);

    match &slot {
        Some(torchsnap_ui_kit::Icon::AssetIcon(p)) => assert_eq!(p, original),
        other => panic!("host-favicon URL must survive as AssetIcon, got {other:?}"),
    }
    assert!(
        warnings.is_empty(),
        "host-favicon URL must not produce warnings, got: {warnings:?}",
    );
}

#[test]
fn a_favicon_without_the_website_metadata_permission_is_dropped_with_a_warning() {
    let key = torchsnap_storage::StorageKey::new("https://example.test/icon.png");
    let url = torchsnap_gadget_services::network::website_metadata::favicon_url::host_favicon_url(
        &key, "png",
    );
    let mut slot = Some(torchsnap_ui_kit::Icon::AssetIcon(url));
    let mut warnings = Vec::new();

    resolve_entry_icon(&mut slot, &grants(&gid("any-gadget")), &mut warnings);

    assert_eq!(slot, None);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("website-metadata"), "{}", warnings[0]);
}

#[test]
fn a_favicon_url_that_names_no_cache_file_is_dropped_with_a_warning() {
    let key = torchsnap_storage::StorageKey::new("https://example.test/icon.png");
    let hex: &str = &key;
    let cases = [
        "torchsnap-favicon://localhost/a.png".to_string(),
        "torchsnap-favicon://localhost/../../x.png".to_string(),
        format!("torchsnap-favicon://localhost/{hex}.exe"),
        format!("torchsnap-favicon://localhost/{}.png", hex.to_uppercase()),
        format!("torchsnap-favicon://localhost//etc/{hex}.png"),
    ];
    for url in cases {
        let mut slot = Some(torchsnap_ui_kit::Icon::AssetIcon(url.clone()));
        let mut warnings = Vec::new();

        resolve_entry_icon(&mut slot, &with_favicons(&gid("any-gadget")), &mut warnings);

        assert!(slot.is_none(), "{url} must lose its icon");
        assert_eq!(
            warnings,
            vec![format!(
                "AssetIcon path `{url}` is no favicon of the host cache; \
                     dropping icon."
            )]
        );
    }
}

// =====================================================
// resolve_entry_icon — AppIcon
// =====================================================

/// Stub [`ResolveAppIcon`] for tests. Returns a fixed value
/// (or `None`) and records the arguments of its last call.
struct StubAppIconResolver {
    result: Option<String>,
    last_call: std::cell::RefCell<Option<(String, String)>>,
}

impl StubAppIconResolver {
    fn returning(result: Option<&str>) -> Self {
        Self {
            result: result.map(str::to_string),
            last_call: std::cell::RefCell::new(None),
        }
    }
}

impl ResolveAppIcon for StubAppIconResolver {
    fn resolve(&self, gadget_id: &GadgetId, identifier: &str) -> Option<String> {
        *self.last_call.borrow_mut() = Some((gadget_id.to_string(), identifier.to_string()));
        self.result.clone()
    }
}

#[test]
fn app_icon_with_resolver_rewrites_to_cached_asset_path() {
    let resolver = StubAppIconResolver::returning(Some("/cache/gadget/abc.webp"));
    let mut slot = Some(torchsnap_ui_kit::Icon::AppIcon("com.if.Amphetamine".into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(
        &mut slot,
        &with_apps(&gid("awake"), &resolver),
        &mut warnings,
    );
    match slot {
        Some(torchsnap_ui_kit::Icon::AssetIcon(p)) => assert_eq!(p, "/cache/gadget/abc.webp"),
        other => panic!("expected AssetIcon, got {other:?}"),
    }
    assert!(
        warnings.is_empty(),
        "no warnings expected, got {warnings:?}"
    );
}

#[test]
fn app_icon_resolver_receives_gadget_id_and_identifier() {
    let resolver = StubAppIconResolver::returning(Some("/cache/gadget/abc.webp"));
    let mut slot = Some(torchsnap_ui_kit::Icon::AppIcon("com.if.Amphetamine".into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(
        &mut slot,
        &with_apps(&gid("awake"), &resolver),
        &mut warnings,
    );
    assert_eq!(
        resolver.last_call.borrow().as_ref(),
        Some(&("awake".to_string(), "com.if.Amphetamine".to_string()))
    );
}

#[test]
fn app_icon_unresolvable_drops_icon_and_warns() {
    let resolver = StubAppIconResolver::returning(None);
    let mut slot = Some(torchsnap_ui_kit::Icon::AppIcon(
        "com.example.Missing".into(),
    ));
    let mut warnings = Vec::new();
    resolve_entry_icon(
        &mut slot,
        &with_apps(&gid("awake"), &resolver),
        &mut warnings,
    );
    assert!(slot.is_none(), "unresolvable app icon must drop the icon");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("com.example.Missing"));
}

#[test]
fn app_icon_without_resolver_drops_icon_and_warns_about_permission() {
    let mut slot = Some(torchsnap_ui_kit::Icon::AppIcon("com.if.Amphetamine".into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, &grants(&gid("awake")), &mut warnings);
    assert!(slot.is_none(), "missing resolver must drop the icon");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("app-icons"));
}

#[test]
fn non_app_icon_variants_untouched_with_resolver_present() {
    let resolver = StubAppIconResolver::returning(Some("/should/not/be/used.webp"));

    let mut hero_slot = Some(torchsnap_ui_kit::Icon::HeroIcon("globe-alt".into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(
        &mut hero_slot,
        &with_apps(&gid("zerotier"), &resolver),
        &mut warnings,
    );
    assert!(matches!(&hero_slot, Some(torchsnap_ui_kit::Icon::HeroIcon(s)) if s == "globe-alt"));

    let mut emoji_slot = Some(torchsnap_ui_kit::Icon::Emoji("🔥".into()));
    resolve_entry_icon(
        &mut emoji_slot,
        &with_apps(&gid("zerotier"), &resolver),
        &mut warnings,
    );
    assert!(matches!(&emoji_slot, Some(torchsnap_ui_kit::Icon::Emoji(s)) if s == "🔥"));

    let mut data_url_slot = Some(torchsnap_ui_kit::Icon::DataUrl(
        "data:image/png;base64,AA".into(),
    ));
    resolve_entry_icon(
        &mut data_url_slot,
        &with_apps(&gid("zerotier"), &resolver),
        &mut warnings,
    );
    assert!(matches!(
        &data_url_slot,
        Some(torchsnap_ui_kit::Icon::DataUrl(_))
    ));

    assert!(warnings.is_empty());
}

/// An `AppIcon` entry of a catalog, with and without a resolver, never
/// survives the pass.
#[test]
fn app_icon_never_survives_the_catalog_pass() {
    for resolver in [
        None,
        Some(StubAppIconResolver::returning(Some("/cache/icon.webp"))),
    ] {
        let resolver_ref = resolver.as_ref().map(|r| r as &dyn ResolveAppIcon);

        let mut catalog_entries = vec![native::CatalogEntry {
            id: ItemId::new("cat"),
            title: "Catalog Entry".to_string(),
            subtitle: None,
            icon: Some(torchsnap_ui_kit::Icon::AppIcon("com.if.Amphetamine".into())),
            keywords: vec![],
            actions: torchsnap_ui_kit::Actions::new(),
        }];
        let awake = gid("awake");
        let _warnings = resolve_catalog_entries_asset_icons(
            &mut catalog_entries,
            &IconGrants {
                app_icons: resolver_ref,
                ..grants(&awake)
            },
        );
        assert!(
            !matches!(
                catalog_entries[0].icon,
                Some(torchsnap_ui_kit::Icon::AppIcon(_))
            ),
            "the catalog entry still carries an AppIcon after resolution"
        );
    }
}
