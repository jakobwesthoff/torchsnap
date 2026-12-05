// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

// =====================================================
// The search response: two trees and a wake
// =====================================================

use torchsnap::gadget::tree as wit_tree;
use torchsnap_gadget_ui::wire::{WireNode, WireTree};
use torchsnap_gadget_ui::{Prop, Value};

fn wit_prop(name: &str, value: wit_tree::Value) -> wit_tree::Prop {
    wit_tree::Prop {
        name: name.to_owned(),
        value,
    }
}

fn wit_leaf(kind: &str) -> wit_tree::Node {
    wit_tree::Node {
        kind: kind.to_owned(),
        key: None,
        props: Vec::new(),
        children: Vec::new(),
    }
}

fn wit_tree_of(nodes: Vec<wit_tree::Node>) -> wit_tree::Tree {
    wit_tree::Tree {
        nodes,
        props: Vec::new(),
    }
}

fn response(
    results: Option<wit_tree::Tree>,
    inline: Option<wit_tree::Tree>,
    props: Vec<wit_tree::Prop>,
) -> wit::QueryResponse {
    wit::QueryResponse {
        results,
        inline,
        wake_gadget: false,
        props,
    }
}

#[test]
fn a_response_lifts_into_the_two_tables_in_the_validators_shape() {
    let tree = wit_tree::Tree {
        nodes: vec![
            wit_tree::Node {
                kind: "ts.results".into(),
                key: Some("k".into()),
                props: vec![
                    wit_prop("a", wit_tree::Value::Text("x".into())),
                    wit_prop("b", wit_tree::Value::Int(-3)),
                    wit_prop("c", wit_tree::Value::Float(0.5)),
                    wit_prop("d", wit_tree::Value::Flag(true)),
                    wit_prop("e", wit_tree::Value::Nodes(vec![1])),
                    wit_prop("f", wit_tree::Value::Texts(vec!["t".into()])),
                    wit_prop("g", wit_tree::Value::Ints(vec![1, 2])),
                    wit_prop("h", wit_tree::Value::Floats(vec![1.5])),
                    wit_prop("i", wit_tree::Value::Data(vec![9])),
                ],
                children: vec![1],
            },
            wit_leaf("ts.item"),
        ],
        props: vec![wit_prop("level", wit_tree::Value::Int(1))],
    };

    let (answer, wake) = lift_search_response(response(
        Some(tree),
        Some(wit_tree_of(vec![wit_leaf("ts.inline")])),
        vec![],
    ));

    assert!(!wake);
    let rows = answer.results.expect("a rows table");
    assert_eq!(
        rows,
        WireTree {
            nodes: vec![
                WireNode {
                    kind: "ts.results".into(),
                    key: Some("k".into()),
                    props: vec![
                        Prop::new("a", Value::Text("x".into())),
                        Prop::new("b", Value::Int(-3)),
                        Prop::new("c", Value::Float(0.5)),
                        Prop::new("d", Value::Flag(true)),
                        Prop::new("e", Value::Nodes(vec![1])),
                        Prop::new("f", Value::Texts(vec!["t".into()])),
                        Prop::new("g", Value::Ints(vec![1, 2])),
                        Prop::new("h", Value::Floats(vec![1.5])),
                        Prop::new("i", Value::Data(vec![9])),
                    ],
                    children: vec![1],
                },
                WireNode {
                    kind: "ts.item".into(),
                    key: None,
                    props: vec![],
                    children: vec![],
                },
            ],
            props: vec![Prop::new("level", Value::Int(1))],
        }
    );
    assert_eq!(
        answer.inline.expect("an inline table").nodes[0].kind,
        "ts.inline"
    );
}

#[test]
fn a_response_without_trees_lifts_into_an_answer_without_tables() {
    let (answer, wake) = lift_search_response(response(None, None, vec![]));
    assert!(answer.results.is_none());
    assert!(answer.inline.is_none());
    assert!(!wake);
}

#[test]
fn only_the_wake_gadget_field_asks_for_a_call() {
    let asking = |wake_gadget: bool, props: Vec<wit_tree::Prop>| {
        lift_search_response(wit::QueryResponse {
            wake_gadget,
            ..response(None, None, props)
        })
        .1
    };
    let old_flag = || vec![wit_prop("wake-gadget", wit_tree::Value::Flag(true))];

    assert!(asking(true, Vec::new()));
    assert!(!asking(false, Vec::new()));
    assert!(
        !asking(false, old_flag()),
        "a property of the old name asks for nothing"
    );
    assert!(asking(true, old_flag()));
}

// =====================================================
// PostAction conversion
// =====================================================

#[test]
fn every_wit_effect_decodes_to_the_model_effect_of_the_same_case() {
    use torchsnap::gadget::tree::{Prop, Value};
    use torchsnap::gadget::ui_types::{Effect as Wit, Extension, ViewRequest};
    use torchsnap_gadget_ui::{Effect, ViewRequest as ModelRequest};

    let wit = vec![
        Wit::Dismiss,
        Wit::CloseView,
        Wit::OpenView(ViewRequest {
            view: "history".into(),
            argument: Some("42".into()),
            query: Some("abc".into()),
            props: vec![],
        }),
        Wit::OpenView(ViewRequest {
            view: "plain".into(),
            argument: None,
            query: None,
            props: vec![],
        }),
        Wit::OpenSettings,
        Wit::ShowMessage("done".into()),
        Wit::SetQuery("q".into()),
        Wit::Select("k".into()),
        Wit::RerunQuery,
        Wit::ReportProblem("lost the daemon".into()),
        Wit::ClearProblem,
        Wit::Extension(Extension {
            kind: "future".into(),
            args: vec![
                Prop {
                    name: "n".into(),
                    value: Value::Int(3),
                },
                Prop {
                    name: "optional".into(),
                    value: Value::Flag(true),
                },
            ],
        }),
    ];

    let outcome = outcome_of(vec![wit], &torchsnap_console::Collector::new(true).log());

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
            Effect::RerunQuery,
            Effect::ReportProblem("lost the daemon".into()),
            Effect::ClearProblem,
            Effect::Extension {
                kind: "future".into(),
                args: vec![
                    torchsnap_gadget_ui::Prop::new("n", torchsnap_gadget_ui::Value::Int(3)),
                    torchsnap_gadget_ui::Prop::new(
                        "optional",
                        torchsnap_gadget_ui::Value::Flag(true)
                    ),
                ],
            },
        ]
    );
}

#[test]
fn a_view_request_with_props_is_decoded_without_them_and_logged_naming_the_gadget() {
    use torchsnap::gadget::tree::{Prop, Value};
    use torchsnap::gadget::ui_types::{Effect as Wit, ViewRequest};

    let collector = torchsnap_console::Collector::new(true);
    let request = |props| {
        Wit::OpenView(ViewRequest {
            view: "history".into(),
            argument: None,
            query: None,
            props,
        })
    };
    let wit = vec![
        request(vec![Prop {
            name: "n".into(),
            value: Value::Int(3),
        }]),
        request(vec![]),
    ];

    let outcome = outcome_of(vec![wit], &collector.log().for_gadget("things"));

    assert_eq!(outcome.effects.len(), 2);
    let records: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.effect")
        .collect();
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, torchsnap_console::Level::Warn);
    assert_eq!(records[0].gadget.as_deref(), Some("things"));
    assert!(
        records[0].message.contains("props"),
        "{}",
        records[0].message
    );
}

fn extension(kind: &str, optional: bool) -> torchsnap::gadget::ui_types::Effect {
    use torchsnap::gadget::tree::{Prop, Value};
    use torchsnap::gadget::ui_types::{Effect as Wit, Extension};
    Wit::Extension(Extension {
        kind: kind.into(),
        args: if optional {
            vec![Prop {
                name: "optional".into(),
                value: Value::Flag(true),
            }]
        } else {
            Vec::new()
        },
    })
}

/// A record of the host package ends in `props`: what a newer gadget
/// puts there is not read, and what the host sends has none.
#[test]
fn a_host_record_ignores_props_it_does_not_know() {
    use torchsnap::host::props::{Prop, Value};
    use torchsnap::host::{command, filesystem, frecency, http, website_metadata};

    let unknown = || {
        vec![Prop {
            name: "future".into(),
            value: Value::Text("x".into()),
        }]
    };

    // What a gadget sends: the props change nothing of the native request.
    let request = http::HttpRequest {
        url: "https://a.test/".into(),
        method: http::HttpMethod::Get,
        headers: vec![],
        body: None,
        timeout_ms: Some(5),
        max_body_bytes: Some(6),
        insecure_tls: true,
        props: unknown(),
    };
    let native: torchsnap_caps::HttpRequest = request.into();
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
        props: unknown(),
    };
    let native: torchsnap_caps::CommandOptions = options.into();
    assert_eq!(native.args, ["a"]);
    assert_eq!(native.timeout_ms, Some(7));

    // What the host sends: no props.
    let response: http::HttpResponse = torchsnap_caps::HttpResponse {
        status: 200,
        headers: vec![],
        body: vec![1],
    }
    .into();
    assert_eq!(response.status, 200);
    assert!(response.props.is_empty());

    let result: command::CommandResult = torchsnap_caps::CommandResult {
        exit_code: Some(0),
        signal: None,
        stdout: vec![],
        stderr: vec![],
        output_incomplete: false,
    }
    .into();
    assert!(result.props.is_empty());

    let metadata: filesystem::FileMetadata = torchsnap_caps::FileMetadata {
        size: 3,
        modified_unix_ms: 4,
        is_symlink: false,
    }
    .into();
    assert!(metadata.props.is_empty());

    let hit: website_metadata::LookupResult =
        torchsnap_network::website_metadata::LookupResult::Hit(
            torchsnap_network::website_metadata::WebsiteMetadata {
                title: Some("t".into()),
                description: None,
                favicon: torchsnap_host_api::commands::types::EntryIcon::AssetIcon("f".into()),
            },
        )
        .into();
    let website_metadata::LookupResult::Hit(entry) = hit else {
        panic!("a hit stays a hit");
    };
    assert!(entry.props.is_empty());

    let item: frecency::FrecencyItem = torchsnap_host_api::frecency::FrecencyItem {
        item_id: "k".into(),
        score: 9,
    }
    .into();
    assert_eq!(item.key, "k");
    assert!(item.props.is_empty());
}

#[test]
fn an_unknown_extension_drops_its_command_and_keeps_the_next() {
    use torchsnap::gadget::ui_types::Effect as Wit;
    use torchsnap_gadget_ui::Effect;

    let collector = torchsnap_console::Collector::new(true);
    let groups = vec![
        vec![Wit::Dismiss, extension("later", false)],
        vec![Wit::ShowMessage("kept".into())],
    ];

    let outcome = outcome_of(groups, &collector.log().for_gadget("things"));

    assert_eq!(outcome.effects, [Effect::ShowMessage("kept".into())]);
    let records: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.effect")
        .collect();
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, torchsnap_console::Level::Warn);
    assert!(
        records[0]
            .message
            .contains("`later` (1 command, 2 effects)"),
        "{}",
        records[0].message
    );
}

#[test]
fn several_dropped_commands_make_one_record_with_the_counts_per_kind() {
    use torchsnap::gadget::ui_types::Effect as Wit;

    let collector = torchsnap_console::Collector::new(true);
    let groups = vec![
        vec![Wit::Dismiss, extension("a", false)],
        vec![extension("b", false)],
        vec![Wit::ShowMessage("kept".into())],
        vec![extension("a", false), Wit::RerunQuery, Wit::ClearProblem],
    ];

    let outcome = outcome_of(groups, &collector.log());

    assert_eq!(outcome.effects.len(), 1);
    let records: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.effect")
        .collect();
    assert_eq!(records.len(), 1, "{records:#?}");
    let message = &records[0].message;
    assert!(message.contains("`a` (2 commands, 5 effects)"), "{message}");
    assert!(message.contains("`b` (1 command, 1 effect)"), "{message}");
}

#[test]
fn the_record_of_dropped_commands_names_eight_kinds_and_counts_the_rest() {
    use torchsnap::gadget::ui_types::Effect as Wit;

    let collector = torchsnap_console::Collector::new(true);
    let mut groups: Vec<Vec<Wit>> = (0..20)
        .map(|n| vec![extension(&format!("kind-{n:02}"), false), Wit::Dismiss])
        .collect();
    groups.push(vec![extension(&"x".repeat(300), false)]);

    let outcome = outcome_of(groups, &collector.log());

    assert!(outcome.effects.is_empty());
    let records: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.effect")
        .collect();
    assert_eq!(records.len(), 1, "{records:#?}");
    let message = &records[0].message;
    for n in 0..8 {
        assert!(
            message.contains(&format!("`kind-{n:02}` (1 command, 2 effects)")),
            "{message}"
        );
    }
    assert!(!message.contains("kind-08"), "{message}");
    // 12 more of the numbered kinds and the long one: 13 kinds, 13
    // commands, 25 effects.
    assert!(
        message.contains("and 13 more kinds (13 commands, 25 effects)"),
        "{message}"
    );
    assert!(!message.contains(&"x".repeat(100)), "{message}");
}

#[test]
fn a_long_kind_is_cut_in_the_record_of_dropped_commands() {
    let collector = torchsnap_console::Collector::new(true);
    let outcome = outcome_of(
        vec![vec![extension(&"y".repeat(500), false)]],
        &collector.log(),
    );
    assert!(outcome.effects.is_empty());
    let message = collector
        .records()
        .into_iter()
        .find(|record| record.target == "gadget.effect")
        .expect("a record")
        .message
        .clone();
    assert!(message.len() < 300, "{} bytes", message.len());
    assert!(message.contains("(1 command, 1 effect)"), "{message}");
}

/// The same cases as `Effect::required_extension` in the model crate, so
/// the host and the SDK judge a command alike.
#[test]
fn the_host_drops_a_command_by_the_rule_of_the_model_crate() {
    use torchsnap::gadget::tree::{Prop, Value};
    use torchsnap::gadget::ui_types::{Effect as Wit, Extension};

    let with_args = |args: Vec<Prop>| {
        Wit::Extension(Extension {
            kind: "later".into(),
            args,
        })
    };
    let flag = |value| Prop {
        name: "optional".into(),
        value: Value::Flag(value),
    };
    let text = Prop {
        name: "optional".into(),
        value: Value::Text("true".into()),
    };
    let cases = [
        (with_args(vec![flag(true)]), true),
        (with_args(vec![flag(false)]), false),
        (with_args(Vec::new()), false),
        (with_args(vec![text]), false),
        (Wit::Dismiss, true),
    ];
    for (effect, kept) in cases {
        let outcome = outcome_of(
            vec![vec![effect]],
            &torchsnap_console::Collector::new(true).log(),
        );
        assert_eq!(!outcome.effects.is_empty(), kept);
    }
}

#[test]
fn an_optional_extension_leaves_its_command_whole() {
    use torchsnap::gadget::ui_types::Effect as Wit;

    let collector = torchsnap_console::Collector::new(true);
    let groups = vec![vec![Wit::Dismiss, extension("later", true)]];

    let outcome = outcome_of(groups, &collector.log());

    assert_eq!(outcome.effects.len(), 2);
    assert!(
        collector
            .records()
            .iter()
            .all(|record| record.target != "gadget.effect")
    );
}

#[test]
fn commands_without_an_extension_keep_their_effects_in_order() {
    use torchsnap::gadget::ui_types::Effect as Wit;
    use torchsnap_gadget_ui::Effect;

    let groups = vec![
        vec![Wit::Dismiss, Wit::RerunQuery],
        vec![],
        vec![Wit::ShowMessage("m".into())],
    ];
    let outcome = outcome_of(groups, &torchsnap_console::Collector::new(true).log());
    assert_eq!(
        outcome.effects,
        [
            Effect::Dismiss,
            Effect::RerunQuery,
            Effect::ShowMessage("m".into())
        ]
    );
}

#[test]
fn an_empty_wit_answer_is_an_outcome_without_effects() {
    let console = torchsnap_console::Collector::new(true).log();
    assert_eq!(outcome_of(vec![], &console), native::NativeOutcome::none());
}

#[test]
fn every_wit_value_kind_decodes_to_the_model_value_of_the_same_kind() {
    use torchsnap::gadget::tree::Value as Wit;
    use torchsnap_gadget_ui::Value;
    let cases = [
        (Wit::Text("a".into()), Value::Text("a".into())),
        (Wit::Int(-1), Value::Int(-1)),
        (Wit::Float(1.5), Value::Float(1.5)),
        (Wit::Flag(true), Value::Flag(true)),
        (Wit::Nodes(vec![1, 2]), Value::Nodes(vec![1, 2])),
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

#[test]
fn relative_asset_path_is_rewritten_to_protocol_url() {
    let mut slot = Some(native::EntryIcon::AssetIcon("assets/icon.svg".into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, "zerotier", None, &mut warnings);
    match slot {
        Some(native::EntryIcon::AssetIcon(p)) => {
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
    let mut slot = Some(native::EntryIcon::AssetIcon(
        "/var/cache/favicon.png".into(),
    ));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, "any-gadget", None, &mut warnings);
    assert!(slot.is_none(), "absolute path must drop the icon");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("/var/cache/favicon.png"));
    assert!(warnings[0].contains("absolute"));
}

#[test]
fn absolute_windows_path_drops_icon_and_warns() {
    let mut slot = Some(native::EntryIcon::AssetIcon("C:\\cache\\fav.png".into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, "any-gadget", None, &mut warnings);
    assert!(slot.is_none(), "absolute path must drop the icon");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("C:\\cache\\fav.png"));
}

#[test]
fn already_qualified_url_drops_icon_and_warns() {
    // Layering: gadgets must not reach across to other
    // gadgets' archives by hand-crafting protocol URLs.
    let mut slot = Some(native::EntryIcon::AssetIcon(
        "torchsnap-gadget://localhost/other/secret.svg".into(),
    ));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, "zerotier", None, &mut warnings);
    assert!(slot.is_none());
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("torchsnap-gadget://"));
    assert!(warnings[0].contains("URL"));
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
        let mut slot = Some(native::EntryIcon::AssetIcon(path.into()));
        let mut warnings = Vec::new();
        resolve_entry_icon(&mut slot, "any-gadget", None, &mut warnings);
        assert!(slot.is_none(), "`{path}` must drop the icon");
        assert_eq!(warnings.len(), 1, "`{path}`: {warnings:?}");
        assert!(warnings[0].contains("`..`"), "{}", warnings[0]);
    }
}

#[test]
fn a_backslash_drops_the_icon_and_warns() {
    for path in ["assets\\icon.svg", "icon.svg\\", "\\icon.svg"] {
        let mut slot = Some(native::EntryIcon::AssetIcon(path.into()));
        let mut warnings = Vec::new();
        resolve_entry_icon(&mut slot, "any-gadget", None, &mut warnings);
        assert!(slot.is_none(), "`{path}` must drop the icon");
        assert_eq!(warnings.len(), 1, "`{path}`: {warnings:?}");
        assert!(warnings[0].contains("backslash"), "{}", warnings[0]);
    }
}

#[test]
fn a_colon_before_the_first_slash_drops_the_icon_and_warns() {
    for path in ["C:icon.svg", "a:b/c.svg", "data:image/png", "x:"] {
        let mut slot = Some(native::EntryIcon::AssetIcon(path.into()));
        let mut warnings = Vec::new();
        resolve_entry_icon(&mut slot, "any-gadget", None, &mut warnings);
        assert!(slot.is_none(), "`{path}` must drop the icon");
        assert_eq!(warnings.len(), 1, "`{path}`: {warnings:?}");
        assert!(warnings[0].contains("colon"), "{}", warnings[0]);
    }
}

#[test]
fn a_colon_after_the_first_slash_is_part_of_a_file_name() {
    let path = "assets/12:30.svg";
    let mut slot = Some(native::EntryIcon::AssetIcon(path.into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, "any-gadget", None, &mut warnings);
    assert!(
        matches!(&slot, Some(native::EntryIcon::AssetIcon(p)) if p.ends_with(path)),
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
        let mut slot = Some(native::EntryIcon::AssetIcon(path.into()));
        let mut warnings = Vec::new();
        resolve_entry_icon(&mut slot, "any-gadget", None, &mut warnings);
        assert!(
            matches!(&slot, Some(native::EntryIcon::AssetIcon(p)) if p.ends_with(path)),
            "`{path}` stays a relative asset path, got {slot:?}"
        );
        assert!(warnings.is_empty(), "`{path}`: {warnings:?}");
    }
}

#[test]
fn non_asset_icon_variants_are_untouched() {
    let mut slot = Some(native::EntryIcon::HeroIcon("globe-alt".into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, "zerotier", None, &mut warnings);
    assert!(matches!(&slot, Some(native::EntryIcon::HeroIcon(s)) if s == "globe-alt"));
    assert!(warnings.is_empty());
}

#[test]
fn a_data_url_over_the_size_limit_is_dropped_with_a_warning() {
    let mut slot = Some(native::EntryIcon::DataUrl(
        "x".repeat(torchsnap_host_api::commands::types::MAX_DATA_URL_BYTES + 1),
    ));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, "zerotier", None, &mut warnings);
    assert_eq!(slot, None);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("data URL"), "{warnings:?}");
}

#[test]
fn a_data_url_at_the_size_limit_passes_unchanged() {
    let url = "x".repeat(torchsnap_host_api::commands::types::MAX_DATA_URL_BYTES);
    let mut slot = Some(native::EntryIcon::DataUrl(url.clone()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, "zerotier", None, &mut warnings);
    assert_eq!(slot, Some(native::EntryIcon::DataUrl(url)));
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
    let original = torchsnap_network::website_metadata::favicon_url::host_favicon_url(&key, "webp");
    let original = original.as_str();
    let mut slot = Some(native::EntryIcon::AssetIcon(original.into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, "any-gadget", None, &mut warnings);

    match &slot {
        Some(native::EntryIcon::AssetIcon(p)) => assert_eq!(p, original),
        other => panic!("host-favicon URL must survive as AssetIcon, got {other:?}"),
    }
    assert!(
        warnings.is_empty(),
        "host-favicon URL must not produce warnings, got: {warnings:?}",
    );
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
        let mut slot = Some(native::EntryIcon::AssetIcon(url.clone()));
        let mut warnings = Vec::new();

        resolve_entry_icon(&mut slot, "any-gadget", None, &mut warnings);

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
    fn resolve(&self, gadget_id: &str, identifier: &str) -> Option<String> {
        *self.last_call.borrow_mut() = Some((gadget_id.to_string(), identifier.to_string()));
        self.result.clone()
    }
}

#[test]
fn app_icon_with_resolver_rewrites_to_cached_asset_path() {
    let resolver = StubAppIconResolver::returning(Some("/cache/gadget/abc.webp"));
    let mut slot = Some(native::EntryIcon::AppIcon("com.if.Amphetamine".into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, "awake", Some(&resolver), &mut warnings);
    match slot {
        Some(native::EntryIcon::AssetIcon(p)) => assert_eq!(p, "/cache/gadget/abc.webp"),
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
    let mut slot = Some(native::EntryIcon::AppIcon("com.if.Amphetamine".into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, "awake", Some(&resolver), &mut warnings);
    assert_eq!(
        resolver.last_call.borrow().as_ref(),
        Some(&("awake".to_string(), "com.if.Amphetamine".to_string()))
    );
}

#[test]
fn app_icon_unresolvable_drops_icon_and_warns() {
    let resolver = StubAppIconResolver::returning(None);
    let mut slot = Some(native::EntryIcon::AppIcon("com.example.Missing".into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, "awake", Some(&resolver), &mut warnings);
    assert!(slot.is_none(), "unresolvable app icon must drop the icon");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("com.example.Missing"));
}

#[test]
fn app_icon_without_resolver_drops_icon_and_warns_about_permission() {
    let mut slot = Some(native::EntryIcon::AppIcon("com.if.Amphetamine".into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut slot, "awake", None, &mut warnings);
    assert!(slot.is_none(), "missing resolver must drop the icon");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("app-icons"));
}

#[test]
fn non_app_icon_variants_untouched_with_resolver_present() {
    let resolver = StubAppIconResolver::returning(Some("/should/not/be/used.webp"));

    let mut hero_slot = Some(native::EntryIcon::HeroIcon("globe-alt".into()));
    let mut warnings = Vec::new();
    resolve_entry_icon(&mut hero_slot, "zerotier", Some(&resolver), &mut warnings);
    assert!(matches!(&hero_slot, Some(native::EntryIcon::HeroIcon(s)) if s == "globe-alt"));

    let mut emoji_slot = Some(native::EntryIcon::Emoji("🔥".into()));
    resolve_entry_icon(&mut emoji_slot, "zerotier", Some(&resolver), &mut warnings);
    assert!(matches!(&emoji_slot, Some(native::EntryIcon::Emoji(s)) if s == "🔥"));

    let mut data_url_slot = Some(native::EntryIcon::DataUrl(
        "data:image/png;base64,AA".into(),
    ));
    resolve_entry_icon(
        &mut data_url_slot,
        "zerotier",
        Some(&resolver),
        &mut warnings,
    );
    assert!(matches!(
        &data_url_slot,
        Some(native::EntryIcon::DataUrl(_))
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
            id: "cat".to_string(),
            title: "Catalog Entry".to_string(),
            subtitle: None,
            icon: Some(native::EntryIcon::AppIcon("com.if.Amphetamine".into())),
            keywords: vec![],
            actions: native::EntryActions::new(),
        }];
        let _warnings =
            resolve_catalog_entries_asset_icons(&mut catalog_entries, "awake", resolver_ref);
        assert!(
            !matches!(catalog_entries[0].icon, Some(native::EntryIcon::AppIcon(_))),
            "the catalog entry still carries an AppIcon after resolution"
        );
    }
}
