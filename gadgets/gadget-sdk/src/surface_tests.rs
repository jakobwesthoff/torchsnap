// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The public API of the SDK shows no generated type.
//!
//! The modules of the SDK own the types they show (P15). A gadget that
//! names a generated type moves with the WIT, so no public item of the
//! crate may mention one. The scan reads the source of every module that
//! is not `#[doc(hidden)]`, leaves out what `#[cfg(test)]` marks, and flags
//! every public `use`, `type`, `fn`, `const`, `static`, `struct`, `enum`,
//! `trait` and field, the payload of every variant, the signature of every
//! method of a public trait and every associated type, whose text names a
//! generated module or an item the file imported from one. A test checks
//! that the list of sources covers every module the crate declares.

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

/// Identifiers that name the generated bindings in a `use`: an import
/// that has one of them in its path binds raw names.
const RAW_WORDS: [&str; 5] = ["torchsnap", "bindings", "imports", "exports", "wit"];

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

/// The names `source` binds with a `use` that comes from the generated
/// bindings or the fakes that stand in for them: in `use
/// crate::torchsnap::host::http::{HttpError, X as Y};` the names `HttpError`
/// and `Y`, in `use crate::torchsnap::host::requests as wit;` the name
/// `wit`, in `use crate::{torchsnap::host::A, other::B};` the names `A` and
/// `B`. A name is bound where the path of the import ends: before a `,` or
/// a `}` or the `;`, an alias after `as` replacing the name before it.
fn imported_raw_names(source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let line = line.trim();
        if !line.starts_with("use ") {
            continue;
        }
        let mut statement = line.to_owned();
        while !statement.ends_with(';') {
            let Some(next) = lines.next() else { break };
            statement.push(' ');
            statement.push_str(next.trim());
        }
        if !words(&statement)
            .iter()
            .any(|word| RAW_WORDS.contains(&word.as_str()))
        {
            continue;
        }
        let text = statement.replace(" as ", " as_ ");
        let characters: Vec<char> = text.chars().collect();
        let mut at = 0;
        while at < characters.len() {
            if characters[at].is_alphanumeric() || characters[at] == '_' {
                let start = at;
                while at < characters.len()
                    && (characters[at].is_alphanumeric() || characters[at] == '_')
                {
                    at += 1;
                }
                let word: String = characters[start..at].iter().collect();
                let rest: String = characters[at..].iter().collect();
                let ends_path = matches!(rest.trim_start().chars().next(), Some(',' | '}' | ';'));
                if ends_path && word != "self" {
                    names.insert(word);
                }
            } else {
                at += 1;
            }
        }
    }
    names.remove("self");
    names
}

/// Where in `lines` the item after a `#[cfg(test)]` attribute ends: a
/// `mod x;` or a one-line item ends at its line, a block at the closing
/// line of the same indentation. Returns the closing line to wait for, or
/// `None` when the item is already over.
fn test_item_end(first: &str, raw: &str) -> Option<String> {
    let line = first.trim();
    if line.ends_with(';') || (line.starts_with("use ") && line.ends_with(';')) {
        return None;
    }
    if line.ends_with('{') {
        let indent = &raw[..raw.len() - raw.trim_start().len()];
        return Some(format!("{indent}}}"));
    }
    None
}

/// The public items of `source` that show a generated type, each as the
/// text up to its body. What a `#[cfg(test)]` marks is left out, and so is
/// an item marked `#[doc(hidden)]`.
pub(crate) fn exposed(source: &str) -> Vec<String> {
    let imported = imported_raw_names(source);
    let raw_in = |statement: &str| {
        let names = words(statement);
        RAW_PATHS.iter().any(|path| statement.contains(path))
            || imported.iter().any(|name| names.contains(name))
    };
    let mut found = Vec::new();
    let mut hidden = false;
    let mut after_cfg_test = false;
    // The closing line of the block being skipped, and why.
    let mut skip_until: Option<String> = None;
    // The closing line of the body of a public enum or trait, whose
    // variants and method signatures are public.
    let mut open_body: Option<(String, bool)> = None;
    let mut lines = source.lines();
    while let Some(raw) = lines.next() {
        let line = raw.trim();
        if let Some(end) = &skip_until {
            if raw == end {
                skip_until = None;
            }
            continue;
        }
        if after_cfg_test {
            if line.starts_with('#') || line.starts_with("//") || line.is_empty() {
                continue;
            }
            after_cfg_test = false;
            skip_until = test_item_end(line, raw);
            continue;
        }
        if line == "#[cfg(test)]" {
            after_cfg_test = true;
            continue;
        }
        if let Some((end, _)) = &open_body
            && raw == end
        {
            open_body = None;
            continue;
        }
        if let Some((_, is_trait)) = &open_body {
            if line.starts_with('#') || line.starts_with("//") || line.is_empty() {
                continue;
            }
            // A variant of a public enum, or a method or type of a public
            // trait, up to its `;` or `{` (a variant up to its `,`).
            let first_indent = raw[..raw.len() - raw.trim_start().len()].to_owned();
            let mut statement = line.to_owned();
            while !statement.ends_with(';')
                && !statement.ends_with('{')
                && !(!*is_trait && (statement.ends_with(',') || statement.ends_with('}')))
            {
                let Some(next) = lines.next() else { break };
                statement.push(' ');
                statement.push_str(next.trim());
            }
            // A struct-like variant spans its braces.
            if !*is_trait && statement.ends_with('{') {
                while !statement.ends_with("},") && !statement.ends_with('}') {
                    let Some(next) = lines.next() else { break };
                    statement.push(' ');
                    statement.push_str(next.trim());
                }
            }
            if raw_in(&statement) && !hidden {
                found.push(statement.clone());
            }
            // The body of a method with a default is not a signature.
            if *is_trait && statement.ends_with('{') {
                skip_until = Some(format!("{first_indent}}}"));
            }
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
        let private_type = (line.starts_with("pub(") || !line.starts_with("pub "))
            && (line.contains("struct ") || line.contains("enum "))
            && line.ends_with('{');
        if private_type {
            let indent = &raw[..raw.len() - raw.trim_start().len()];
            skip_until = Some(format!("{indent}}}"));
            hidden = false;
            continue;
        }
        // An associated type is as public as the type it belongs to: a
        // `Deref` target or an iterator item shows up in the signatures of
        // its users.
        let associated = line.starts_with("type ");
        if public || associated {
            let mut statement = line.to_owned();
            // An item ends at its `;` or the `{` of its body, a field at its
            // `,`.
            let is_field = public
                && ![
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
            if raw_in(&statement) && !hidden {
                found.push(statement.clone());
            }
            let opens_body = statement.ends_with('{');
            let keyword = line.trim_start_matches("pub ");
            if public
                && opens_body
                && (keyword.starts_with("enum ") || keyword.starts_with("trait "))
            {
                let indent = &raw[..raw.len() - raw.trim_start().len()];
                open_body = Some((format!("{indent}}}"), keyword.starts_with("trait ")));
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
        "pub struct S(pub wit::X);",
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
fn the_other_ways_to_import_a_generated_item_are_found() {
    for (import, name) in [
        (
            "use crate::bindings::torchsnap::host::http::HttpError;",
            "HttpError",
        ),
        (
            "use crate::{torchsnap::host::http::HttpError, other::Thing};",
            "HttpError",
        ),
        ("use crate::torchsnap::host::requests as host;", "host"),
        ("use super::wit as host;", "host"),
        ("use crate::exports::gadget::Guest as Server;", "Server"),
    ] {
        let source = format!("{import}\npub fn f() -> {name} {{\n}}\n");
        assert_eq!(exposed(&source).len(), 1, "{import}");
    }
    // A name no import of the bindings binds is left alone.
    let source =
        "use crate::{torchsnap::host::http::HttpError, other::Thing};\npub fn f() -> Other {\n}\n";
    assert_eq!(exposed(source), Vec::<String>::new());
}

#[test]
fn the_variants_of_a_public_enum_and_the_methods_of_a_public_trait_are_found() {
    for mutation in [
        "pub enum E {\n    Plain,\n    Payload(wit::X),\n}",
        "pub enum E {\n    Struct {\n        field: wit::X,\n    },\n}",
        "pub trait T {\n    fn get(&self) -> wit::X;\n}",
        "pub trait T {\n    fn get(\n        &self,\n        arg: wit::X,\n    ) -> u8;\n}",
        "impl std::ops::Deref for S {\n    type Target = wit::X;\n}",
    ] {
        assert_eq!(exposed(mutation).len(), 1, "{mutation}");
    }
    let clean = "pub enum E {\n    Plain,\n    Payload(String),\n}\n\
                 pub trait T {\n    fn get(&self) -> u8;\n}\n";
    assert_eq!(exposed(clean), Vec::<String>::new());
}

#[test]
fn only_the_item_after_a_cfg_test_is_left_out() {
    let source = "#[cfg(test)]\nmod a;\npub fn f() -> wit::X {\n}\n";
    assert_eq!(exposed(source).len(), 1);
    let block = "#[cfg(test)]\nmod tests {\n    pub fn t() -> wit::X {\n    }\n}\n\
                 pub fn f() -> wit::X {\n}\n";
    assert_eq!(exposed(block).len(), 1);
    // A cfg of a feature is no test attribute.
    let feature = "#[cfg(feature = \"testing\")]\npub fn f() -> wit::X {\n}\n";
    assert_eq!(exposed(feature).len(), 1);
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

/// The sources of the modules that show items to a gadget, by the file
/// under `src`: not the generated bindings and not the modules the macros
/// alone reach.
const SOURCES: [(&str, &str); 26] = [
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
    ("views.rs", include_str!("views.rs")),
    ("website_metadata.rs", include_str!("website_metadata.rs")),
    ("lib.rs", include_str!("lib.rs")),
];

/// The modules of the `testing` feature that are public.
const TESTING_SOURCES: [(&str, &str); 6] = [
    ("testing/answer.rs", include_str!("testing/answer.rs")),
    ("testing/driver.rs", include_str!("testing/driver.rs")),
    ("testing/manifest.rs", include_str!("testing/manifest.rs")),
    ("testing/mod.rs", include_str!("testing/mod.rs")),
    ("testing/session.rs", include_str!("testing/session.rs")),
    ("testing/state.rs", include_str!("testing/state.rs")),
];

/// Modules the crate declares that no gadget sees as such, each with the
/// reason: they are `#[doc(hidden)]` and the macros alone reach them, or
/// they are the stand-ins of the fakes, which are `pub(crate)`.
const NOT_SCANNED: [(&str, &str); 4] = [
    ("prelude", "inline in lib.rs, which is scanned"),
    (
        "adapter",
        "#[doc(hidden)]: the macros call it with the generated types",
    ),
    (
        "bindings",
        "#[doc(hidden)]: the generated bindings themselves",
    ),
    (
        "host",
        "pub(crate): the fakes the generated paths resolve to in tests",
    ),
];

/// Items of scanned modules that are `pub` for the crate's own code and
/// that the crate does not re-export, each with the reason.
const NOT_EXPORTED: [(&str, &str); 3] = [
    ("views.rs", "pub fn update_export<G, V>("),
    (
        "views.rs",
        "pub fn describe<G: GadgetViews>() -> Vec<wit::ViewInfo> {",
    ),
    (
        "views.rs",
        "pub fn open_export<G, V>(id: u64, request: wit::OpenRequest) -> Result<wit::ViewUpdate, String>",
    ),
];

/// The names of the modules `source` declares, `pub` or not, that
/// `#[cfg(test)]` does not mark.
fn declared_modules(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut test_only = false;
    for line in source.lines() {
        let line = line.trim();
        if line == "#[cfg(test)]" {
            test_only = true;
            continue;
        }
        let name = line
            .strip_prefix("pub(crate) mod ")
            .or_else(|| line.strip_prefix("pub mod "))
            .or_else(|| line.strip_prefix("mod "));
        if let Some(name) = name {
            if !test_only {
                let name = name.trim_end_matches([';', '{', ' ']);
                found.push(name.to_owned());
            }
            test_only = false;
        } else if !line.starts_with('#') && !line.is_empty() {
            test_only = false;
        }
    }
    found
}

#[test]
fn the_list_of_sources_covers_every_module_the_crate_declares() {
    let covered = |name: &str, list: &[(&str, &str)]| {
        list.iter().any(|(file, _)| {
            *file == format!("{name}.rs")
                || *file == format!("{name}/mod.rs")
                || *file == format!("testing/{name}.rs")
                || *file == format!("testing/{name}/mod.rs")
        })
    };
    let excluded = |name: &str| NOT_SCANNED.iter().any(|(skipped, _)| *skipped == name);
    for (parent, source) in [
        ("lib.rs", include_str!("lib.rs")),
        ("testing/mod.rs", include_str!("testing/mod.rs")),
    ] {
        for name in declared_modules(source) {
            let scanned = covered(&name, &SOURCES) || covered(&name, &TESTING_SOURCES);
            assert!(
                scanned || excluded(&name),
                "`{parent}` declares the module `{name}`, which the guard neither scans nor excludes"
            );
        }
    }
}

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
