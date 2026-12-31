// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Trees of primitives for the runtime's tests, written as wire JSON and
//! taken through the host's own intake: the check, the index, the icon
//! gate and the markdown parse, every link kept.

use std::path::Path;
use std::sync::Arc;
use torchsnap_gadget_manifest::test_support::gid;

use crate::session_types::TreeReply;
use serde_json::{Value, json};
use torchsnap_gadget_services::host_api::views::{SessionId, ViewTree};
use torchsnap_gadget_services::images::icons::{CachedIcon, IconCache};
use torchsnap_gadget_ui::wire::TreeJson;

use crate::ui_tree::convert_view;
use crate::view_markdown::MarkdownIntake;
use torchsnap_gadget_ui_host::Root;

/// An icon of an icon cache in `dir`, as a test's resolver hands one out.
/// Two names give two icons.
pub(crate) fn cached_icon(dir: &Path, name: &str) -> CachedIcon {
    IconCache::new(dir.to_path_buf())
        .ensure_icon(
            &gid("test"),
            &torchsnap_storage::StorageKey::new(name),
            None,
            || Ok(Some(image::DynamicImage::new_rgba8(4, 4))),
        )
        .expect("the icon is cached")
}

/// A gadget with a `launchables` grant, over a host that knows the
/// reference `known`.
pub(crate) fn launchables_cap() -> torchsnap_gadget_services::caps::LaunchablesCap {
    let host =
        Arc::new(torchsnap_gadget_services::host_api::host::testing::RecordingHost::default());
    host.launchable_icons.lock().expect("not poisoned").insert(
        "known".into(),
        torchsnap_gadget_services::host_api::entry_icon::EntryIcon::Hero("cog-6-tooth".into()),
    );
    torchsnap_gadget_services::caps::LaunchablesCap::new(
        host,
        [torchsnap_gadget_manifest::permissions::LaunchableKind::SettingsPane].into(),
    )
}

/// `tree` as the wire table a gadget sends.
pub(crate) fn tree_json(tree: &Value) -> TreeJson {
    TreeJson::from_json(tree.to_string())
}

/// `tree` as the host takes it from a view call. A tree the check refuses
/// fails the test that wrote it.
pub(crate) fn view_tree(tree: &Value) -> Arc<ViewTree> {
    let intake = MarkdownIntake::default();
    let mut markdown = |nodes: &[(String, &str)]| intake.take(SessionId(1), nodes, &mut Vec::new());
    match convert_view(
        &tree_json(tree),
        Root::View,
        &crate::bindings::IconGrants {
            gadget: &gid("test"),
            launchables: None,
            app_icons: None,
            favicons: false,
        },
        &mut markdown,
    )
    .tree
    {
        TreeReply::Valid(view) => view,
        other => panic!("the test tree is not taken: {other:?}"),
    }
}

/// An actionable keyed `key` whose primary action runs `open:<key>`.
pub(crate) fn entry(key: &str) -> Value {
    json!({ "actionable": { "key": key, "label": key,
        "actions": { "primary": { "command": format!("open:{key}") } },
        "child": { "text": { "text": key } } } })
}

/// A list keyed `key` that holds `rows` of `total` items from `offset`.
pub(crate) fn list(key: &str, total: u32, offset: u32, rows: Vec<Value>) -> Value {
    json!({ "virtual_list": {
        "key": key, "row_height": 20.0, "total": total, "offset": offset,
        "rows": rows, "placeholder": { "text": { "text": "" } } } })
}

/// A list keyed `key` of `count` entries from item `offset`, each keyed
/// `<key><index>`.
pub(crate) fn entries(key: &str, total: u32, offset: u32, count: u32) -> Value {
    let rows = (offset..offset + count)
        .map(|index| entry(&format!("{key}{index}")))
        .collect();
    list(key, total, offset, rows)
}

/// A text.
pub(crate) fn text(text: &str) -> Value {
    json!({ "text": { "text": text } })
}

/// Every text of `tree` in tree order, found through its wire form, so a
/// test reads what a view shows without a walker of its own.
pub(crate) fn texts(tree: &torchsnap_ui_kit::Primitive<String>) -> Vec<String> {
    fn collect(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::Object(fields) => {
                if let Some(Value::Object(props)) = fields.get("text")
                    && let Some(Value::String(text)) = props.get("text")
                {
                    found.push(text.clone());
                }
                fields.values().for_each(|field| collect(field, found));
            }
            Value::Array(items) => items.iter().for_each(|item| collect(item, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    collect(
        &serde_json::to_value(tree).expect("a checked tree writes"),
        &mut found,
    );
    found
}

/// The keys of the actionables in the rows and cells of `tree`, in tree
/// order.
pub(crate) fn item_keys(tree: &torchsnap_ui_kit::Primitive<String>) -> Vec<String> {
    torchsnap_gadget_ui_host::index::index(tree)
        .actionables
        .iter()
        .filter(|actionable| actionable.item)
        .map(|actionable| actionable.key.to_owned())
        .collect()
}

/// The facts of a stats tree as label and value: the tree passes the
/// host's check for stats, and a facts tree in rows shows all labels, then
/// all values as its texts.
pub(crate) fn stat_facts(tree: &TreeJson) -> Vec<(String, String)> {
    use torchsnap_gadget_ui_host::{Caps, FromWire, Root};
    let tree = torchsnap_ui_kit::Primitive::<String>::from_wire(tree, Root::Stats, &Caps::HOST)
        .expect("the stats are a display-only tree");
    let texts = texts(&tree);
    let (labels, values) = texts.split_at(texts.len() / 2);
    labels.iter().cloned().zip(values.iter().cloned()).collect()
}

/// The values of the facts of a stats tree, in order.
pub(crate) fn stat_values(tree: &TreeJson) -> Vec<String> {
    stat_facts(tree)
        .into_iter()
        .map(|(_, value)| value)
        .collect()
}
