// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a gadget author sees of this crate. The `ui` module is the one
//! they import: builders and the small types the builders take. The host
//! and the SDK's test harness read trees through `model`, which promises
//! nothing, so a gadget that names a node struct or a validator cannot
//! come to depend on them.

/// The text of `pub mod <name> { ... }` in `lib.rs`.
fn module_text(name: &str) -> String {
    let source = include_str!("lib.rs");
    let start = source
        .find(&format!("pub mod {name} {{"))
        .unwrap_or_else(|| panic!("lib.rs has no `pub mod {name}`"));
    let body = &source[start..];
    let end = body.find("\n}\n").expect("the module ends");
    body[..end].to_owned()
}

/// The names a `pub use` of the module brings in, one per word that starts
/// with a letter and stands in a `pub use` statement.
fn exported_names(module: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_use = false;
    for line in module.lines() {
        let line = line.trim();
        if line.starts_with("pub use ") {
            in_use = true;
        }
        if in_use {
            let list = line.rsplit("::").next().unwrap_or(line);
            names.extend(
                list.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .filter(|word| word.starts_with(|c: char| c.is_alphabetic()))
                    .filter(|word| *word != "pub" && *word != "use" && *word != "crate")
                    .map(str::to_owned),
            );
        }
        if line.ends_with(';') {
            in_use = false;
        }
    }
    names
}

/// What only the host and the SDK's harness read: the validators, the
/// encoders, the reports, the validated tree and the node structs. `Node`
/// stays with the builders: a view names it as its return type.
const MODEL_ONLY: &[&str] = &[
    "validate_content",
    "validate_inline",
    "validate_results",
    "validate_view",
    "encode_catalog",
    "encode_results",
    "EncodedResults",
    "DroppedRow",
    "EncodeError",
    "Caps",
    "Checked",
    "Diagnostic",
    "DiagnosticKind",
    "Refusal",
    "RefusalKind",
    "ImageSource",
    "ValidAccessory",
    "ValidInline",
    "ValidInlineParts",
    "ValidItem",
    "ValidItemParts",
    "ValidKind",
    "ValidNode",
    "ValidResults",
    "Above",
    "Filter",
    "SectionRun",
    "ValidCollection",
    "ValidDetail",
    "ValidEmpty",
    "ValidPane",
    "ValidSlot",
    "ValidSplit",
    "ValidView",
    "dump",
    "BadgeNode",
    "CodeNode",
    "CollectionNode",
    "DetailNode",
    "EmptyNode",
    "FactsNode",
    "GroupNode",
    "IconNode",
    "ImageNode",
    "MarkdownNode",
    "ProgressNode",
    "ScrollNode",
    "SplitNode",
    "StackNode",
    "StatusNode",
    "TextNode",
    "TimeNode",
    "Kind",
    "Content",
];

#[test]
fn the_author_facing_ui_module_exports_builders_only() {
    let ui = exported_names(&module_text("ui"));
    assert!(ui.contains(&"vstack".to_owned()), "{ui:?}");
    let leaked: Vec<&&str> = MODEL_ONLY
        .iter()
        .filter(|name| ui.iter().any(|exported| exported == **name))
        .collect();
    assert!(leaked.is_empty(), "`ui` exports {leaked:?}");
}

#[test]
fn the_model_module_exports_what_the_ui_module_does_not() {
    let model = exported_names(&module_text("model"));
    let missing: Vec<&&str> = MODEL_ONLY
        .iter()
        .filter(|name| !model.iter().any(|exported| exported == **name))
        .collect();
    assert!(missing.is_empty(), "`model` lacks {missing:?}");
}
