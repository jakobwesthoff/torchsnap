// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `manifest-schema.json` lists what the parser reads, and nothing else.
//!
//! The schema is the manifest's contract with the gadgets built against
//! it: the compatibility check compares it with the released one. A key
//! the parser reads and the schema lacks would let a break pass the check,
//! so these tests read the keys from the parser's own types and compare.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserializer;
use serde::de::{self, DeserializeOwned};
use serde_json::Value;

use crate::Manifest;
use crate::test_helpers::minimal;

/// A deserializer that asks for a struct, notes the field names serde's
/// derive passes along and stops. Those names are the keys the type reads,
/// with their renames applied.
struct Recorder<'a> {
    seen: &'a std::cell::RefCell<Option<&'static [&'static str]>>,
}

impl<'de> Deserializer<'de> for Recorder<'_> {
    type Error = de::value::Error;

    fn deserialize_struct<V: de::Visitor<'de>>(
        self,
        _name: &'static str,
        fields: &'static [&'static str],
        _visitor: V,
    ) -> Result<V::Value, Self::Error> {
        *self.seen.borrow_mut() = Some(fields);
        Err(de::Error::custom("recorded"))
    }

    fn deserialize_any<V: de::Visitor<'de>>(self, _visitor: V) -> Result<V::Value, Self::Error> {
        Err(de::Error::custom("not a struct"))
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map enum identifier ignored_any
    }
}

/// The keys the struct `T` reads.
pub(crate) fn fields_of<T: DeserializeOwned>() -> BTreeSet<String> {
    let seen = std::cell::RefCell::new(None);
    let outcome = T::deserialize(Recorder { seen: &seen });
    assert!(outcome.is_err(), "the recorder reads nothing");
    let fields = seen
        .into_inner()
        .unwrap_or_else(|| panic!("`{}` asked for no struct", std::any::type_name::<T>()));
    fields.iter().map(|field| (*field).to_owned()).collect()
}

/// What a probe of the settings page types hands back: a path and the keys
/// of the type found there.
pub(crate) struct Probes(pub BTreeMap<&'static str, BTreeSet<String>>);

impl crate::settings_page::Probe for Probes {
    fn probe<T: DeserializeOwned>(&mut self, path: &'static str) {
        self.0.insert(path, fields_of::<T>());
    }
}

fn schema() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest-schema.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The keys the schema lists for the table at `path`.
fn schema_keys(schema: &Value, path: &str) -> BTreeSet<String> {
    let table = if let Some(rest) = path.strip_prefix("settings-items.") {
        // An item kind (`settings-items.toggle`) or a table inside the
        // items (`settings-items.slider.format`, `settings-items.condition`).
        let items = &schema["settings-items"];
        if items["tables"].get(path).is_some() {
            &items["tables"][path]
        } else {
            &items["keys"][rest]
        }
    } else {
        &schema["tables"][path]["keys"]
    };
    table
        .as_object()
        .unwrap_or_else(|| panic!("the schema has no table `{path}`"))
        .keys()
        .cloned()
        .collect()
}

fn set(keys: &[&str]) -> BTreeSet<String> {
    keys.iter().map(|key| (*key).to_owned()).collect()
}

#[test]
fn the_schema_lists_exactly_what_the_parser_reads() {
    use crate::permissions::{
        CommandPermissionDef, FsPermissionsDef, HttpPermissionsDef, OpenerPermissionsDef,
        PermissionsDef,
    };
    use crate::storage::{SqlStorageDef, StorageDef};
    use crate::{GadgetMeta, ShortcutDef};

    let schema = schema();
    let mut tables: Vec<(&str, BTreeSet<String>)> = vec![
        ("gadget", fields_of::<GadgetMeta>()),
        ("storage", fields_of::<StorageDef>()),
        ("storage.sql", fields_of::<SqlStorageDef>()),
        ("shortcuts.<id>", fields_of::<ShortcutDef>()),
        ("permissions", fields_of::<PermissionsDef>()),
        ("permissions.opener", fields_of::<OpenerPermissionsDef>()),
        ("permissions.http", fields_of::<HttpPermissionsDef>()),
        ("permissions.filesystem", fields_of::<FsPermissionsDef>()),
        ("query", fields_of::<crate::QueryDef>()),
        ("permissions.command[]", fields_of::<CommandPermissionDef>()),
    ];
    // The root is read by `Manifest` and, for the page, by the settings
    // page parser.
    let mut root = fields_of::<Manifest>();
    root.extend(crate::settings_page::root_fields());
    tables.push(("", root));

    let mut probes = Probes(BTreeMap::new());
    crate::settings_page::probe_raw_types(&mut probes);
    for (path, keys) in &probes.0 {
        tables.push((path, keys.clone()));
    }

    let mut wrong = Vec::new();
    for (path, parsed) in &tables {
        let listed = schema_keys(&schema, path);
        if &listed != parsed {
            wrong.push(format!(
                "{path:?}: the parser reads {parsed:?}, the schema lists {listed:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn every_table_of_the_schema_is_compared_with_a_type() {
    let schema = schema();
    let mut probed: BTreeSet<&str> = [
        "",
        "gadget",
        "storage",
        "storage.sql",
        "shortcuts.<id>",
        "permissions",
        "permissions.opener",
        "permissions.http",
        "permissions.filesystem",
        "query",
        "permissions.command[]",
    ]
    .into_iter()
    .collect();
    let mut probes = Probes(BTreeMap::new());
    crate::settings_page::probe_raw_types(&mut probes);
    probed.extend(probes.0.keys().copied());

    // Tables whose keys the author names, and the table of the page,
    // which the page parser reads field by field.
    let by_author: BTreeSet<&str> = ["settings"].into_iter().collect();
    let mut listed: BTreeSet<String> = schema["tables"]
        .as_object()
        .expect("tables")
        .keys()
        .cloned()
        .collect();
    listed.extend(
        schema["settings-items"]["tables"]
            .as_object()
            .expect("item tables")
            .keys()
            .cloned(),
    );
    listed.extend(
        schema["settings-items"]["keys"]
            .as_object()
            .expect("item keys")
            .keys()
            .map(|kind| format!("settings-items.{kind}")),
    );
    let unprobed: Vec<&String> = listed
        .iter()
        .filter(|path| !probed.contains(path.as_str()) && !by_author.contains(path.as_str()))
        .collect();
    assert!(unprobed.is_empty(), "no type compared with {unprobed:?}");
}

#[test]
fn the_root_and_gadget_key_lists_of_the_unknown_key_warning_are_the_fields_read() {
    let mut root = fields_of::<Manifest>();
    root.extend(crate::settings_page::root_fields());
    assert_eq!(set(&crate::ROOT_KEYS), root);
    assert_eq!(set(&crate::GADGET_KEYS), fields_of::<crate::GadgetMeta>());
}

#[test]
fn an_argv_constraint_has_the_keys_the_schema_lists_per_kind() {
    use crate::ArgvConstraint as A;
    let schema = schema();
    let listed = &schema["argv-constraints"];
    let samples = [
        A::Literal { value: "x".into() },
        A::Enum {
            values: vec!["x".into()],
        },
        A::Glob {
            pattern: "x".into(),
        },
        A::Regex {
            pattern: "x".into(),
        },
        A::PathUnder { root: "x".into() },
        A::AnyString,
        A::Rest {
            constraint: Box::new(A::AnyString),
        },
    ];
    let mut kinds = BTreeSet::new();
    for sample in samples {
        let value = serde_json::to_value(&sample).expect("serializes");
        let object = value.as_object().expect("a table");
        let kind = object["kind"].as_str().expect("a kind").to_owned();
        let keys: BTreeSet<String> = object
            .keys()
            .filter(|key| *key != "kind")
            .cloned()
            .collect();
        let listed_keys: BTreeSet<String> = listed["keys"][&kind]
            .as_object()
            .unwrap_or_else(|| panic!("the schema lists no kind `{kind}`"))
            .keys()
            .cloned()
            .collect();
        assert_eq!(keys, listed_keys, "{kind}");
        kinds.insert(kind);
    }
    let listed_kinds: BTreeSet<String> = listed["kind"]
        .as_array()
        .expect("kinds")
        .iter()
        .map(|kind| kind.as_str().expect("a string").to_owned())
        .collect();
    assert_eq!(kinds, listed_kinds);
}

/// An item of a settings page, as `all-keys.toml` writes its kind.
fn page_with_item(item: &str) -> String {
    minimal(&format!(
        "[settings]\nk = true\n[[settings-page.section]]\n[[settings-page.section.item]]\n{item}"
    ))
}

#[test]
fn every_settings_item_type_of_the_schema_is_known_and_no_other_is() {
    let schema = schema();
    let types: Vec<&str> = schema["settings-items"]["type"]
        .as_array()
        .expect("types")
        .iter()
        .map(|kind| kind.as_str().expect("a string"))
        .collect();
    for kind in &types {
        let error = Manifest::parse(&page_with_item(&format!("type = \"{kind}\"")))
            .err()
            .map(|error| crate::chain::Chain(&error).to_string())
            .unwrap_or_default();
        assert!(!error.contains("unknown item type"), "{kind}: {error}");
    }
    let error = Manifest::parse(&page_with_item("type = \"chart\"")).expect_err("an unknown type");
    let chain = crate::chain::Chain(&error).to_string();
    assert!(chain.contains("unknown item type"), "{chain}");
}

#[test]
fn the_action_styles_of_the_schema_parse_and_no_other_does() {
    let schema = schema();
    let styles: Vec<&str> = schema["values"]["settings-items.action.style"]
        .as_array()
        .expect("styles")
        .iter()
        .map(|style| style.as_str().expect("a string"))
        .collect();
    for style in styles {
        Manifest::parse(&page_with_item(&format!(
            "type = \"action\"\nlabel = \"Go\"\nid = \"go\"\nstyle = \"{style}\""
        )))
        .unwrap_or_else(|error| panic!("{style}: {}", crate::chain::Chain(&error)));
    }
    Manifest::parse(&page_with_item(
        "type = \"action\"\nlabel = \"Go\"\nid = \"go\"\nstyle = \"loud\"",
    ))
    .expect_err("a style outside the set");
}

#[test]
fn the_platform_values_of_the_schema_parse_and_no_other_does() {
    let schema = schema();
    let values: Vec<&str> = schema["values"]["gadget.platforms"]
        .as_array()
        .expect("platform values")
        .iter()
        .map(|value| value.as_str().expect("a string"))
        .collect();
    assert!(!values.is_empty());
    for value in values {
        let source = crate::test_helpers::minimal("").replacen(
            "api = ",
            &format!("platforms = [\"{value}\"]\napi = "),
            1,
        );
        Manifest::parse(&source)
            .unwrap_or_else(|error| panic!("{value}: {}", crate::chain::Chain(&error)));
    }
}

#[test]
fn the_app_commands_of_the_schema_parse_under_their_own_names() {
    let schema = schema();
    let values: Vec<&str> = schema["values"]["permissions.app-commands"]
        .as_array()
        .expect("command names")
        .iter()
        .map(|value| value.as_str().expect("a string"))
        .collect();
    let names: Vec<String> = values.iter().map(|name| format!("\"{name}\"")).collect();
    let manifest = Manifest::parse(&crate::test_helpers::minimal(&format!(
        "[permissions]\napp-commands = [{}]",
        names.join(", ")
    )))
    .expect("every listed command parses");
    let parsed: Vec<&str> = manifest
        .permissions
        .expect("permissions")
        .app_commands
        .iter()
        .map(|command| command.name())
        .collect();
    assert_eq!(parsed, values);
}

#[test]
fn the_system_actions_of_the_schema_are_the_actions() {
    let schema = schema();
    let values: Vec<&str> = schema["values"]["permissions.system-actions"]
        .as_array()
        .expect("action names")
        .iter()
        .map(|value| value.as_str().expect("a string"))
        .collect();
    let names = crate::permissions::SystemAction::ALL.map(|action| action.name());
    assert_eq!(values, names);
}

// ----- the manifest that uses every key -------------------------------

fn all_keys() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/all-keys.toml");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    // The file is written for the host's own gadget API.
    text.replace(
        "api = \"0.10\"",
        &format!("api = \"{}\"", crate::api::GADGET_PACKAGE_API.track()),
    )
}

#[test]
fn the_manifest_that_uses_every_key_parses_without_an_unknown_key() {
    let manifest = Manifest::parse(&all_keys()).unwrap_or_else(|error| {
        panic!("{}", crate::chain::Chain(&error));
    });
    assert!(
        manifest.unknown_keys.is_empty(),
        "{:?}",
        manifest.unknown_keys
    );
}

/// Every key of the schema appears in `all-keys.toml`: each one deleted
/// from the text makes the file miss it, which this finds by name.
#[test]
fn the_manifest_that_uses_every_key_uses_each_key_of_the_schema() {
    let text = all_keys();
    let toml_value: toml::Value = toml::from_str(&text).expect("the file is TOML");
    let schema = schema();
    let mut missing = Vec::new();
    for (path, table) in schema["tables"].as_object().expect("tables") {
        let Some(found) = find_tables(&toml_value, path) else {
            missing.push(format!("table `{path}`"));
            continue;
        };
        for key in table["keys"].as_object().expect("keys").keys() {
            if !found.iter().any(|table| table.contains_key(key)) {
                missing.push(format!("`{path}` key `{key}`"));
            }
        }
    }
    assert!(missing.is_empty(), "{missing:#?}");
}

/// The TOML tables at the schema path `path`, such as `permissions.command[]`
/// or `shortcuts.<id>`.
fn find_tables<'a>(root: &'a toml::Value, path: &str) -> Option<Vec<&'a toml::Table>> {
    let mut current: Vec<&toml::Value> = vec![root];
    if !path.is_empty() {
        for segment in path.split('.') {
            let (name, many) = match segment.strip_suffix("[]") {
                Some(name) => (name, true),
                None => (segment, false),
            };
            let mut next = Vec::new();
            for value in &current {
                if name == "<id>" {
                    next.extend(value.as_table()?.values());
                    continue;
                }
                let child = value.as_table()?.get(name)?;
                match (many, child) {
                    (true, toml::Value::Array(items)) => next.extend(items),
                    _ => next.push(child),
                }
            }
            current = next;
        }
    }
    let tables: Vec<&toml::Table> = current
        .iter()
        .filter_map(|value| value.as_table())
        .collect();
    (!tables.is_empty()).then_some(tables)
}

/// `all-keys.toml` as a JSON tree, for the tests that delete one key.
fn all_keys_json() -> Value {
    let table: toml::Value = toml::from_str(&all_keys()).expect("the file is TOML");
    serde_json::to_value(table).expect("TOML is JSON")
}

/// The JSON pointers of the tables at the schema path `path`: `gadget`,
/// `shortcuts.<id>`, `permissions.command[]` and the tables of the
/// settings page items, `settings-items.<type>` and what is inside them.
fn pointers(root: &Value, path: &str) -> Vec<String> {
    let mut segments: Vec<&str> = if path.is_empty() {
        Vec::new()
    } else {
        path.split('.').collect()
    };
    let mut found = vec![String::new()];
    if segments.first() == Some(&"settings-items") {
        // The items of one `type`, wherever the sections put them.
        segments.remove(0);
        // A condition hangs off any kind of item.
        let kind = if segments[0] == "condition" {
            None
        } else {
            Some(segments.remove(0))
        };
        found.clear();
        let sections = root["settings-page"]["section"]
            .as_array()
            .expect("sections");
        for (section, entry) in sections.iter().enumerate() {
            for (item, value) in entry["item"].as_array().expect("items").iter().enumerate() {
                if kind.is_none_or(|kind| value["type"] == kind) {
                    found.push(format!("/settings-page/section/{section}/item/{item}"));
                }
            }
        }
    }
    for segment in segments {
        // The table of a condition is the item's `enabled-when`.
        let segment = if segment == "condition" {
            "enabled-when"
        } else {
            segment
        };
        let (name, many) = match segment.strip_suffix("[]") {
            Some(name) => (name, true),
            None => (segment, false),
        };
        let mut next = Vec::new();
        for pointer in &found {
            let at = if name == "<id>" {
                let table = root.pointer(pointer).and_then(Value::as_object);
                next.extend(
                    table
                        .into_iter()
                        .flat_map(|table| table.keys())
                        .map(|key| format!("{pointer}/{key}")),
                );
                continue;
            } else {
                format!("{pointer}/{name}")
            };
            match (many, root.pointer(&at)) {
                (true, Some(Value::Array(items))) => {
                    next.extend((0..items.len()).map(|index| format!("{at}/{index}")));
                }
                (false, Some(_)) => next.push(at),
                _ => {}
            }
        }
        found = next;
    }
    found
}

/// Keys whose removal fails for a reason beside the key: a section needs
/// an item, and a condition needs one of its two tests.
const NEEDED_BY_ANOTHER_RULE: [(&str, &str); 3] = [
    ("settings-page.section[]", "item"),
    ("settings-items.condition", "is"),
    ("settings-items.condition", "is-not"),
];

/// Tables other parts of the manifest name: the page's toggles read the
/// keys of `[settings]` and its shortcut items name a `[shortcuts]` entry,
/// so deleting either table breaks the page and not the table's own rule.
const REFERRED_TO: [(&str, &str); 2] = [("", "settings"), ("", "shortcuts")];

/// Each key the schema lists, deleted from its table in `all-keys.toml` on
/// its own: the manifest is refused when the schema calls the key required
/// and parses when it does not. That holds for the keys that hold tables
/// too, so a table that became required shows.
#[test]
fn a_required_key_is_required_and_an_optional_one_is_not() {
    let schema = schema();
    let root = all_keys_json();
    let mut tables: Vec<(String, &Value)> = Vec::new();
    for (path, table) in schema["tables"].as_object().expect("tables") {
        tables.push((path.clone(), &table["keys"]));
    }
    for (kind, keys) in schema["settings-items"]["keys"]
        .as_object()
        .expect("item keys")
    {
        tables.push((format!("settings-items.{kind}"), keys));
    }
    for (path, keys) in schema["settings-items"]["tables"]
        .as_object()
        .expect("item tables")
    {
        tables.push((path.clone(), keys));
    }

    let mut wrong = Vec::new();
    let mut checked = 0;
    for (path, keys) in tables {
        for (key, info) in keys.as_object().expect("keys") {
            let required = info["required"] == true;
            if REFERRED_TO.contains(&(path.as_str(), key.as_str()))
                || NEEDED_BY_ANOTHER_RULE.contains(&(path.as_str(), key.as_str()))
            {
                continue;
            }
            let at = pointers(&root, &path);
            assert!(!at.is_empty(), "all-keys.toml has no table at `{path}`");
            let mut present = false;
            for pointer in at {
                let mut changed = root.clone();
                let removed = changed
                    .pointer_mut(&pointer)
                    .and_then(Value::as_object_mut)
                    .and_then(|table| table.remove(key));
                // An item kind has several instances, and not every one
                // carries each optional key.
                if removed.is_none() {
                    continue;
                }
                present = true;
                let toml_value = toml::Value::try_from(&changed).expect("JSON is TOML");
                let source = toml::to_string(&toml_value).expect("TOML text");
                let parsed = Manifest::parse(&source).is_ok();
                checked += 1;
                if parsed == required {
                    wrong.push(format!(
                        "`{path}` key `{key}` is {} in the schema, and the manifest without it {}",
                        if required { "required" } else { "optional" },
                        if parsed { "parses" } else { "is refused" },
                    ));
                }
            }
            assert!(present, "all-keys.toml never uses `{path}` key `{key}`");
        }
    }
    assert!(checked > 60, "only {checked} keys were tried");
    assert!(wrong.is_empty(), "{wrong:#?}");
}
