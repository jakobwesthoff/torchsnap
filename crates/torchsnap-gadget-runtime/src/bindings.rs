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
//   (e.g., `call_enable`, `call_answer`, `call_update`)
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
        "torchsnap:host/sql-storage.transaction": super::runtime::TransactionEntry,
        "torchsnap:host/sql-storage.blob-writer": super::runtime::BlobWriterEntry,
        "torchsnap:host/filesystem.file-reader": super::runtime::FileReaderEntry,
        "torchsnap:host/blobs.blob": super::runtime::BlobEntry,
    },
    // Opening a handle can fail when the gadget holds more than the
    // resource table takes. The WIT function has no error case, so the
    // failure traps the gadget's call instead of panicking the host.
    // An opener call that reaches the call's deadline or is cut when the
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
        "torchsnap:host/sql-storage.[method]sql-handle.execute-batch": trappable,
        "torchsnap:host/sql-storage.[method]sql-handle.begin": trappable,
        "torchsnap:host/sql-storage.[method]transaction.commit": trappable,
        "torchsnap:host/sql-storage.[method]transaction.rollback": trappable,
        "torchsnap:host/sql-storage.[method]transaction.put-blob": trappable,
        "torchsnap:host/sql-storage.[method]transaction.create-blob": trappable,
        "torchsnap:host/sql-storage.[method]transaction.delete-blob": trappable,
        "torchsnap:host/sql-storage.[method]sql-handle.open-blob": trappable,
        "torchsnap:host/sql-storage.[method]sql-handle.blob-keys": trappable,
        "torchsnap:host/sql-storage.[method]blob-writer.append": trappable,
        "torchsnap:host/sql-storage.[method]blob-writer.finish": trappable,
        // The constructor ends the call when the resource table is full or
        // the gadget's memory budget has no room. A read the call's limit
        // stops ends it like any call past its limit.
        "torchsnap:host/blobs.[constructor]blob": trappable,
        "torchsnap:host/blobs.[method]blob.read-at": trappable,
        // A write reads its blobs, which the call's limit can stop.
        "torchsnap:host/clipboard.write": trappable,
        // A change hands out blobs, which the resource table can refuse.
        "torchsnap:host/clipboard-watch.take-change": trappable,
        "torchsnap:host/filesystem.open-read": trappable,
        // Taking a pick puts its reader in the same table.
        "torchsnap:host/filesystem.take-pick-file": trappable,
        // An open that reaches the call's deadline or is cut traps the call,
        // as one of the opener does.
        "torchsnap:host/launchables.open": trappable,
        // A blob is looked up in the resource table, a read of one can be
        // stopped by the call's limit, and a result hands out a blob.
        "torchsnap:host/images.info": trappable,
        "torchsnap:host/images.start-transform": trappable,
        "torchsnap:host/images.take-transform": trappable,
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
use torchsnap_gadget_manifest::GadgetId;

impl torchsnap::gadget::tree::Host for GadgetState {}
impl torchsnap::gadget::ui_types::Host for GadgetState {}
impl torchsnap::host::clipboard_types::Host for GadgetState {}
impl torchsnap::host::image_types::Host for GadgetState {}

// =========================================================
// Type Conversions: WIT types → native types
// =========================================================

// `query` is a guest export from the host's perspective, so its
// generated module lives under `exports::`.
use exports::torchsnap::gadget::query as wit;
use torchsnap_gadget_services::host_api::commands::types as native;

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

impl From<torchsnap_gadget_services::host_api::frecency::FrecencyItem>
    for torchsnap::host::frecency::FrecencyItem
{
    fn from(item: torchsnap_gadget_services::host_api::frecency::FrecencyItem) -> Self {
        torchsnap::host::frecency::FrecencyItem {
            key: item.item_id.into(),
            score: item.score,
        }
    }
}

impl From<torchsnap::gadget::ui_types::ExtensionValue> for torchsnap_gadget_ui::ExtensionValue {
    fn from(value: torchsnap::gadget::ui_types::ExtensionValue) -> Self {
        use torchsnap::gadget::ui_types::ExtensionValue as Wit;
        match value {
            Wit::Text(v) => Self::Text(v),
            Wit::Int(v) => Self::Int(v),
            Wit::Float(v) => Self::Float(v),
            Wit::Flag(v) => Self::Flag(v),
            Wit::Texts(v) => Self::Texts(v),
            Wit::Ints(v) => Self::Ints(v),
            Wit::Floats(v) => Self::Floats(v),
            Wit::Data(v) => Self::Data(v),
        }
    }
}

impl From<torchsnap::gadget::ui_types::ExtensionArg> for torchsnap_gadget_ui::ExtensionArg {
    fn from(arg: torchsnap::gadget::ui_types::ExtensionArg) -> Self {
        torchsnap_gadget_ui::ExtensionArg::new(arg.name, arg.value.into())
    }
}

/// What the user reads when a gadget failed without a text.
const NO_MESSAGE: &str = "The gadget did not say what went wrong";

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
            Wit::Fail(text) if text.trim().is_empty() => Self::Fail(NO_MESSAGE.to_owned()),
            Wit::Fail(text) => Self::Fail(text),
            Wit::SetQuery(text) => Self::SetQuery(text),
            Wit::Select(target) => Self::Select(torchsnap_gadget_ui::SelectTarget {
                stop_key_path: target.stop_key_path,
                key: target.key,
            }),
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

/// The longest a gadget's extension kind runs in a record.
const MAX_KIND_TEXT_BYTES: usize = 64;

/// What a gadget's `gadget-events.update` or view call answered for an
/// action or a shortcut: the effects of the gadget's own UI, in order. The
/// host knows no extension, so every `extension` effect is dropped on its
/// own and the others stay. The drops of one call are one warn record with
/// their count and the first kind.
///
/// `op` is the console operation of the call that answered. The record of
/// the drops joins it, and the outcome carries it on for what the host
/// writes about the effects later.
pub(crate) fn outcome_of(
    wit_effects: Vec<torchsnap::gadget::ui_types::Effect>,
    console: &torchsnap_base::console::Log,
    op: Option<torchsnap_base::console::OpId>,
) -> native::ActionOutcome {
    let console = &console.with_op(op);
    let mut dropped_extensions = 0_u64;
    let mut first_dropped_kind: Option<String> = None;
    let mut effects = Vec::with_capacity(wit_effects.len());
    for wit_effect in wit_effects {
        match torchsnap_gadget_ui::Effect::from(wit_effect) {
            torchsnap_gadget_ui::Effect::Extension { kind, .. } => {
                dropped_extensions += 1;
                first_dropped_kind.get_or_insert(kind);
            }
            effect => effects.push(effect),
        }
    }
    if let Some(kind) = first_dropped_kind {
        // The kind is the gadget's string, so the record cuts it.
        torchsnap_base::record!(
            console,
            Warn,
            "gadget.effect",
            count = dropped_extensions;
            "Dropped effects that ask for extensions this host does not know: {dropped_extensions}, the first of kind `{}`",
            torchsnap_base::console::cut_middle(kind, MAX_KIND_TEXT_BYTES)
        );
    }
    native::ActionOutcome { effects, op }
}

/// The two trees of a search response and whether it asks the host to
/// call the gadget again: tasks the search started were still ready when
/// the call had to stop.
pub(crate) fn lift_search_response(
    response: wit::QueryResponse,
) -> (super::ui_tree::SearchAnswer, bool) {
    let wake = response.wake_gadget;
    let answer = super::ui_tree::SearchAnswer {
        results: response
            .results
            .map(torchsnap_gadget_ui::wire::TreeJson::from_json),
        inline: response
            .inline
            .map(torchsnap_gadget_ui::wire::TreeJson::from_json),
    };
    (answer, wake)
}

// =========================================================
// The icon gate
//
// An `Icon` is text a gadget chose. Every icon of a gadget passes here
// once, and what comes out says by its type where its bytes come from:
//
// - `Asset` holds a path inside the gadget's package (`assets/icon.svg`).
//   Anything else (an absolute path, a scheme) is dropped: a gadget never
//   names a file of the host.
// - `Favicon` holds the `<key>.<extension>` the host handed the gadget
//   with a site's metadata. A gadget can write any text there, so it
//   passes only in the shape the host issues and with the
//   `website-metadata` permission.
// - `App` names an application, which the injected [`ResolveAppIcon`]
//   turns into an icon of the host's cache.
// - `Launchable` holds a reference the host handed the gadget with a list of
//   launchables. It draws only for a reference the host knows and with the
//   `launchables` permission, and only in rows.
//
// Only a `Launchable` makes a template icon, and only of a file the host
// itself found.
//
// A dropped icon costs the entry or node its picture only, and leaves a
// warning for the gadget's log.
// =========================================================

use torchsnap_gadget_services::caps::LaunchablesCap;
use torchsnap_gadget_services::host_api::entry_icon::{
    AssetPathError, DataUrl, EntryIcon, GadgetAssetPath,
};
use torchsnap_gadget_services::images::icons::ResolveAppIcon;
use torchsnap_gadget_services::network::website_metadata::favicon_ref::FaviconRef;
use torchsnap_ui_kit::Icon;

/// What the gate knows of the gadget whose icons it takes.
#[derive(Clone, Copy)]
pub(crate) struct IconGrants<'a> {
    pub gadget: &'a GadgetId,
    /// Resolves application identifiers. Present with the `app-icons`
    /// permission.
    pub app_icons: Option<&'a dyn ResolveAppIcon>,
    /// Whether the gadget has the `website-metadata` permission, without
    /// which it may draw no favicon.
    pub favicons: bool,
    /// The launchable icons of rows. Present with the `launchables`
    /// permission, and never for a view or an inline view, as nothing would
    /// redraw it when a picture comes.
    pub launchables: Option<&'a LaunchablesCap>,
}

/// The catalog a gadget published with its icons through the gate, and the
/// warnings about the icons it dropped, for the caller to route to the
/// gadget's log.
#[must_use = "warnings should be surfaced to the gadget's log"]
pub(crate) fn accept_catalog_icons(
    entries: &[native::CatalogEntry<Icon>],
    grants: &IconGrants,
) -> (Vec<native::CatalogEntry>, Vec<String>) {
    let mut warnings = Vec::new();
    let entries = entries
        .iter()
        .map(|entry| {
            entry
                .clone()
                .and_then_icon(|icon| accept_icon(icon, grants, &mut warnings))
        })
        .collect();
    (entries, warnings)
}

/// What the launcher draws for `icon`, or `None` with a warning.
pub(crate) fn accept_icon(
    icon: Icon,
    grants: &IconGrants,
    warnings: &mut Vec<String>,
) -> Option<EntryIcon> {
    match icon {
        Icon::Hero(name) => Some(EntryIcon::Hero(name)),
        Icon::Emoji(emoji) => Some(EntryIcon::Emoji(emoji)),
        Icon::Data(url) => {
            // A payload over the limit never reaches the icon cache.
            let url = DataUrl::new(url);
            if url.is_none() {
                warnings.push("Dropped an icon: its data URL is over the size limit".to_owned());
            }
            url.map(EntryIcon::Data)
        }
        Icon::App(identifier) => {
            let Some(apps) = grants.app_icons else {
                warnings.push(format!(
                    "Dropped an icon: the app icon `{identifier}` requires the `app-icons` \
                     permission"
                ));
                return None;
            };
            let cached = apps.resolve(grants.gadget, &identifier);
            if cached.is_none() {
                warnings.push(format!(
                    "Dropped an icon: the app icon for `{identifier}` could not be resolved"
                ));
            }
            cached.map(EntryIcon::Cached)
        }
        Icon::Asset(path) => accept_asset(&path, grants.gadget, warnings),
        Icon::Favicon(favicon) => accept_favicon(favicon.as_str(), grants, warnings),
        Icon::Launchable(icon) => {
            let Some(launchables) = grants.launchables else {
                warnings.push(
                    "Dropped an icon: a launchable icon is drawn in rows only and needs the \
                     `launchables` permission"
                        .to_owned(),
                );
                return None;
            };
            let drawn = launchables.icon(icon.as_str());
            if drawn.is_none() {
                warnings.push(format!(
                    "Dropped an icon: the launchable icon `{}` is none a list handed out",
                    torchsnap_base::console::cut_middle(
                        icon.as_str().to_owned(),
                        MAX_KIND_TEXT_BYTES
                    )
                ));
            }
            drawn
        }
    }
}

/// The gate for a `Favicon`.
fn accept_favicon(
    reference: &str,
    grants: &IconGrants,
    warnings: &mut Vec<String>,
) -> Option<EntryIcon> {
    let refused = match FaviconRef::parse(reference) {
        Some(favicon) if grants.favicons => return Some(EntryIcon::Favicon(favicon)),
        Some(_) => "requires the `website-metadata` permission",
        None => "is no favicon of the host cache",
    };
    warnings.push(format!(
        "Dropped an icon: the favicon `{reference}` {refused}"
    ));
    None
}

/// The gate for an `Asset`: a path inside the package of `gadget`.
fn accept_asset(path: &str, gadget: &GadgetId, warnings: &mut Vec<String>) -> Option<EntryIcon> {
    let refused = match GadgetAssetPath::parse(path) {
        Ok(path) => {
            return Some(EntryIcon::GadgetFile {
                gadget: gadget.clone(),
                path,
            });
        }
        Err(AssetPathError::Absolute) => {
            "is absolute; gadgets must reference bundled assets with a relative path \
             (e.g. `assets/icon.svg`)"
        }
        Err(AssetPathError::QualifiedUrl) => {
            "is a fully-qualified URL; gadgets must reference bundled assets with a \
             relative path (e.g. `assets/icon.svg`)"
        }
        Err(AssetPathError::ParentSegment) => {
            "has a `..` segment; gadgets must reference bundled assets inside their \
             own archive"
        }
        Err(AssetPathError::Backslash) => {
            "has a backslash; asset paths separate their segments with `/`"
        }
        Err(AssetPathError::Colon) => {
            "has a colon before its first `/`, which reads as a scheme or a drive"
        }
    };
    warnings.push(format!(
        "Dropped an icon: the asset path `{path}` {refused}"
    ));
    None
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "bindings_tests.rs"]
mod tests;
