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
//   (e.g., `call_enable`, `call_search`, `call_update`)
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
        // A statement, or a VACUUM, that runs past its call's limit is
        // given up, and the call ends with a trap like any call past its
        // limit.
        "torchsnap:host/sql-storage.[method]sql-handle.execute": trappable,
        "torchsnap:host/sql-storage.[method]sql-handle.query": trappable,
        "torchsnap:host/sql-storage.[method]sql-handle.vacuum": trappable,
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

use crate::runtime::GadgetState;

impl torchsnap::host::props::Host for GadgetState {}
impl torchsnap::gadget::tree::Host for GadgetState {}
impl torchsnap::gadget::ui_types::Host for GadgetState {}

// =========================================================
// Type Conversions: WIT types → native types
// =========================================================

// `query` is a guest export from the host's perspective, so its
// generated module lives under `exports::`.
use exports::torchsnap::gadget::query as wit;
use torchsnap_host_api::commands::types as native;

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

impl From<torchsnap_host_api::frecency::FrecencyItem> for torchsnap::host::frecency::FrecencyItem {
    fn from(item: torchsnap_host_api::frecency::FrecencyItem) -> Self {
        torchsnap::host::frecency::FrecencyItem {
            key: item.item_id,
            score: item.score,
            props: Vec::new(),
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
            Wit::CloseView => Self::CloseView,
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
            Wit::RerunQuery => Self::RerunQuery,
            Wit::ReportProblem(text) => Self::ReportProblem(text),
            Wit::ClearProblem => Self::ClearProblem,
            Wit::Extension(extension) => Self::Extension {
                kind: extension.kind,
                args: extension.args.into_iter().map(Into::into).collect(),
            },
        }
    }
}

/// How many extension kinds the record of dropped commands names. The rest
/// are counted.
const MOST_KINDS_NAMED: usize = 8;

/// The longest a gadget's extension kind runs in a record.
const KIND_TEXT_BYTES: usize = 64;

/// What a gadget's `gadget-events.update` or view call answered for an
/// action or a shortcut: the effects of the gadget's own UI, one list per
/// command. A command that holds an extension the host does not know, and
/// that the gadget did not mark optional (the rule is
/// [`torchsnap_gadget_ui::Effect::required_extension`], the host knows no
/// extension), is dropped whole, and the other commands stay. The drops of
/// one call are one warn record with their counts per extension kind. A
/// gadget has no way to ask for the host's own share (quit, devtools).
pub(crate) fn outcome_of(
    commands: Vec<Vec<torchsnap::gadget::ui_types::Effect>>,
    console: &torchsnap_console::Log,
) -> native::NativeOutcome {
    /// What one extension kind cost the call: commands and effects dropped.
    struct Dropped {
        kind: String,
        commands: usize,
        effects: usize,
    }
    let mut effects = Vec::new();
    let mut dropped: Vec<Dropped> = Vec::new();
    let mut by_kind: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for wit_command in commands {
        let command: Vec<torchsnap_gadget_ui::Effect> =
            wit_command.iter().cloned().map(Into::into).collect();
        if let Some(kind) = command
            .iter()
            .find_map(|effect| effect.required_extension())
        {
            let at = *by_kind.entry(kind.to_owned()).or_insert_with(|| {
                dropped.push(Dropped {
                    kind: kind.to_owned(),
                    commands: 0,
                    effects: 0,
                });
                dropped.len() - 1
            });
            dropped[at].commands += 1;
            dropped[at].effects += command.len();
            continue;
        }
        // `props` is room for what later versions add. The host does not
        // read them, and a gadget that sets them learns so here.
        for effect in &wit_command {
            if let torchsnap::gadget::ui_types::Effect::OpenView(request) = effect
                && !request.props.is_empty()
            {
                torchsnap_console::record!(
                    console,
                    Warn,
                    "gadget.effect",
                    view = request.view.as_str();
                    "Ignored the props of the request for the view {}: this host does not read them",
                    request.view
                );
            }
        }
        effects.extend(command);
    }
    if !dropped.is_empty() {
        let plural = |count: usize, word: &str| {
            format!("{count} {word}{}", if count == 1 { "" } else { "s" })
        };
        // The kinds are the gadget's strings, so the record names the
        // first few, each cut, and counts the rest.
        let mut named: Vec<String> = dropped
            .iter()
            .take(MOST_KINDS_NAMED)
            .map(|known| {
                format!(
                    "`{}` ({}, {})",
                    torchsnap_console::cut_middle(known.kind.clone(), KIND_TEXT_BYTES),
                    plural(known.commands, "command"),
                    plural(known.effects, "effect")
                )
            })
            .collect();
        let rest = dropped.iter().skip(MOST_KINDS_NAMED);
        let (more, more_commands, more_effects) =
            rest.fold((0, 0, 0), |(kinds, commands, effects), known| {
                (
                    kinds + 1,
                    commands + known.commands,
                    effects + known.effects,
                )
            });
        if more > 0 {
            named.push(format!(
                "and {more} more kinds ({}, {})",
                plural(more_commands, "command"),
                plural(more_effects, "effect")
            ));
        }
        torchsnap_console::record!(
            console,
            Warn,
            "gadget.effect",
            count = dropped.iter().map(|known| known.commands).sum::<usize>() as u64;
            "Dropped commands that ask for extensions this host does not know: {}",
            named.join(", ")
        );
    }
    native::NativeOutcome {
        effects,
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
            nodes: tree.nodes.into_iter().map(Into::into).collect(),
            props: tree.props.into_iter().map(Into::into).collect(),
        }
    }
}

/// The two tables of a search response and whether it asks the host to
/// call the gadget again: tasks the search started were still ready when
/// the call had to stop.
pub(crate) fn lift_search_response(
    response: wit::QueryResponse,
) -> (super::ui_tree::SearchAnswer, bool) {
    let wake = response.wake_gadget;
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

use torchsnap_images::icons::ResolveAppIcon;
use torchsnap_network::website_metadata::favicon_url::{
    HOST_FAVICON_SCHEME, parse_host_favicon_url,
};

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
                    "AppIcon `{identifier}` requires the `app-icons` permission; \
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

    // A payload over the limit never reaches the icon cache.
    if let Some(native::EntryIcon::DataUrl(url)) = slot.as_ref()
        && url.len() > native::MAX_DATA_URL_BYTES
    {
        warnings.push("a data URL icon over the size limit is dropped".to_owned());
        *slot = None;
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
        AssetPathClass::Backslash => {
            warnings.push(format!(
                "AssetIcon path `{path}` has a backslash; asset paths \
                 separate their segments with `/`. Dropping icon."
            ));
            *slot = None;
        }
        AssetPathClass::Colon => {
            warnings.push(format!(
                "AssetIcon path `{path}` has a colon before its first `/`, \
                 which reads as a scheme or a drive. Dropping icon."
            ));
            *slot = None;
        }
    }
}

/// Whether `path` names a file inside the gadget's own package, by the
/// rule an asset icon's path follows.
pub(crate) fn is_package_asset_path(path: &str) -> bool {
    matches!(classify_gadget_asset_path(path), AssetPathClass::Relative)
}

enum AssetPathClass {
    Relative,
    AbsolutePath,
    QualifiedUrl,
    HostFavicon,
    InvalidHostFavicon,
    ParentSegment,
    Backslash,
    /// A `:` before the first `/`: a scheme or a drive letter.
    Colon,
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
    // The containment check at read time would stop these too; the rule
    // here keeps a path inside the gadget's root without resting on it.
    if path.contains('\\') {
        return AssetPathClass::Backslash;
    }
    let first_segment = path.split('/').next().unwrap_or_default();
    if first_segment.contains(':') {
        return AssetPathClass::Colon;
    }
    AssetPathClass::Relative
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "bindings_tests.rs"]
mod tests;
