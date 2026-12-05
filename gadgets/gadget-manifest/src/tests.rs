// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::test_helpers::{minimal, minimal_declaring};

fn with_version(version: &str, extra: &str) -> String {
    minimal(extra).replace("version = \"0.1.0\"", &format!("version = \"{version}\""))
}

fn version_refusal(version: &str) -> String {
    format!("invalid `gadget.version`: `{version}` is not a semantic version such as `1.2.0`")
}

#[test]
fn a_semantic_version_parses() {
    for version in [
        "0.1.0",
        "1.2.3",
        "1.0.0-beta.1",
        "1.0.0+build.5",
        "10.20.30",
    ] {
        let manifest = Manifest::parse(&with_version(version, "")).expect(version);
        assert_eq!(manifest.gadget.version, version);
    }
}

/// Each version is refused on its own, with the version in the text.
#[test]
fn a_version_that_is_no_semantic_version_refuses_the_manifest() {
    let accepted: Vec<String> = ["latest", "1.0", "v1.0.0", "1", "", "1.0.0.0", "01.0.0"]
        .into_iter()
        .filter_map(
            |version| match Manifest::parse(&with_version(version, "")) {
                Ok(_) => Some(format!("{version:?}: parses")),
                Err(error) if error.to_string() == version_refusal(version) => None,
                Err(error) => Some(format!("{version:?}: {error}")),
            },
        )
        .collect();
    assert!(accepted.is_empty(), "{accepted:#?}");
}

/// The version is judged with the header, so a gadget for another API
/// gets the same refusal.
#[test]
fn a_gadget_for_another_api_with_a_bad_version_is_refused() {
    let source =
        minimal_declaring("0.2", "").replace("version = \"0.1.0\"", "version = \"latest\"");
    let error = Manifest::parse(&source).expect_err("the version is checked for every API");
    assert_eq!(error.to_string(), version_refusal("latest"));
}

/// The host cannot judge a gadget that does not say which API it was
/// built for, so the load fails and names the field and the tool that
/// writes it.
#[test]
fn a_manifest_without_api_is_refused_naming_the_field() {
    let source = "[gadget]\nid = \"no-api\"\nname = \"No API\"\ndescription = \"d\"\n\
                  version = \"0.1.0\"\nwasm = \"no_api.wasm\"\nicon = \"heroicons:beaker\"\n";

    let error = Manifest::parse(source).expect_err("`api` is required");

    let text = error.to_string();
    assert!(
        text.contains("`[gadget] api`") && text.contains("cargo torchsnap build"),
        "{text}"
    );
}

// ----- unknown keys ------------------------------------------------

#[test]
fn unknown_keys_of_the_root_and_the_gadget_table_are_listed() {
    let manifest = Manifest::parse(&minimal(
        "author = \"Jane\"\nprefixs = [\"!\"]\n[frontend]\nlauncher-bundle = \"x.js\"\n[permission]\nclipboard = true",
    ))
    .expect("unknown keys are no reason to refuse");
    assert_eq!(
        manifest.unknown_keys,
        ["frontend", "gadget.author", "gadget.prefixs", "permission"]
    );
    assert_eq!(
        manifest.unknown_key_warnings()[0],
        "manifest.toml has the key `frontend`, which this Torchsnap does not know and ignores"
    );
}

/// A manifest that uses every table and every `[gadget]` key this host
/// reads has no unknown key.
#[test]
fn every_key_the_host_reads_is_known() {
    let manifest = Manifest::parse(&minimal(
        "[settings]\nflag = true\n\
             [shortcuts]\nopen = { label = \"Open\", default = \"CmdOrCtrl+O\" }\n\
             [storage.sql]\nmigrations = []\n\
             [schedules.a]\ncron = \"* * * * *\"\n\
             [permissions]\napp-icons = true\n\
             [[settings-page.section]]\ntitle = \"Main\"\n\
             [[settings-page.section.item]]\ntype = \"toggle\"\nkey = \"flag\"\nlabel = \"Flag\"",
    ))
    .expect("the manifest parses");
    assert!(
        manifest.unknown_keys.is_empty(),
        "{:?}",
        manifest.unknown_keys
    );
}

/// Only the root and `[gadget]` are looked at; a key the host does not
/// read inside another table is ignored without a word.
#[test]
fn keys_inside_other_tables_are_not_listed() {
    let manifest = Manifest::parse(&minimal(
        "[storage]\nkv = true\n\
             [schedules.a]\ncron = \"* * * * *\"\n\
             [shortcuts]\nopen = { label = \"Open\", default = \"CmdOrCtrl+O\", hint = \"x\" }",
    ))
    .expect("the manifest parses");
    assert!(
        manifest.unknown_keys.is_empty(),
        "{:?}",
        manifest.unknown_keys
    );
}

/// The manifest of a gadget for another API is read no further than
/// its header, so none of its keys is judged.
#[test]
fn a_gadget_for_another_api_lists_no_unknown_key() {
    let manifest = Manifest::parse(&minimal_declaring(
        "0.2",
        "author = \"Jane\"\n[frontend]\nx = 1",
    ))
    .expect("the header parses");
    assert!(
        manifest.unknown_keys.is_empty(),
        "{:?}",
        manifest.unknown_keys
    );
}

// ----- gadget ids ----------------------------------------------------

/// A refused id names the id the author most likely meant: accents and
/// ligatures folded to plain letters, lowercase, every other character a
/// hyphen, no hyphen at either end. Each case is checked on its own.
#[test]
fn a_refused_id_names_the_id_it_most_likely_meant() {
    let allowed = "only lowercase letters, digits and hyphens are allowed";
    let wrong: Vec<String> = [
        (
            "app.calc",
            format!("gadget id `app.calc` contains invalid character `.`: {allowed}, use `app-calc`"),
        ),
        (
            "Upper",
            format!("gadget id `Upper` contains invalid character `U`: {allowed}, use `upper`"),
        ),
        (
            "my_gadget",
            format!("gadget id `my_gadget` contains invalid character `_`: {allowed}, use `my-gadget`"),
        ),
        (
            "app..calc",
            format!("gadget id `app..calc` contains invalid character `.`: {allowed}, use `app--calc`"),
        ),
        (
            "pl\u{fc}gin",
            format!("gadget id `pl\u{fc}gin` contains invalid character `\u{fc}`: {allowed}, use `plugin`"),
        ),
        (
            "Caf\u{e9}",
            format!("gadget id `Caf\u{e9}` contains invalid character `C`: {allowed}, use `cafe`"),
        ),
        (
            "\u{fb01}le",
            format!("gadget id `\u{fb01}le` contains invalid character `\u{fb01}`: {allowed}, use `file`"),
        ),
        (
            "Weather.",
            format!("gadget id `Weather.` contains invalid character `W`: {allowed}, use `weather`"),
        ),
        (
            "-leading",
            "gadget id `-leading` must not start or end with a hyphen, use `leading`".to_owned(),
        ),
        (
            "trailing-",
            "gadget id `trailing-` must not start or end with a hyphen, use `trailing`".to_owned(),
        ),
        (
            "-",
            "gadget id `-` must not start or end with a hyphen".to_owned(),
        ),
        (
            "__",
            format!("gadget id `__` contains invalid character `_`: {allowed}"),
        ),
    ]
    .into_iter()
    .filter_map(|(id, text)| match validate_gadget_id(id) {
        Ok(()) => Some(format!("{id:?}: accepted")),
        Err(error) if error.to_string() == text => None,
        Err(error) => Some(format!("{id:?}: {error}")),
    })
    .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn two_hyphens_in_a_row_are_allowed() {
    validate_gadget_id("app--calc").expect("`--` is allowed");
}

#[test]
fn a_manifest_with_a_refused_id_names_the_id_it_most_likely_meant() {
    let error = Manifest::parse(&minimal("").replace("test-gadget", "app.calc"))
        .expect_err("the id has a dot");
    let text = crate::chain::Chain(&error).to_string();
    assert!(text.contains(", use `app-calc`"), "{text}");
}

// =========================================================
// The `GadgetId` type
// =========================================================

#[test]
fn a_valid_id_builds_a_gadget_id_that_reads_back_unchanged() {
    for id in ["calculator", "app--calc", "a1-b2", "9"] {
        let gadget = GadgetId::new(id).expect(id);
        assert_eq!(gadget.as_str(), id);
        assert_eq!(gadget.to_string(), id);
    }
}

/// The constructor, the string parser and the serde parser share one rule,
/// so an id refused by one is refused by the others with the same error.
#[test]
fn the_constructor_and_the_parser_refuse_what_the_rule_refuses() {
    for id in [
        "",
        "-lead",
        "trail-",
        "Upper",
        "dot.ted",
        "pl\u{fc}gin",
        "a b",
    ] {
        let expected = validate_gadget_id(id).expect_err(id);
        assert_eq!(GadgetId::new(id), Err(expected.clone()), "new({id:?})");
        assert_eq!(id.parse::<GadgetId>(), Err(expected), "parse({id:?})");
    }
}

#[test]
fn a_gadget_id_parses_from_a_str() {
    let gadget: GadgetId = "weather".parse().expect("a valid id");
    assert_eq!(gadget, GadgetId::new("weather").expect("a valid id"));
}

#[test]
fn gadget_ids_sort_like_their_strings() {
    let mut ids: Vec<GadgetId> = ["zeta", "alpha", "a-b", "alpha2"]
        .into_iter()
        .map(|id| GadgetId::new(id).expect(id))
        .collect();
    ids.sort();
    let sorted: Vec<&str> = ids.iter().map(GadgetId::as_str).collect();
    assert_eq!(sorted, ["a-b", "alpha", "alpha2", "zeta"]);
}

/// `Borrow<str>` lets a map keyed by `GadgetId` be asked with a plain
/// `&str`, which only works when hashing and ordering agree with `str`.
#[test]
fn a_map_keyed_by_gadget_id_is_asked_with_a_str() {
    let id = GadgetId::new("calculator").expect("a valid id");
    let hashed: std::collections::HashMap<GadgetId, u8> = [(id.clone(), 1)].into();
    let ordered: std::collections::BTreeMap<GadgetId, u8> = [(id, 2)].into();
    assert_eq!(hashed.get("calculator"), Some(&1));
    assert_eq!(ordered.get("calculator"), Some(&2));
    assert_eq!(hashed.get("other"), None);
}

#[test]
fn a_gadget_id_round_trips_through_json_as_a_plain_string() {
    let id = GadgetId::new("calculator").expect("a valid id");
    let json = serde_json::to_string(&id).expect("serializes");
    assert_eq!(json, "\"calculator\"");
    assert_eq!(serde_json::from_str::<GadgetId>(&json).expect("parses"), id);
    assert!(serde_json::from_str::<GadgetId>("\"Bad Id\"").is_err());
}

// =========================================================
// `ItemId` and `EntryRef`
// =========================================================

/// An item id is the free text a gadget gives one of its results, so
/// nothing is refused: spaces, paths, the empty string.
#[test]
fn an_item_id_keeps_any_text() {
    for text in ["", "File: /tmp/a b.txt", "\u{1f600}", "-x-"] {
        assert_eq!(ItemId::new(text).as_str(), text);
        assert_eq!(ItemId::from(text).to_string(), text);
    }
}

#[test]
fn an_entry_ref_names_the_gadget_and_the_item() {
    let entry = EntryRef::new(
        GadgetId::new("clipboard").expect("a valid id"),
        ItemId::new("row 7"),
    );
    assert_eq!(entry.gadget.as_str(), "clipboard");
    assert_eq!(entry.item.as_str(), "row 7");
    assert_eq!(entry.to_string(), "clipboard/row 7");
}

#[test]
fn an_item_id_is_a_plain_string_in_json() {
    let id = ItemId::new("File: /tmp/a b.txt");
    let json = serde_json::to_string(&id).expect("serializes");
    assert_eq!(json, "\"File: /tmp/a b.txt\"");
    assert_eq!(serde_json::from_str::<ItemId>(&json).expect("parses"), id);
}

#[test]
fn ids_compare_with_plain_strings() {
    assert_eq!(GadgetId::new("calc").expect("a valid id"), "calc");
    assert_eq!(ItemId::new("row 7"), "row 7");
    assert_ne!(ItemId::new("row 7"), "row 8");
}

#[test]
fn entry_refs_are_equal_when_gadget_and_item_are() {
    let a = EntryRef::new(GadgetId::new("a").expect("valid"), ItemId::new("1"));
    let same = EntryRef::new(GadgetId::new("a").expect("valid"), ItemId::new("1"));
    let other_gadget = EntryRef::new(GadgetId::new("b").expect("valid"), ItemId::new("1"));
    let other_item = EntryRef::new(GadgetId::new("a").expect("valid"), ItemId::new("2"));
    assert_eq!(a, same);
    assert_ne!(a, other_gadget);
    assert_ne!(a, other_item);
    assert!(a < other_item && other_item < other_gadget);
}
