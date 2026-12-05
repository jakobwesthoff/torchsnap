// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// WASM Component Bindings
//
// Generates typed Rust bindings from the WIT definitions via
// `wasmtime::component::bindgen!`. This produces:
//
// - A `Gadget` struct with methods to call guest exports
//   (e.g., `call_enable`, `call_entries`, `call_execute`)
// - Traits for each host import interface that we implement
//   on the store state (e.g., `logging::Host`)
// - Typed records/enums mirroring the WIT definitions
//
// This module also provides `From` conversions between the
// generated types and the native `commands::types` used by
// the rest of the application.
// =========================================================

wasmtime::component::bindgen!({
    path: "../../gadgets/gadget-sdk/wit",
    world: "gadget",
    // Tell wit-bindgen to use our concrete `SqlHandleEntry`
    // type as the resource representation for the
    // `sql-storage.sql-handle` resource. By default, bindgen
    // generates an empty unit struct — `with` lets us
    // swap in a real type carrying the `Arc<SqlStorage>`
    // associated with each outstanding handle.
    with: {
        "torchsnap:host/sql-storage.sql-handle": super::runtime::SqlHandleEntry,
    },
    // Opening a handle can fail when the gadget holds more than the
    // resource table takes. The WIT function has no error case, so the
    // failure traps the gadget's call instead of panicking the host.
    // An opener call that reaches the call's ceiling or is cut when the
    // gadget is turned off traps the call too.
    imports: {
        "torchsnap:host/sql-storage.connection": trappable,
        "torchsnap:host/opener": trappable,
        // A statement that runs past its call's limit is given up, and the
        // call ends with a trap like any call past its limit.
        "torchsnap:host/sql-storage.[method]sql-handle.execute": trappable,
        "torchsnap:host/sql-storage.[method]sql-handle.query": trappable,
    },
});

// =========================================================
// Empty `Host` impls for the type-only interfaces
// =========================================================
//
// These interfaces expose only variant/record definitions, no
// functions. wasmtime bindgen still generates a `Host` trait for
// each (with no methods) and the world's `add_to_linker` pass
// requires every imported interface to have an impl.

use crate::wasm::runtime::GadgetState;

impl torchsnap::gadget::types::Host for GadgetState {}
impl torchsnap::gadget::tree::Host for GadgetState {}
impl torchsnap::gadget::ui_types::Host for GadgetState {}
impl torchsnap::host::http_types::Host for GadgetState {}
impl torchsnap::host::command_types::Host for GadgetState {}

// =========================================================
// Type Conversions: WIT types → native types
// =========================================================

// All search/UI types now live inside the `search` guest
// interface, not a separate imported `types` interface — see
// ADR 0029. Because `search` is a guest export from the
// host's perspective, its generated module lives under
// `exports::torchsnap::gadget::search` instead of the
// import-side path the old `types` interface used.
use crate::commands::types as native;
use exports::torchsnap::gadget::search as wit;

// =========================================================
// Frecency: host → WIT
//
// The `frecency` import lets gadgets read their own top-N
// items from the host's frecency store. Host items come out
// of `GadgetFrecency::top_items` as the native `FrecencyItem`
// struct; this conversion maps them onto the bindgen-
// generated record so the Host impl can return them across
// the WIT boundary directly.
// =========================================================

impl From<crate::frecency::FrecencyItem> for torchsnap::host::frecency::FrecencyItem {
    fn from(item: crate::frecency::FrecencyItem) -> Self {
        torchsnap::host::frecency::FrecencyItem {
            item_id: item.item_id,
            score: item.score,
        }
    }
}

impl From<wit::EntryIcon> for native::EntryIcon {
    fn from(icon: wit::EntryIcon) -> Self {
        match icon {
            wit::EntryIcon::HeroIcon(name) => native::EntryIcon::HeroIcon(name),
            wit::EntryIcon::DataUrl(data) => native::EntryIcon::DataUrl(data),
            wit::EntryIcon::AssetIcon(path) => native::EntryIcon::AssetIcon(path),
            wit::EntryIcon::Emoji(emoji) => native::EntryIcon::Emoji(emoji),
            wit::EntryIcon::AppIcon(identifier) => native::EntryIcon::AppIcon(identifier),
        }
    }
}

impl From<native::EntryIcon> for wit::EntryIcon {
    fn from(icon: native::EntryIcon) -> Self {
        match icon {
            native::EntryIcon::HeroIcon(name) => wit::EntryIcon::HeroIcon(name),
            native::EntryIcon::DataUrl(data) => wit::EntryIcon::DataUrl(data),
            native::EntryIcon::AssetIcon(path) => wit::EntryIcon::AssetIcon(path),
            native::EntryIcon::Emoji(emoji) => wit::EntryIcon::Emoji(emoji),
            native::EntryIcon::AppIcon(identifier) => wit::EntryIcon::AppIcon(identifier),
        }
    }
}

// Actions carry the component's command strings unchanged; the
// host never decodes them. Keys and default labels come from the
// launcher's slot table, so nothing is filled in here.
impl From<torchsnap::gadget::types::Action> for native::Action {
    fn from(action: torchsnap::gadget::types::Action) -> Self {
        native::Action {
            label: action.label,
            command: action.command,
        }
    }
}

impl From<wit::EntryActions> for native::EntryActions {
    fn from(actions: wit::EntryActions) -> Self {
        native::EntryActions {
            primary: actions.primary.map(Into::into),
            secondary: actions.secondary.map(Into::into),
            copy: actions.copy.map(Into::into),
            reveal: actions.reveal.map(Into::into),
            delete: actions.delete.map(Into::into),
            open_settings: actions.open_settings.map(Into::into),
        }
    }
}

impl From<wit::CatalogEntry> for native::CatalogEntry {
    fn from(entry: wit::CatalogEntry) -> Self {
        native::CatalogEntry {
            id: entry.id,
            title: entry.title,
            subtitle: entry.subtitle,
            icon: entry.icon.map(Into::into),
            keywords: entry.keywords,
            actions: entry.actions.into(),
        }
    }
}

impl From<torchsnap::gadget::tree::Value> for torchsnap_gadget_ui::Value {
    fn from(value: torchsnap::gadget::tree::Value) -> Self {
        use torchsnap::gadget::tree::Value as Wit;
        match value {
            Wit::Text(v) => Self::Text(v),
            Wit::Int(v) => Self::Int(v),
            Wit::Float(v) => Self::Float(v),
            Wit::Flag(v) => Self::Flag(v),
            Wit::Nodes(v) => Self::Nodes(v),
            Wit::Texts(v) => Self::Texts(v),
            Wit::Ints(v) => Self::Ints(v),
            Wit::Floats(v) => Self::Floats(v),
            Wit::Data(v) => Self::Data(v),
        }
    }
}

impl From<torchsnap::gadget::tree::Prop> for torchsnap_gadget_ui::Prop {
    fn from(prop: torchsnap::gadget::tree::Prop) -> Self {
        torchsnap_gadget_ui::Prop::new(prop.name, prop.value.into())
    }
}

impl From<torchsnap::gadget::ui_types::Effect> for torchsnap_gadget_ui::Effect {
    fn from(effect: torchsnap::gadget::ui_types::Effect) -> Self {
        use torchsnap::gadget::ui_types::Effect as Wit;
        match effect {
            Wit::Dismiss => Self::Dismiss,
            Wit::Close => Self::Close,
            Wit::OpenView(request) => {
                let mut view = torchsnap_gadget_ui::ViewRequest::named(request.view);
                if let Some(argument) = request.argument {
                    view = view.argument(argument);
                }
                if let Some(query) = request.query {
                    view = view.query(query);
                }
                Self::OpenView(view)
            }
            Wit::OpenSettings => Self::OpenSettings,
            Wit::ShowMessage(text) => Self::ShowMessage(text),
            Wit::SetQuery(text) => Self::SetQuery(text),
            Wit::Select(key) => Self::Select(key),
            Wit::RefreshSearch => Self::RefreshSearch,
            Wit::ReportProblem(text) => Self::ReportProblem(text),
            Wit::ClearProblem => Self::ClearProblem,
            Wit::Extension(extension) => Self::Extension {
                kind: extension.kind,
                args: extension.args.into_iter().map(Into::into).collect(),
            },
        }
    }
}

/// What a gadget's `execute` or `shortcut-pressed` answered: the effects
/// of the gadget's own UI. A gadget has no way to ask for the host's own
/// share (quit, devtools).
pub(crate) fn outcome_of(
    effects: Vec<torchsnap::gadget::ui_types::Effect>,
    console: &crate::console::Log,
) -> native::NativeOutcome {
    // `props` is room for what later versions add. The host does not read
    // them, and a gadget that sets them learns so here.
    for effect in &effects {
        if let torchsnap::gadget::ui_types::Effect::OpenView(request) = effect
            && !request.props.is_empty()
        {
            crate::record!(
                console,
                Warn,
                "gadget.effect",
                view = request.view.as_str();
                "Ignored the props of the request for the view {}: this host does not read them",
                request.view
            );
        }
    }
    native::NativeOutcome {
        effects: effects.into_iter().map(Into::into).collect(),
        host: None,
    }
}

impl From<torchsnap::gadget::tree::Node> for torchsnap_gadget_ui::wire::WireNode {
    fn from(node: torchsnap::gadget::tree::Node) -> Self {
        Self {
            kind: node.kind,
            key: node.key,
            props: node.props.into_iter().map(Into::into).collect(),
            children: node.children,
        }
    }
}

impl From<torchsnap::gadget::tree::Tree> for torchsnap_gadget_ui::wire::WireTree {
    fn from(tree: torchsnap::gadget::tree::Tree) -> Self {
        Self {
            root: tree.root,
            nodes: tree.nodes.into_iter().map(Into::into).collect(),
            props: tree.props.into_iter().map(Into::into).collect(),
        }
    }
}

/// The two tables of a search response and whether it asks the host to
/// call the gadget again: its `wake-gadget` property says tasks the search
/// started were still ready when the call had to stop.
pub(crate) fn lift_search_response(
    response: wit::SearchResponse,
) -> (super::ui_tree::SearchAnswer, bool) {
    let wake = response.props.iter().any(|prop| {
        prop.name == "wake-gadget"
            && matches!(prop.value, torchsnap::gadget::tree::Value::Flag(true))
    });
    let answer = super::ui_tree::SearchAnswer {
        results: response.results.map(Into::into),
        inline: response.inline.map(Into::into),
    };
    (answer, wake)
}

// =========================================================
// Icon resolution on the response path
//
// `AssetIcon` carries one of three things:
//
// 1. Gadget-relative paths (`assets/icon.svg`). Gadgets
//    bundle assets inside their `.torchsnap` archive and
//    reference them by relative path. We rewrite these into
//    `torchsnap-gadget://localhost/<gadget-id>/<path>` URLs
//    so a handler of the gadget asset URI scheme can serve
//    them to the launcher. `torchsnap-app` reads the file from the
//    gadget's directory and shows the fallback icon when it cannot.
//
// 2. `torchsnap-favicon://localhost/<key>.<ext>` URLs
//    produced by `WebsiteMetadataService`. The host owns
//    the scheme and serves bytes from the favicon cache. These travel
//    host → guest → host (the gadget embeds the URL the
//    host handed it back into the search response). A gadget
//    can write any text behind the scheme, so only a URL
//    `parse_host_favicon_url` accepts (a 64-character hex key and an
//    extension the store writes) passes; the icon of any other is
//    dropped with a warning.
//
// 3. Anything else — absolute filesystem paths, arbitrary
//    qualified URLs from gadgets. Rejected: the icon is
//    dropped (`None`) and a warning is recorded for the
//    caller to log. Gadgets have no business pointing
//    `AssetIcon` at arbitrary host filesystem locations or
//    cross-gadget protocol URLs; the host-favicon scheme is
//    the one whitelisted exception.
//
// `AppIcon` carries a platform-native application identifier
// rather than a path. An injected [`ResolveAppIcon`] turns it
// into an absolute cached icon path, which is then assigned
// directly into the `AssetIcon` slot — that path is
// host-resolved, not gadget-authored, so it skips the
// `classify_gadget_asset_path` validation above. Without a
// resolver, or when the resolver can't find the application,
// the icon is dropped and a warning is recorded.
// =========================================================

use crate::network::website_metadata::favicon_url::{HOST_FAVICON_SCHEME, parse_host_favicon_url};

/// Resolves a platform-native application identifier (on macOS a
/// bundle identifier) to the absolute path of a cached icon file
/// for that application. Returns `None` when the identifier can't
/// be resolved to an installed application.
pub trait ResolveAppIcon {
    fn resolve(&self, gadget_id: &str, identifier: &str) -> Option<String>;
}

/// Rewrite gadget-relative `AssetIcon` paths and resolve `AppIcon`
/// entries in catalog entries. Returns warning messages for any rejected
/// icons, for the caller to route to the gadget's log.
#[must_use = "warnings should be surfaced to the gadget's log"]
pub fn resolve_catalog_entries_asset_icons(
    entries: &mut [native::CatalogEntry],
    gadget_id: &str,
    app_icons: Option<&dyn ResolveAppIcon>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    for entry in entries {
        resolve_entry_icon(&mut entry.icon, gadget_id, app_icons, &mut warnings);
    }
    warnings
}

pub(crate) fn resolve_entry_icon(
    slot: &mut Option<native::EntryIcon>,
    gadget_id: &str,
    app_icons: Option<&dyn ResolveAppIcon>,
    warnings: &mut Vec<String>,
) {
    if let Some(native::EntryIcon::AppIcon(identifier)) = slot.as_ref() {
        // Cloned so the identifier is still available for the warning
        // message after `slot` is reassigned below.
        let identifier = identifier.clone();
        match app_icons.and_then(|r| r.resolve(gadget_id, &identifier)) {
            Some(cached_path) => *slot = Some(native::EntryIcon::AssetIcon(cached_path)),
            None if app_icons.is_none() => {
                warnings.push(format!(
                    "AppIcon `{identifier}` requires the `icon-cache` permission; \
                     dropping icon."
                ));
                *slot = None;
            }
            None => {
                warnings.push(format!(
                    "app icon for `{identifier}` could not be resolved; dropping icon."
                ));
                *slot = None;
            }
        }
        return;
    }

    let path = match slot.as_mut() {
        Some(native::EntryIcon::AssetIcon(path)) => path,
        _ => return,
    };
    match classify_gadget_asset_path(path) {
        AssetPathClass::Relative => {
            *path = format!("torchsnap-gadget://localhost/{gadget_id}/{path}");
        }
        AssetPathClass::HostFavicon => {
            // A host-issued URL passes through unchanged.
        }
        AssetPathClass::InvalidHostFavicon => {
            warnings.push(format!(
                "AssetIcon path `{path}` is no favicon of the host cache; \
                 dropping icon."
            ));
            *slot = None;
        }
        AssetPathClass::AbsolutePath => {
            warnings.push(format!(
                "AssetIcon path `{path}` is absolute; gadgets must reference \
                 bundled assets with a relative path (e.g. `assets/icon.svg`). \
                 Dropping icon."
            ));
            *slot = None;
        }
        AssetPathClass::QualifiedUrl => {
            warnings.push(format!(
                "AssetIcon path `{path}` is a fully-qualified URL; gadgets \
                 must reference bundled assets with a relative path (e.g. \
                 `assets/icon.svg`). Dropping icon."
            ));
            *slot = None;
        }
        AssetPathClass::ParentSegment => {
            warnings.push(format!(
                "AssetIcon path `{path}` has a `..` segment; gadgets must \
                 reference bundled assets inside their own archive. \
                 Dropping icon."
            ));
            *slot = None;
        }
    }
}

enum AssetPathClass {
    Relative,
    AbsolutePath,
    QualifiedUrl,
    HostFavicon,
    InvalidHostFavicon,
    ParentSegment,
}

fn classify_gadget_asset_path(path: &str) -> AssetPathClass {
    // Match the host-favicon scheme before the generic `://`
    // arm so it doesn't fall through to `QualifiedUrl`.
    if path.starts_with(HOST_FAVICON_SCHEME) {
        return if parse_host_favicon_url(path).is_some() {
            AssetPathClass::HostFavicon
        } else {
            AssetPathClass::InvalidHostFavicon
        };
    }
    if path.contains("://") {
        return AssetPathClass::QualifiedUrl;
    }
    if path.starts_with('/') {
        return AssetPathClass::AbsolutePath;
    }
    let bytes = path.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return AssetPathClass::AbsolutePath;
    }
    // The archive reader's containment check also stops `..`; refusing it
    // here keeps the rule from resting on that one check.
    if path.split(['/', '\\']).any(|segment| segment == "..") {
        return AssetPathClass::ParentSegment;
    }
    AssetPathClass::Relative
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_wit_actions() -> wit::EntryActions {
        wit::EntryActions {
            primary: None,
            secondary: None,
            copy: None,
            reveal: None,
            delete: None,
            open_settings: None,
        }
    }

    fn wit_action(label: Option<&str>, command: &str) -> torchsnap::gadget::types::Action {
        torchsnap::gadget::types::Action {
            label: label.map(str::to_string),
            command: command.to_string(),
        }
    }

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
            root: 0,
            nodes,
            props: Vec::new(),
        }
    }

    fn response(
        results: Option<wit_tree::Tree>,
        inline: Option<wit_tree::Tree>,
        props: Vec<wit_tree::Prop>,
    ) -> wit::SearchResponse {
        wit::SearchResponse {
            results,
            inline,
            props,
        }
    }

    #[test]
    fn a_response_lifts_into_the_two_tables_in_the_validators_shape() {
        let tree = wit_tree::Tree {
            root: 0,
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
                root: 0,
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
    fn only_the_wake_gadget_flag_asks_for_a_call() {
        let flag = |name: &str, on: bool| wit_prop(name, wit_tree::Value::Flag(on));
        let wakes =
            |props: Vec<wit_tree::Prop>| lift_search_response(response(None, None, props)).1;

        assert!(wakes(vec![flag("wake-gadget", true)]));
        assert!(!wakes(vec![flag("wake-gadget", false)]));
        assert!(!wakes(vec![flag("something-else", true)]));
        assert!(!wakes(vec![wit_prop(
            "wake-gadget",
            wit_tree::Value::Text("true".into())
        )]));
        assert!(wakes(vec![
            flag("something-else", true),
            flag("wake-gadget", true)
        ]));
    }

    #[test]
    fn every_wit_slot_maps_to_the_same_native_slot() {
        let actions: native::EntryActions = wit::EntryActions {
            primary: Some(wit_action(None, "1")),
            secondary: Some(wit_action(None, "2")),
            copy: Some(wit_action(None, "3")),
            reveal: Some(wit_action(None, "4")),
            delete: Some(wit_action(None, "5")),
            open_settings: Some(wit_action(None, "6")),
        }
        .into();
        let commands: Vec<(native::Slot, &str)> = actions
            .iter()
            .map(|(slot, action)| (slot, action.command.as_str()))
            .collect();
        assert_eq!(
            commands,
            [
                (native::Slot::Primary, "1"),
                (native::Slot::Secondary, "2"),
                (native::Slot::Copy, "3"),
                (native::Slot::Reveal, "4"),
                (native::Slot::Delete, "5"),
                (native::Slot::OpenSettings, "6"),
            ]
        );
    }

    // =====================================================
    // CatalogEntry conversion
    // =====================================================

    #[test]
    fn catalog_entry_maps_all_fields() {
        let wit_entry = wit::CatalogEntry {
            id: "cat-1".to_string(),
            title: "Preferences".to_string(),
            subtitle: Some("System settings".to_string()),
            icon: Some(wit::EntryIcon::Emoji("⚙️".to_string())),
            keywords: vec!["settings".to_string(), "config".to_string()],
            actions: wit::EntryActions {
                primary: Some(wit_action(Some("Open"), "open")),
                ..empty_wit_actions()
            },
        };
        let native_entry: native::CatalogEntry = wit_entry.into();
        assert_eq!(native_entry.id, "cat-1");
        assert_eq!(native_entry.title, "Preferences");
        assert_eq!(native_entry.subtitle.as_deref(), Some("System settings"));
        assert!(matches!(native_entry.icon, Some(native::EntryIcon::Emoji(ref s)) if s == "⚙️"));
        assert_eq!(native_entry.keywords, vec!["settings", "config"]);
        assert_eq!(
            native_entry.actions.primary,
            Some(native::Action::labeled("Open", "open".to_string()))
        );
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
            Wit::Close,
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
            Wit::RefreshSearch,
            Wit::ReportProblem("lost the daemon".into()),
            Wit::ClearProblem,
            Wit::Extension(Extension {
                kind: "future".into(),
                args: vec![Prop {
                    name: "n".into(),
                    value: Value::Int(3),
                }],
            }),
        ];

        let outcome = outcome_of(wit, &crate::console::Collector::new(true).log());

        assert_eq!(outcome.host, None);
        assert_eq!(
            outcome.effects,
            [
                Effect::Dismiss,
                Effect::Close,
                Effect::OpenView(ModelRequest::named("history").argument("42").query("abc")),
                Effect::OpenView(ModelRequest::named("plain")),
                Effect::OpenSettings,
                Effect::ShowMessage("done".into()),
                Effect::SetQuery("q".into()),
                Effect::Select("k".into()),
                Effect::RefreshSearch,
                Effect::ReportProblem("lost the daemon".into()),
                Effect::ClearProblem,
                Effect::Extension {
                    kind: "future".into(),
                    args: vec![torchsnap_gadget_ui::Prop::new(
                        "n",
                        torchsnap_gadget_ui::Value::Int(3)
                    )],
                },
            ]
        );
    }

    #[test]
    fn a_view_request_with_props_is_decoded_without_them_and_logged_naming_the_gadget() {
        use torchsnap::gadget::tree::{Prop, Value};
        use torchsnap::gadget::ui_types::{Effect as Wit, ViewRequest};

        let collector = crate::console::Collector::new(true);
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

        let outcome = outcome_of(wit, &collector.log().for_gadget("things"));

        assert_eq!(outcome.effects.len(), 2);
        let records: Vec<_> = collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.effect")
            .collect();
        assert_eq!(records.len(), 1, "{records:#?}");
        assert_eq!(records[0].level, crate::console::Level::Warn);
        assert_eq!(records[0].gadget.as_deref(), Some("things"));
        assert!(
            records[0].message.contains("props"),
            "{}",
            records[0].message
        );
    }

    #[test]
    fn an_empty_wit_answer_is_an_outcome_without_effects() {
        let console = crate::console::Collector::new(true).log();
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
        let key = crate::storage::StorageKey::new("https://example.test/icon.png");
        let original =
            crate::network::website_metadata::favicon_url::host_favicon_url(&key, "webp");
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
        let key = crate::storage::StorageKey::new("https://example.test/icon.png");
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
        assert!(warnings[0].contains("icon-cache"));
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
}
