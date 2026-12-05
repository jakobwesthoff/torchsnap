// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writes the gadget API a build used, and the UI level, into the
//! `[gadget]` table of a manifest.
//!
//! The host compares `api` with its own when it enables the gadget and
//! when it reviews an install, so a built gadget always names the API it
//! was built against. The edit keeps the author's comments, spacing and
//! key order: a key that exists changes where it stands, a key that
//! does not is appended to the table.

use toml_edit::{DocumentMut, Item, TableLike, Value};

use crate::error::Error;

/// The only UI level there is. A manifest that names another one keeps it.
pub const DEFAULT_LEVEL: i64 = 1;

/// `text` with `api` set and, when it names none, `level` set in its
/// `[gadget]` table. Stamping a stamped manifest returns it unchanged.
pub fn stamp_manifest(text: &str, api: &str) -> Result<String, Error> {
    let mut document: DocumentMut = text.parse().map_err(Error::NotToml)?;
    // `as_table_like_mut` takes both `[gadget]` and `gadget = { ... }`.
    let gadget = document
        .get_mut("gadget")
        .and_then(Item::as_table_like_mut)
        .ok_or(Error::NoGadgetTable)?;
    set_string(gadget, "api", api);
    if !gadget.contains_key("level") {
        gadget.insert("level", toml_edit::value(DEFAULT_LEVEL));
    }
    Ok(document.to_string())
}

/// Sets `key` to `value`. An existing value keeps its spacing and the
/// comment on its line.
fn set_string(table: &mut dyn TableLike, key: &str, value: &str) {
    let Some(item) = table.get_mut(key) else {
        table.insert(key, toml_edit::value(value));
        return;
    };
    match item.as_value_mut() {
        Some(current) if current.as_str() == Some(value) => {}
        Some(current) => {
            let decor = current.decor().clone();
            *current = Value::from(value);
            *current.decor_mut() = decor;
        }
        None => *item = toml_edit::value(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = "\
# A comment above the table.
[gadget]
id = \"hello\"
name = \"Hello\"
wasm = \"hello.wasm\"

[permissions]
clipboard = true
";

    fn parsed(text: &str) -> toml_edit::DocumentMut {
        text.parse().expect("the stamped manifest is TOML")
    }

    fn gadget_value(text: &str, key: &str) -> Option<String> {
        parsed(text)["gadget"][key]
            .as_value()
            .map(|value| value.to_string().trim().to_owned())
    }

    #[test]
    fn adds_the_api_and_level_at_the_end_of_the_gadget_table() {
        let stamped = stamp_manifest(MANIFEST, "0.3").expect("stamps");
        let lines: Vec<&str> = stamped.lines().collect();
        assert_eq!(lines[5], "api = \"0.3\"", "{stamped}");
        assert_eq!(lines[6], "level = 1", "{stamped}");
        assert_eq!(lines[7], "", "{stamped}");
        assert_eq!(lines[8], "[permissions]", "{stamped}");
        assert_eq!(lines[0], "# A comment above the table.");
    }

    #[test]
    fn replaces_a_stale_api_where_it_stands() {
        let stale = MANIFEST.replace("name = \"Hello\"\n", "name = \"Hello\"\napi = \"0.2\"\n");
        let stamped = stamp_manifest(&stale, "0.3").expect("stamps");
        assert_eq!(stamped.matches("api =").count(), 1, "{stamped}");
        assert!(
            stamped.contains("name = \"Hello\"\napi = \"0.3\"\n"),
            "{stamped}"
        );
        assert_eq!(gadget_value(&stamped, "api").as_deref(), Some("\"0.3\""));
    }

    #[test]
    fn a_comment_on_the_api_line_stays() {
        let stale = MANIFEST.replace(
            "name = \"Hello\"\n",
            "name = \"Hello\"\napi = \"0.2\"  # written by the build\n",
        );
        let stamped = stamp_manifest(&stale, "0.3").expect("stamps");
        assert!(
            stamped.contains("api = \"0.3\"  # written by the build\n"),
            "{stamped}"
        );
    }

    #[test]
    fn declares_level_one_when_the_manifest_has_no_level() {
        let stamped = stamp_manifest(MANIFEST, "0.3").expect("stamps");
        assert_eq!(gadget_value(&stamped, "level").as_deref(), Some("1"));
    }

    #[test]
    fn keeps_the_level_a_manifest_declares() {
        let with_level = MANIFEST.replace(
            "wasm = \"hello.wasm\"\n",
            "wasm = \"hello.wasm\"\nlevel = 2\n",
        );
        let stamped = stamp_manifest(&with_level, "0.3").expect("stamps");
        assert_eq!(gadget_value(&stamped, "level").as_deref(), Some("2"));
        assert_eq!(stamped.matches("level =").count(), 1, "{stamped}");
    }

    #[test]
    fn a_level_key_of_another_table_does_not_count() {
        let other = format!("{MANIFEST}\n[extra]\nlevel = 7\n");
        let stamped = stamp_manifest(&other, "0.3").expect("stamps");
        assert_eq!(gadget_value(&stamped, "level").as_deref(), Some("1"));
        assert_eq!(parsed(&stamped)["extra"]["level"].as_integer(), Some(7));
    }

    #[test]
    fn an_api_key_of_another_table_is_left_alone() {
        let other = format!("{MANIFEST}api = \"keep\"\n");
        let stamped = stamp_manifest(&other, "0.3").expect("stamps");
        assert_eq!(
            parsed(&stamped)["permissions"]["api"].as_str(),
            Some("keep")
        );
        assert_eq!(gadget_value(&stamped, "api").as_deref(), Some("\"0.3\""));
    }

    #[test]
    fn a_second_stamp_changes_nothing() {
        let once = stamp_manifest(MANIFEST, "0.3").expect("stamps");
        assert_eq!(stamp_manifest(&once, "0.3").expect("stamps again"), once);
    }

    #[test]
    fn the_gadget_table_may_be_the_last_one_and_end_without_a_newline() {
        let stamped =
            stamp_manifest("[gadget]\nid = \"x\"\nwasm = \"x.wasm\"", "0.3").expect("stamps");
        assert_eq!(gadget_value(&stamped, "api").as_deref(), Some("\"0.3\""));
        assert_eq!(gadget_value(&stamped, "level").as_deref(), Some("1"));
    }

    #[test]
    fn an_inline_gadget_table_is_stamped_too() {
        let stamped =
            stamp_manifest("gadget = { id = \"x\", wasm = \"x.wasm\" }\n", "0.3").expect("stamps");
        assert_eq!(gadget_value(&stamped, "api").as_deref(), Some("\"0.3\""));
    }

    #[test]
    fn a_manifest_without_a_gadget_table_is_refused() {
        let error =
            stamp_manifest("[permissions]\nclipboard = true\n", "0.3").expect_err("no table");
        assert!(matches!(error, Error::NoGadgetTable), "{error}");
        assert!(error.to_string().contains("[gadget]"));
    }

    #[test]
    fn a_gadget_key_that_is_no_table_is_refused() {
        let error = stamp_manifest("gadget = 3\n", "0.3").expect_err("not a table");
        assert!(matches!(error, Error::NoGadgetTable), "{error}");
    }

    #[test]
    fn text_that_is_not_toml_is_refused() {
        let error = stamp_manifest("[gadget\nid = ", "0.3").expect_err("not TOML");
        assert!(matches!(error, Error::NotToml(_)), "{error}");
    }
}
