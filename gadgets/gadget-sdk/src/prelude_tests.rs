// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

/// The `pub use` and `pub mod` statements of `source` that are not
/// marked `#[doc(hidden)]`, each as one string.
fn public_statements(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut hidden = false;
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let line = line.trim();
        if line.starts_with("#[doc(hidden)]") {
            hidden = true;
            continue;
        }
        if line.starts_with("#[") || line.starts_with("//") || line.is_empty() {
            continue;
        }
        if line.starts_with("pub use ") || line.starts_with("pub mod ") {
            let mut statement = line.to_owned();
            while !statement.ends_with(';') && !statement.ends_with('{') {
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

/// What marks a path into the generated bindings or the module the
/// `testing` feature swaps for them.
const RAW: [&str; 4] = ["imports::", "torchsnap::", "exports::", "wit_"];

/// Neither the crate root nor the prelude names a generated or raw
/// item that is not `#[doc(hidden)]`, so a gadget's imports do not move
/// with the WIT.
#[test]
fn no_public_item_of_the_root_or_the_prelude_is_generated_or_raw() {
    let source = include_str!("lib.rs");
    let end = source
        .find("#[cfg(test)]\nmod prelude_tests")
        .expect("the tests follow");
    let raw: Vec<String> = public_statements(&source[..end])
        .into_iter()
        .filter(|statement| RAW.iter().any(|marker| statement.contains(marker)))
        .collect();
    assert!(raw.is_empty(), "generated or raw public items: {raw:#?}");
}

/// The generated bindings live in a module that is `#[doc(hidden)]`, and
/// the paths the SDK uses to reach them are hidden re-exports of it, so
/// the documentation of the crate shows no generated item.
#[test]
fn the_generated_bindings_are_in_a_hidden_module() {
    let source = include_str!("lib.rs");
    let generate = source
        .find("wit_bindgen::generate!({")
        .expect("the bindings are generated here");
    let module = source[..generate]
        .rfind("#[doc(hidden)]\npub mod bindings {")
        .expect("the invocation is inside a hidden `bindings` module");
    assert!(
        source[module..generate].matches('{').count() == 1,
        "nothing but the module opens before the invocation"
    );
    assert!(source.contains("default_bindings_module: \"::torchsnap_gadget_sdk::bindings\""));
    for hidden in ["pub use bindings::exports;", "pub use bindings::torchsnap;"] {
        let at = source
            .find(hidden)
            .unwrap_or_else(|| panic!("`{hidden}` is there"));
        assert!(
            source[..at].trim_end().ends_with("#[doc(hidden)]"),
            "`{hidden}` is hidden"
        );
    }
}

/// The modules that wrap a host service own the types they show: none
/// re-exports a generated or raw item.
#[test]
fn a_wrapper_module_re_exports_no_generated_or_raw_item() {
    let modules = [
        ("app_commands", include_str!("app_commands.rs")),
        ("assets", include_str!("assets.rs")),
        ("clipboard", include_str!("clipboard.rs")),
        ("filesystem", include_str!("filesystem.rs")),
        ("frecency", include_str!("frecency.rs")),
        ("opener", include_str!("opener.rs")),
        ("path_resolver", include_str!("path_resolver.rs")),
        ("platform", include_str!("platform.rs")),
    ];
    for (name, source) in modules {
        let end = source.find("#[cfg(test)]").unwrap_or(source.len());
        for statement in public_statements(&source[..end]) {
            let raw = RAW.iter().any(|marker| statement.contains(marker))
                || statement.contains("crate::imports");
            assert!(!raw, "`{name}` re-exports `{statement}`");
        }
    }
}
