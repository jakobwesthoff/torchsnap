// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The public API of the SDK shows no generated type.
//!
//! The modules of the SDK own the types they show (P15). A gadget that
//! names a generated type moves with the WIT, so no public item of the
//! crate may mention one. The scan reads the source of every module that
//! is not `#[doc(hidden)]` or private to the crate, below the line where
//! its tests begin, and flags every public `use`, `type`, `fn`, `const`,
//! `static`, `struct`, `enum`, `trait` and field whose text names a generated
//! module, or an item the file imported from one.

use std::collections::BTreeSet;

/// Words that name the generated bindings or the module the `testing`
/// feature swaps for them.
const RAW_PATHS: [&str; 6] = [
    "wit::",
    "bindings",
    "torchsnap::",
    "imports::",
    "exports::",
    "wit_",
];

/// The identifiers in `text`.
fn words(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut word = String::new();
    for character in text.chars().chain(std::iter::once(' ')) {
        if character.is_alphanumeric() || character == '_' {
            word.push(character);
        } else if !word.is_empty() {
            found.insert(std::mem::take(&mut word));
        }
    }
    found
}

/// The names `source` imports from the generated bindings or the fakes that
/// stand in for them: `use crate::torchsnap::host::http::{HttpError, X as Y};`
/// binds `HttpError` and `Y`, and `use crate::torchsnap::host::requests as
/// wit;` binds `wit`.
fn imported_raw_names(source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let line = line.trim();
        if !(line.starts_with("use crate::torchsnap")
            || line.starts_with("use crate::imports")
            || line.starts_with("use crate::exports"))
        {
            continue;
        }
        let mut statement = line.to_owned();
        while !statement.ends_with(';') {
            let Some(next) = lines.next() else { break };
            statement.push(' ');
            statement.push_str(next.trim());
        }
        let list = statement.rsplit("::").next().unwrap_or("");
        let bound = if statement.contains('{') {
            let open = statement.find('{').unwrap_or(0);
            statement[open..].to_owned()
        } else if let Some((_, alias)) = list.rsplit_once(" as ") {
            alias.to_owned()
        } else {
            list.to_owned()
        };
        // In `Name as Alias` only the alias is bound.
        let bound = bound
            .split(',')
            .map(|part| part.rsplit(" as ").next().unwrap_or(part))
            .collect::<Vec<_>>()
            .join(",");
        names.extend(words(&bound));
    }
    names.remove("self");
    names
}

/// The public items of `source` that show a generated type, each as the
/// text up to its body. `source` is cut where the tests begin, and an item
/// marked `#[doc(hidden)]` is left out.
pub(crate) fn exposed(source: &str) -> Vec<String> {
    let source = source
        .find("\n#[cfg(test)]")
        .map_or(source, |end| &source[..end]);
    let imported = imported_raw_names(source);
    let mut found = Vec::new();
    let mut hidden = false;
    // The closing line of the struct that is not public and being read.
    let mut private_until: Option<String> = None;
    let mut lines = source.lines();
    while let Some(raw) = lines.next() {
        let line = raw.trim();
        if let Some(end) = &private_until {
            if raw == end {
                private_until = None;
            }
            continue;
        }
        let private_struct = (line.starts_with("pub(") || !line.starts_with("pub "))
            && (line.contains("struct ") || line.contains("enum "))
            && line.ends_with('{');
        if private_struct {
            let indent = &raw[..raw.len() - raw.trim_start().len()];
            private_until = Some(format!("{indent}}}"));
            hidden = false;
            continue;
        }
        if line.starts_with("#[doc(hidden)]") {
            hidden = true;
            continue;
        }
        if line.starts_with('#') || line.starts_with("//") || line.is_empty() {
            continue;
        }
        let public =
            line.starts_with("pub ") && !line.starts_with("pub(") && !line.starts_with("pub mod ");
        if public {
            let mut statement = line.to_owned();
            // An item ends at its `;` or the `{` of its body, a field at its
            // `,`.
            let is_field = ![
                "use ", "fn ", "async ", "type ", "const ", "static ", "struct ", "enum ",
                "trait ", "unsafe ",
            ]
            .iter()
            .any(|keyword| line["pub ".len()..].starts_with(keyword));
            while !statement.ends_with(';')
                && !statement.ends_with('{')
                && !(is_field && (statement.ends_with(',') || statement.ends_with('}')))
            {
                let Some(next) = lines.next() else { break };
                statement.push(' ');
                statement.push_str(next.trim());
            }
            let names = words(&statement);
            let raw = RAW_PATHS.iter().any(|path| statement.contains(path))
                || imported.iter().any(|name| names.contains(name));
            if raw && !hidden {
                found.push(statement);
            }
        }
        hidden = false;
    }
    found
}

#[test]
fn a_public_item_that_names_a_generated_type_is_found() {
    for mutation in [
        "pub fn f(\n    first: u8,\n    second: wit::X,\n) -> u8 {",
        "pub use wit::FsError;",
        "pub fn f() -> wit::X {",
        "pub type T = wit::X;",
        "pub use crate::torchsnap::host::http::HttpError;",
        "pub struct S {\n    pub field: crate::torchsnap::host::http::HttpError,\n}",
    ] {
        assert_eq!(exposed(mutation).len(), 1, "{mutation}");
    }
    let imported = "use crate::torchsnap::host::http::{HttpError, HttpMethod as Method};\n";
    for mutation in [
        "pub fn f() -> HttpError {",
        "pub fn f(method: Method) {",
        "pub struct S {\n    pub error: HttpError,\n}",
        "pub use HttpError as Error;",
    ] {
        let source = format!("{imported}{mutation}\n");
        assert_eq!(exposed(&source).len(), 1, "{mutation}");
    }
}

#[test]
fn a_field_of_a_struct_that_is_not_public_is_left_alone() {
    let source = "use crate::torchsnap::host::http::HttpError;\n\
                  pub(crate) struct State {\n    pub error: HttpError,\n}\n\
                  struct Inner {\n    pub error: HttpError,\n}\n\
                  pub struct Shown {\n    pub error: HttpError,\n}\n";
    let found = exposed(source);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("pub error"), "{found:?}");
}

#[test]
fn a_public_item_that_names_none_is_left_alone() {
    let source = "use crate::torchsnap::host::http::HttpError;\n\
                  pub fn f() -> Result<(), MyError> {\n\
                  pub(crate) fn g() -> HttpError {\n\
                  #[doc(hidden)]\npub fn h() -> HttpError {\n\
                  fn i() -> HttpError {\n\
                  #[cfg(test)]\nmod tests {\npub fn t() -> HttpError {\n}\n";
    assert_eq!(exposed(source), Vec::<String>::new());
}

/// The source of every module of the SDK that shows items to a gadget:
/// not the generated bindings, the fakes' stand-in modules, nor the
/// `#[doc(hidden)]` modules the macros reach.
const SOURCES: [(&str, &str); 24] = [
    ("assets.rs", include_str!("assets.rs")),
    ("cache.rs", include_str!("cache.rs")),
    ("catalog.rs", include_str!("catalog.rs")),
    ("clipboard.rs", include_str!("clipboard.rs")),
    ("command.rs", include_str!("command.rs")),
    ("data.rs", include_str!("data.rs")),
    ("effects.rs", include_str!("effects.rs")),
    ("executor.rs", include_str!("executor.rs")),
    ("filesystem.rs", include_str!("filesystem.rs")),
    ("frecency.rs", include_str!("frecency.rs")),
    ("gadget.rs", include_str!("gadget.rs")),
    ("http.rs", include_str!("http.rs")),
    ("logging.rs", include_str!("logging.rs")),
    ("opener.rs", include_str!("opener.rs")),
    ("path_resolver.rs", include_str!("path_resolver.rs")),
    ("platform.rs", include_str!("platform.rs")),
    ("query.rs", include_str!("query.rs")),
    ("runtime/mod.rs", include_str!("runtime/mod.rs")),
    ("settings.rs", include_str!("settings.rs")),
    ("settings_page.rs", include_str!("settings_page.rs")),
    ("sql_storage.rs", include_str!("sql_storage.rs")),
    ("time.rs", include_str!("time.rs")),
    ("tree.rs", include_str!("tree.rs")),
    ("website_metadata.rs", include_str!("website_metadata.rs")),
];

/// The modules of the `testing` feature that are public.
const TESTING_SOURCES: [(&str, &str); 7] = [
    ("testing/answer.rs", include_str!("testing/answer.rs")),
    ("testing/driver.rs", include_str!("testing/driver.rs")),
    ("testing/manifest.rs", include_str!("testing/manifest.rs")),
    ("testing/mod.rs", include_str!("testing/mod.rs")),
    ("testing/session.rs", include_str!("testing/session.rs")),
    ("testing/state.rs", include_str!("testing/state.rs")),
    ("lib.rs", include_str!("lib.rs")),
];

/// Items of private modules that are `pub` for the crate's own code and
/// that the crate does not re-export, each with the reason.
const NOT_EXPORTED: [(&str, &str); 1] = [(
    "sql_storage.rs",
    // The typed `sql-error` of the next step gives `sql_storage` its own
    // `SqlValue`, `SqlHandle` and `Row`; until then it re-exports the
    // generated ones (plan 14.11).
    "pub use crate::imports::sql_storage::{SqlHandle, SqlValue, connection};",
)];

#[test]
fn no_public_item_of_the_sdk_shows_a_generated_type() {
    let mut shown = Vec::new();
    for (file, source) in SOURCES.iter().chain(TESTING_SOURCES.iter()) {
        for statement in exposed(source) {
            let allowed = NOT_EXPORTED
                .iter()
                .any(|(allowed_file, text)| allowed_file == file && statement.contains(text));
            if !allowed {
                shown.push(format!("{file}: {statement}"));
            }
        }
    }
    assert!(shown.is_empty(), "generated types in the API: {shown:#?}");
}
