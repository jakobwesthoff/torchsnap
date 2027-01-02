// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The public API of the SDK shows no generated type.
//!
//! The modules of the SDK own the types they show. A gadget that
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
const RAW_PATHS: [&str; 8] = [
    "wit::",
    "bindings",
    "torchsnap::",
    "imports::",
    "exports::",
    "wit_",
    "_import::",
    "host::",
];

/// Identifiers that name the generated bindings in a `use`: an import
/// that has one of them in its path binds raw names. `host` is the module
/// of the fakes the generated paths resolve to under the `testing` feature.
const RAW_WORDS: [&str; 6] = ["torchsnap", "bindings", "imports", "exports", "wit", "host"];

/// The names `lib.rs` gives the generated bindings and their traits with
/// `use ... as <name>;`, such as `wit_tree`, `catalog_import` and
/// `QueryGuest`. Every import of one of them binds raw names, so the list
/// follows `lib.rs` and no alias slips through for want of a raw word.
fn lib_aliases() -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for line in include_str!("lib.rs").lines() {
        let line = line.trim();
        let Some(statement) = line.strip_prefix("pub use ").or(line.strip_prefix("use ")) else {
            continue;
        };
        let Some((path, alias)) = statement.trim_end_matches(';').rsplit_once(" as ") else {
            continue;
        };
        if words(path)
            .iter()
            .any(|word| RAW_WORDS.contains(&word.as_str()))
        {
            found.insert(alias.trim().to_owned());
        }
    }
    found
}

/// The identifiers whose appearance in an import or a signature means a
/// generated type: the fixed words and the aliases of `lib.rs`.
fn raw_words() -> BTreeSet<String> {
    let mut found = lib_aliases();
    found.extend(RAW_WORDS.iter().map(|word| (*word).to_owned()));
    found
}

/// `line` without a leading `pub`, `pub(crate)` or `pub(super)`, and the
/// same line when it has none.
fn without_visibility(line: &str) -> &str {
    let Some(rest) = line.strip_prefix("pub") else {
        return line;
    };
    let rest = match rest.strip_prefix('(') {
        Some(restricted) => restricted.split_once(')').map_or(rest, |(_, after)| after),
        None => rest,
    };
    rest.trim_start()
}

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

/// Whether `statement` holds `path` as a path of its own: not as the end
/// of a longer identifier, so `torchsnap_gadget_ui_host::X` does not hold
/// `host::`.
fn names_path(statement: &str, path: &str) -> bool {
    statement.match_indices(path).any(|(at, _)| {
        statement[..at]
            .chars()
            .next_back()
            .is_none_or(|before| !(before.is_alphanumeric() || before == '_'))
    })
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
    let raw = raw_words();
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let line = without_visibility(line.trim());
        if !line.starts_with("use ") {
            continue;
        }
        let mut statement = line.to_owned();
        while !statement.ends_with(';') {
            let Some(next) = lines.next() else { break };
            statement.push(' ');
            statement.push_str(next.trim());
        }
        if !words(&statement).iter().any(|word| raw.contains(word)) {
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

/// How the item after a `#[cfg(test)]` attribute ends, as the indentation
/// of its closing line: `None` when the first line ends the item with a
/// `;` (`mod x;`, a one-line `use`), else the indentation of the line that
/// closes it, `}`, `};` or `);`. rustfmt closes a long `use` and a
/// `static` with a struct literal with `};`.
fn test_item_end(first: &str, raw: &str) -> Option<String> {
    if first.trim().ends_with(';') {
        return None;
    }
    Some(raw[..raw.len() - raw.trim_start().len()].to_owned())
}

/// Whether `raw` closes the block that opened at `indent`.
fn closes_block(raw: &str, indent: &str) -> bool {
    raw.strip_prefix(indent)
        .is_some_and(|rest| matches!(rest, "}" | "};" | ");"))
}

/// `variant` without the text `wit_error!` takes as its `Display`: what
/// the error says is no type, and may use any word.
fn without_display_text(variant: &str) -> &str {
    variant
        .split_once(" => \"")
        .map_or(variant, |(declaration, _)| declaration)
}

/// The public items of `source` that show a generated type, each as the
/// text up to its body. What a `#[cfg(test)]` marks is left out, and so is
/// an item marked `#[doc(hidden)]`.
pub(crate) fn exposed(source: &str) -> Vec<String> {
    let imported = imported_raw_names(source);
    let aliases = lib_aliases();
    let raw_in = |statement: &str| {
        let names = words(statement);
        RAW_PATHS.iter().any(|path| names_path(statement, path))
            || imported.iter().any(|name| names.contains(name))
            || aliases.iter().any(|alias| names.contains(alias))
    };
    let mut found = Vec::new();
    let mut hidden = false;
    let mut after_cfg_test = false;
    // The indentation of the closing line of the block being skipped.
    let mut skip_until: Option<String> = None;
    // The closing line of the body of a public enum or trait, whose
    // variants and method signatures are public.
    let mut open_body: Option<(String, bool)> = None;
    let mut lines = source.lines();
    while let Some(raw) = lines.next() {
        let line = raw.trim();
        if let Some(indent) = &skip_until {
            if closes_block(raw, indent) {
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
            if raw_in(without_display_text(&statement)) && !hidden {
                found.push(statement.clone());
            }
            // The body of a method with a default is not a signature.
            if *is_trait && statement.ends_with('{') {
                skip_until = Some(first_indent);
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
            skip_until = Some(indent.to_owned());
            hidden = false;
            continue;
        }
        // An associated type is as public as the type it belongs to: a
        // `Deref` target or an iterator item shows up in the signatures of
        // its users.
        let associated = line.starts_with("type ");
        if public || associated {
            let mut statement = line.to_owned();
            // An item ends at its `;`, at the `{` of its body or with an
            // empty body, a field at its `,`.
            let is_field = public
                && ![
                    "use ", "fn ", "async ", "type ", "const ", "static ", "struct ", "enum ",
                    "trait ", "unsafe ",
                ]
                .iter()
                .any(|keyword| line["pub ".len()..].starts_with(keyword));
            while !statement.ends_with(';')
                && !statement.ends_with('{')
                && !statement.ends_with("{}")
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
fn the_display_text_of_a_mirror_case_is_no_type_but_its_fields_are() {
    let imports = "use crate::torchsnap::host::command as wit;\nuse crate::imports::command;\n";
    let text = format!("{imports}pub enum E {{\n    Timeout => \"the command timed out\",\n}}\n");
    assert_eq!(exposed(&text), Vec::<String>::new());
    let field = format!("{imports}pub enum E {{\n    Failed(why: wit::X) => \"it failed\",\n}}\n");
    assert_eq!(exposed(&field).len(), 1);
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
fn an_item_with_an_empty_body_ends_on_its_own_line() {
    let imports = "use crate::torchsnap::host::http::HttpError;\n";
    let private = format!("{imports}pub trait Marker {{}}\nfn f() -> HttpError {{\n}}\n");
    assert_eq!(exposed(&private), Vec::<String>::new());
    let public = format!("{imports}pub struct Empty {{}}\npub fn f() -> HttpError {{\n}}\n");
    assert_eq!(exposed(&public), ["pub fn f() -> HttpError {"]);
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
const SOURCES: [(&str, &str); 37] = [
    ("app_commands.rs", include_str!("app_commands.rs")),
    ("assets.rs", include_str!("assets.rs")),
    ("blobs.rs", include_str!("blobs.rs")),
    ("cache.rs", include_str!("cache.rs")),
    ("catalog.rs", include_str!("catalog.rs")),
    ("clipboard.rs", include_str!("clipboard.rs")),
    ("clipboard_watch.rs", include_str!("clipboard_watch.rs")),
    ("command.rs", include_str!("command.rs")),
    ("dark_mode.rs", include_str!("dark_mode.rs")),
    ("data.rs", include_str!("data.rs")),
    ("effects.rs", include_str!("effects.rs")),
    ("executor.rs", include_str!("executor.rs")),
    ("filesystem.rs", include_str!("filesystem.rs")),
    ("frecency.rs", include_str!("frecency.rs")),
    ("gadget.rs", include_str!("gadget.rs")),
    ("http.rs", include_str!("http.rs")),
    ("images.rs", include_str!("images.rs")),
    ("jobs/card.rs", include_str!("jobs/card.rs")),
    ("jobs/driver.rs", include_str!("jobs/driver.rs")),
    ("jobs/mod.rs", include_str!("jobs/mod.rs")),
    ("jobs/store.rs", include_str!("jobs/store.rs")),
    ("launchables.rs", include_str!("launchables.rs")),
    ("logging.rs", include_str!("logging.rs")),
    ("opener.rs", include_str!("opener.rs")),
    ("path_resolver.rs", include_str!("path_resolver.rs")),
    ("platform.rs", include_str!("platform.rs")),
    ("query.rs", include_str!("query.rs")),
    ("runtime/mod.rs", include_str!("runtime/mod.rs")),
    ("settings.rs", include_str!("settings.rs")),
    ("settings_page.rs", include_str!("settings_page.rs")),
    ("sql_storage.rs", include_str!("sql_storage.rs")),
    ("system_actions.rs", include_str!("system_actions.rs")),
    ("time.rs", include_str!("time.rs")),
    ("tree.rs", include_str!("tree.rs")),
    ("views.rs", include_str!("views.rs")),
    ("website_metadata.rs", include_str!("website_metadata.rs")),
    ("lib.rs", include_str!("lib.rs")),
];

/// The modules of the `testing` feature that are public.
const TESTING_SOURCES: [(&str, &str); 9] = [
    ("testing/answer.rs", include_str!("testing/answer.rs")),
    ("testing/driver.rs", include_str!("testing/driver.rs")),
    ("testing/fakes.rs", include_str!("testing/fakes.rs")),
    ("testing/jobs.rs", include_str!("testing/jobs.rs")),
    ("testing/manifest.rs", include_str!("testing/manifest.rs")),
    ("testing/mod.rs", include_str!("testing/mod.rs")),
    ("testing/pictures.rs", include_str!("testing/pictures.rs")),
    ("testing/session.rs", include_str!("testing/session.rs")),
    ("testing/state.rs", include_str!("testing/state.rs")),
];

/// Modules a scanned file declares that no gadget sees as such, as the
/// file that declares them and the module name.
const NOT_SCANNED: [(&str, &str); 3] = [
    // Private: it declares the macro that writes the mirrors of the host's
    // errors.
    ("lib.rs", "wit_error"),
    // `#[doc(hidden)]`: the macros call it with the generated types.
    ("lib.rs", "adapter"),
    // `pub(crate)`: the fakes the generated paths resolve to in tests.
    ("testing/mod.rs", "host"),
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

/// The modules `source` declares, `pub` or not, that `#[cfg(test)]` does
/// not mark and that have a file of their own: a module with a body is part
/// of the file it stands in.
fn declared_modules(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut test_only = false;
    for line in source.lines() {
        let line = line.trim();
        if line == "#[cfg(test)]" {
            test_only = true;
            continue;
        }
        let name = without_visibility(line).strip_prefix("mod ");
        if let Some(name) = name {
            if !test_only && name.trim_end().ends_with(';') {
                found.push(name.trim_end_matches([';', ' ']).to_owned());
            }
            test_only = false;
        } else if !line.starts_with('#') && !line.is_empty() {
            test_only = false;
        }
    }
    found
}

/// The modules `source`, the file `parent` under `src`, declares that
/// neither a scanned file nor an exclusion for this parent accounts for. A
/// module `m` of `a.rs` or `a/mod.rs` lives at `a/m.rs` or `a/m/mod.rs`,
/// and of `lib.rs` at `m.rs` or `m/mod.rs`, so a file of the same name
/// under another parent does not stand in for it.
fn unaccounted_modules(
    parent: &str,
    source: &str,
    scanned: &[&str],
    excluded: &[(&str, &str)],
) -> Vec<String> {
    let directory = match parent {
        "lib.rs" => String::new(),
        _ => match parent.strip_suffix("/mod.rs") {
            Some(directory) => format!("{directory}/"),
            None => format!("{}/", parent.trim_end_matches(".rs")),
        },
    };
    declared_modules(source)
        .into_iter()
        .filter(|name| {
            let own = format!("{directory}{name}.rs");
            let nested = format!("{directory}{name}/mod.rs");
            !scanned.iter().any(|file| *file == own || *file == nested)
                && !excluded
                    .iter()
                    .any(|(from, skipped)| *from == parent && skipped == name)
        })
        .collect()
}

/// The `pub use` statements of `source` that no `#[doc(hidden)]` marks,
/// each as one line of text.
fn public_use_statements(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut hidden = false;
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let line = line.trim();
        if line.starts_with("#[doc(hidden)]") {
            hidden = true;
            continue;
        }
        if line.starts_with('#') || line.starts_with("//") || line.is_empty() {
            continue;
        }
        if line.starts_with("pub use ") {
            let mut statement = line.to_owned();
            while !statement.ends_with(';') {
                let Some(next) = lines.next() else { break };
                statement.push(' ');
                statement.push_str(next.trim());
            }
            if !hidden {
                found.push(statement);
            }
        }
        hidden = false;
    }
    found
}

#[test]
fn the_list_of_sources_covers_every_module_the_crate_declares() {
    let scanned: Vec<&str> = SOURCES
        .iter()
        .chain(TESTING_SOURCES.iter())
        .map(|(file, _)| *file)
        .collect();
    for (parent, source) in SOURCES.iter().chain(TESTING_SOURCES.iter()) {
        let missing = unaccounted_modules(parent, source, &scanned, &NOT_SCANNED);
        assert!(
            missing.is_empty(),
            "`{parent}` declares the modules {missing:?}, which the guard neither scans nor excludes"
        );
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

#[test]
fn an_alias_of_the_bindings_binds_raw_names() {
    // Each alias is one `lib.rs` gives the bindings, so none of them has a
    // raw word of its own in the path.
    for (import, name) in [
        ("use crate::wit_tree::Tree;", "Tree"),
        ("use crate::catalog_import::Item;", "Item"),
        ("use crate::ui_host_import::Notify;", "Notify"),
        ("use crate::QueryGuest;", "QueryGuest"),
        ("use super::host::Thing;", "Thing"),
        ("use crate::testing::host::catalog::Item;", "Item"),
    ] {
        let source = format!("{import}\npub fn raw(&self) -> {name} {{\n}}\n");
        assert_eq!(exposed(&source).len(), 1, "{import}");
    }
}

#[test]
fn a_crate_whose_name_ends_in_a_raw_word_is_not_a_generated_path() {
    let source = "pub use torchsnap_gadget_ui_host::{ValidateContent, ValidateView};\n";
    assert!(exposed(source).is_empty());
    let raw = "pub use crate::host::ValidateContent;\n";
    assert_eq!(exposed(raw).len(), 1);
}

#[test]
fn a_public_use_of_a_generated_item_binds_its_name() {
    for import in [
        "pub(crate) use crate::torchsnap::host::http::HttpError as Failure;",
        "#[doc(hidden)]\npub use crate::torchsnap::host::http::HttpError as Failure;",
    ] {
        let source = format!("{import}\npub fn f() -> Failure {{\n}}\n");
        assert_eq!(exposed(&source).len(), 1, "{import}");
    }
    // A public use is a leak itself and binds the name for the next item.
    let both = "pub use crate::torchsnap::host::http::HttpError as Failure;\n\
                pub fn f() -> Failure {\n}\n";
    assert_eq!(exposed(both).len(), 2);
}

#[test]
fn a_test_only_item_that_ends_with_a_semicolon_after_its_block_is_skipped_whole() {
    // rustfmt breaks a long `use` over lines and closes it with `};`; a
    // static with a struct literal closes the same way. Neither may make
    // the guard skip what follows.
    for item in [
        "#[cfg(test)]\nuse crate::{\n    a::B,\n    c::D,\n};\n",
        "#[cfg(test)]\nstatic X: T = T {\n    a: 1,\n};\n",
        "#[cfg(test)]\nfn helper(\n    a: u8,\n) -> u8 {\n    a\n}\n",
    ] {
        let source = format!("{item}pub fn f() -> wit::X {{\n}}\n");
        assert_eq!(exposed(&source).len(), 1, "{item}");
    }
    // What the test-only item holds stays out.
    let inside = "#[cfg(test)]\nuse crate::{\n    a::B,\n};\n";
    assert_eq!(exposed(inside), Vec::<String>::new());
}

#[test]
fn a_module_is_found_by_its_path_under_its_own_parent() {
    let scanned = ["assets.rs", "runtime/mod.rs", "testing/session.rs"];
    let excluded = [("lib.rs", "adapter")];
    // A module the crate declares and the list lacks.
    assert_eq!(
        unaccounted_modules("lib.rs", "pub mod session;\n", &scanned, &excluded),
        vec!["session".to_owned()],
        "testing/session.rs is not the module `session` of lib.rs"
    );
    // A module with a file in the list, one that is excluded under its
    // parent, an inline module and a test-only one.
    let source = "pub mod assets;\n#[doc(hidden)]\npub mod adapter;\npub mod prelude {\n}\n\
                  #[cfg(test)]\nmod tests;\n";
    assert_eq!(
        unaccounted_modules("lib.rs", source, &scanned, &excluded),
        Vec::<String>::new()
    );
    // The exclusion belongs to one parent.
    assert_eq!(
        unaccounted_modules("testing/mod.rs", "mod adapter;\n", &scanned, &excluded),
        vec!["adapter".to_owned()]
    );
    // A module of `runtime/mod.rs` lives under `runtime/`.
    assert_eq!(
        unaccounted_modules("runtime/mod.rs", "mod extra;\n", &scanned, &excluded),
        vec!["extra".to_owned()]
    );
}

#[test]
fn a_public_use_of_a_function_the_crate_does_not_export_is_found() {
    let source = "#[doc(hidden)]\npub use views::{describe, open_export};\n\
                  pub use views::{\n    GadgetViews,\n    update_export,\n};\n\
                  pub use views::{GadgetViews, ViewExt};\n";
    assert_eq!(
        public_use_statements(source),
        vec![
            "pub use views::{ GadgetViews, update_export, };".to_owned(),
            "pub use views::{GadgetViews, ViewExt};".to_owned(),
        ],
        "a use under #[doc(hidden)] is left out"
    );
}

#[test]
fn lib_rs_exports_none_of_the_functions_it_keeps_back() {
    let exported = public_use_statements(include_str!("lib.rs"));
    for (_, text) in NOT_EXPORTED {
        let name = text
            .strip_prefix("pub fn ")
            .and_then(|rest| rest.split(['<', '(']).next())
            .expect("every NOT_EXPORTED text starts with `pub fn <name>`");
        for statement in &exported {
            assert!(
                !words(statement).contains(name),
                "`{name}` is not exported, and `{statement}` does"
            );
        }
    }
}
