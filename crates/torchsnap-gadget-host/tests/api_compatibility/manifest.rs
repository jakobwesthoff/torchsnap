// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Compares two manifest schemas and checks that the manifests of the
//! released corpus still parse.
//!
//! A manifest written against the released API has to keep loading, so
//! the schema may only grow in ways an old manifest does not notice:
//!
//! - M1 a key of the released schema is gone or has another type.
//! - M2 a closed set of values lost a value, or an optional key became
//!   required.
//! - M3 a key added to a table the released schema has is required. A new
//!   table is optional at its parent and may have required keys of its own.
//! - M4 a manifest of the released corpus no longer parses.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;

use crate::Finding;

/// What the schema says of one key.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    kind: String,
    required: bool,
}

/// The keys of a schema by path, the tables it has and its closed sets of
/// values by path.
#[derive(Default)]
struct Flat {
    keys: BTreeMap<String, Key>,
    tables: BTreeSet<String>,
    values: BTreeMap<String, BTreeSet<String>>,
}

/// A schema path with `/` between its segments, and a key under it.
fn key_path(table: &str, key: &str) -> String {
    let table = table.replace('.', "/");
    if table.is_empty() {
        key.to_owned()
    } else {
        format!("{table}/{key}")
    }
}

fn flat(schema: &Value) -> Flat {
    let mut flat = Flat::default();
    let add_table = |flat: &mut Flat, path: &str, keys: &Value| {
        flat.tables.insert(path.replace('.', "/"));
        for (name, info) in keys.as_object().into_iter().flatten() {
            flat.keys.insert(
                key_path(path, name),
                Key {
                    kind: info["type"].as_str().unwrap_or_default().to_owned(),
                    required: info["required"].as_bool().unwrap_or(false),
                },
            );
        }
    };
    for (path, table) in schema["tables"].as_object().into_iter().flatten() {
        add_table(&mut flat, path, &table["keys"]);
    }
    let items = &schema["settings-items"];
    for (kind, keys) in items["keys"].as_object().into_iter().flatten() {
        add_table(&mut flat, &format!("settings-items.{kind}"), keys);
    }
    for (path, keys) in items["tables"].as_object().into_iter().flatten() {
        add_table(&mut flat, path, keys);
    }
    // An argv constraint lists only the type of each key, and a key of a
    // kind is required.
    for (kind, keys) in schema["argv-constraints"]["keys"]
        .as_object()
        .into_iter()
        .flatten()
    {
        let path = format!("argv-constraints/{kind}");
        flat.tables.insert(path.clone());
        for (name, ty) in keys.as_object().into_iter().flatten() {
            flat.keys.insert(
                format!("{path}/{name}"),
                Key {
                    kind: ty.as_str().unwrap_or_default().to_owned(),
                    required: true,
                },
            );
        }
    }
    let mut set = |path: &str, list: &Value| {
        flat.values.insert(
            path.to_owned(),
            list.as_array()
                .into_iter()
                .flatten()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect(),
        );
    };
    set("argv-constraints/kind", &schema["argv-constraints"]["kind"]);
    set("settings-items/type", &items["type"]);
    for (path, list) in schema["values"].as_object().into_iter().flatten() {
        set(&path.replace('.', "/"), list);
    }
    flat
}

/// Compares the live schema with the released one.
pub fn compare(released: &Value, current: &Value) -> Vec<Finding> {
    let (before, after) = (flat(released), flat(current));
    let mut findings = Vec::new();

    for (path, was) in &before.keys {
        match after.keys.get(path) {
            None => findings.push(Finding::new(
                "M1",
                path.clone(),
                format!("the key `{path}` is gone"),
            )),
            Some(now) if now.kind != was.kind => findings.push(Finding::new(
                "M1",
                path.clone(),
                format!(
                    "the key `{path}` changed its type from `{}` to `{}`",
                    was.kind, now.kind
                ),
            )),
            Some(now) if now.required && !was.required => findings.push(Finding::new(
                "M2",
                path.clone(),
                format!("the optional key `{path}` became required"),
            )),
            Some(_) => {}
        }
    }

    for (path, was) in &before.values {
        let now = after.values.get(path).cloned().unwrap_or_default();
        let lost: Vec<&String> = was.difference(&now).collect();
        if !lost.is_empty() {
            findings.push(Finding::new(
                "M2",
                path.clone(),
                format!("the values {lost:?} of `{path}` are gone"),
            ));
        }
    }

    for (path, now) in &after.keys {
        if before.keys.contains_key(path) || !now.required {
            continue;
        }
        let (table, _) = path.rsplit_once('/').unwrap_or(("", path));
        if before.tables.contains(table) {
            findings.push(Finding::new(
                "M3",
                path.clone(),
                format!("the key `{path}` was added to an existing table and is required"),
            ));
        }
    }
    findings
}

/// The corpus manifests that the current parser refuses. Each is read with
/// its `api` set to this host's, since the parser reads a manifest of
/// another API no further than its header.
pub fn corpus_findings(corpus: &Path) -> Vec<Finding> {
    let mut files = Vec::new();
    collect(corpus, &mut files);
    files.sort();
    let mut findings = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file)
            .unwrap_or_else(|error| panic!("read {}: {error}", file.display()));
        let source = with_hosts_api(&text);
        if let Err(error) = torchsnap_gadget_manifest::Manifest::parse(&source) {
            let name = file
                .strip_prefix(corpus)
                .unwrap_or(&file)
                .to_string_lossy()
                .replace('\\', "/");
            findings.push(Finding::new(
                "M4",
                format!("manifests/{name}"),
                format!(
                    "the manifest no longer parses: {}",
                    torchsnap_gadget_manifest::chain::Chain(&error)
                ),
            ));
        }
    }
    findings
}

fn collect(dir: &Path, files: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
    {
        let path = entry.expect("the entry reads").path();
        if path.is_dir() {
            collect(&path, files);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "toml")
        {
            files.push(path);
        }
    }
}

/// `text` with the `api` of its `[gadget]` table set to this host's, or
/// added when the manifest declares none.
fn with_hosts_api(text: &str) -> String {
    let api = format!(
        "api = \"{}\"",
        torchsnap_gadget_manifest::api::GADGET_PACKAGE_API.track()
    );
    let mut replaced = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| {
            if line.trim_start().starts_with("api = ") {
                replaced = true;
                api.clone()
            } else {
                line.to_owned()
            }
        })
        .collect();
    if !replaced && let Some(at) = lines.iter().position(|line| line.trim() == "[gadget]") {
        lines.insert(at + 1, api);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A schema with one table `permissions` with an optional boolean and a
    /// closed set of values.
    fn schema() -> Value {
        json!({
            "tables": {
                "": { "keys": {
                    "gadget": { "type": "table", "required": true },
                    "permissions": { "type": "table", "required": false }
                } },
                "gadget": { "keys": {
                    "id": { "type": "string", "required": true }
                } },
                "permissions": { "keys": {
                    "clipboard": { "type": "boolean", "required": false }
                } }
            },
            "values": { "permissions.style": ["normal", "loud"] }
        })
    }

    /// The live schema: `schema()` with `edit` applied.
    fn changed(edit: impl FnOnce(&mut Value)) -> Value {
        let mut live = schema();
        edit(&mut live);
        live
    }

    fn ids(findings: &[Finding]) -> Vec<String> {
        let mut ids: Vec<String> = findings.iter().map(Finding::id).collect();
        ids.sort();
        ids
    }

    // ----- what passes -------------------------------------

    #[test]
    fn an_identical_schema_passes() {
        assert_eq!(compare(&schema(), &schema()), []);
    }

    #[test]
    fn a_new_optional_key_passes() {
        let live = changed(|live| {
            live["tables"]["permissions"]["keys"]["app-icons"] =
                json!({ "type": "boolean", "required": false });
        });
        assert_eq!(compare(&schema(), &live), []);
    }

    #[test]
    fn a_new_optional_table_with_a_required_key_passes() {
        let live = changed(|live| {
            live["tables"]["storage"] = json!({ "keys": {
                "path": { "type": "string", "required": true }
            } });
            live["tables"][""]["keys"]["storage"] = json!({ "type": "table", "required": false });
        });
        assert_eq!(compare(&schema(), &live), []);
    }

    #[test]
    fn a_required_key_that_became_optional_and_a_new_value_pass() {
        let live = changed(|live| {
            live["tables"]["gadget"]["keys"]["id"]["required"] = json!(false);
            live["values"]["permissions.style"] = json!(["normal", "loud", "quiet"]);
        });
        assert_eq!(compare(&schema(), &live), []);
    }

    // ----- M1 to M3 ----------------------------------------

    #[test]
    fn a_removed_key_is_m1() {
        let live = changed(|live| {
            live["tables"]["permissions"]["keys"]
                .as_object_mut()
                .expect("keys")
                .remove("clipboard");
        });
        assert_eq!(
            ids(&compare(&schema(), &live)),
            ["M1 permissions/clipboard"]
        );
    }

    #[test]
    fn a_key_with_another_type_is_m1() {
        let live = changed(|live| {
            live["tables"]["permissions"]["keys"]["clipboard"]["type"] = json!("string");
        });
        assert_eq!(
            ids(&compare(&schema(), &live)),
            ["M1 permissions/clipboard"]
        );
    }

    #[test]
    fn an_optional_key_that_became_required_is_m2() {
        let live = changed(|live| {
            live["tables"]["permissions"]["keys"]["clipboard"]["required"] = json!(true);
        });
        assert_eq!(
            ids(&compare(&schema(), &live)),
            ["M2 permissions/clipboard"]
        );
    }

    #[test]
    fn a_value_that_left_a_closed_set_is_m2() {
        let live = changed(|live| {
            live["values"]["permissions.style"] = json!(["normal"]);
        });
        assert_eq!(ids(&compare(&schema(), &live)), ["M2 permissions/style"]);
    }

    #[test]
    fn a_new_required_key_in_an_existing_table_is_m3() {
        let live = changed(|live| {
            live["tables"]["permissions"]["keys"]["mode"] =
                json!({ "type": "string", "required": true });
        });
        assert_eq!(ids(&compare(&schema(), &live)), ["M3 permissions/mode"]);
    }

    // ----- M4 ----------------------------------------------

    /// A corpus directory with the manifests `(file, text)`.
    fn corpus(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        for (name, text) in files {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
            std::fs::write(path, text).expect("write");
        }
        dir
    }

    const VALID: &str = "[gadget]\nid = \"ok\"\nname = \"Ok\"\ndescription = \"d\"\n\
                         version = \"1.0.0\"\nwasm = \"ok.wasm\"\nicon = \"heroicons:beaker\"\n";

    #[test]
    fn a_corpus_of_manifests_that_parse_passes() {
        let dir = corpus(&[("ok/manifest.toml", VALID), ("all.toml", VALID)]);
        assert_eq!(corpus_findings(dir.path()), []);
    }

    #[test]
    fn a_manifest_the_parser_refuses_is_m4() {
        let refused = format!("{VALID}[permissions]\nclipbaord = true\n");
        let dir = corpus(&[("ok/manifest.toml", VALID), ("bad/manifest.toml", &refused)]);
        assert_eq!(
            ids(&corpus_findings(dir.path())),
            ["M4 manifests/bad/manifest.toml"]
        );
    }

    #[test]
    fn a_manifest_for_an_older_api_is_read_with_the_hosts_api() {
        let old = format!("{VALID}api = \"0.1\"\n");
        let dir = corpus(&[("old/manifest.toml", &old)]);
        assert_eq!(corpus_findings(dir.path()), []);
    }

    #[test]
    fn a_manifest_without_an_api_gets_the_hosts() {
        let source = with_hosts_api(VALID);
        assert!(
            source.contains(&format!(
                "api = \"{}\"",
                torchsnap_gadget_manifest::api::GADGET_PACKAGE_API.track()
            )),
            "{source}"
        );
    }
}
