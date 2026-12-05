// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Source-wide bans.

use crate::syntax::*;
use crate::workspace::*;
use proc_macro2::Ident;
use std::path::PathBuf;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Field, ItemEnum, ItemStruct, ItemTrait, ItemType, ItemUnion, LitStr, Macro};

/// Finds the definitions of a type named `SelectableText`, as the 1-based
/// line of the name: a struct, enum, union, type alias or trait, at any
/// depth.
#[derive(Default)]
struct SelectableTextDefinitions(Vec<usize>);

impl SelectableTextDefinitions {
    const NAME: &'static str = "SelectableText";

    fn check(&mut self, name: &Ident) {
        if name == Self::NAME {
            self.0.push(line_of(name.span()));
        }
    }
}

impl<'ast> Visit<'ast> for SelectableTextDefinitions {
    fn visit_item_struct(&mut self, item: &'ast ItemStruct) {
        self.check(&item.ident);
        visit::visit_item_struct(self, item);
    }

    fn visit_item_enum(&mut self, item: &'ast ItemEnum) {
        self.check(&item.ident);
        visit::visit_item_enum(self, item);
    }

    fn visit_item_union(&mut self, item: &'ast ItemUnion) {
        self.check(&item.ident);
        visit::visit_item_union(self, item);
    }

    fn visit_item_type(&mut self, item: &'ast ItemType) {
        self.check(&item.ident);
        visit::visit_item_type(self, item);
    }

    fn visit_item_trait(&mut self, item: &'ast ItemTrait) {
        self.check(&item.ident);
        visit::visit_item_trait(self, item);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, |_, _| {});
    }
}

fn selectable_text_definitions(file: &syn::File) -> Vec<usize> {
    let mut definitions = SelectableTextDefinitions::default();
    definitions.visit_file(file);
    definitions.0
}

/// Finds the names of an Objective-C window method that hides a window
/// from the screen without telling GPUI: the identifier `orderOut`, the
/// string that holds it (a selector looked up by name) and the same
/// identifier inside a macro such as `msg_send!`, which clippy cannot see
/// into.
#[derive(Default)]
struct OrderOutNames(Vec<usize>);

impl OrderOutNames {
    const NAME: &'static str = "orderOut";

    fn scan_tokens(&mut self, tokens: &[Tok]) {
        for token in tokens {
            match token {
                Tok::Ident(name, line) if name == Self::NAME => self.0.push(*line),
                Tok::Literal(text, line) if text.contains(Self::NAME) => self.0.push(*line),
                _ => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for OrderOutNames {
    fn visit_ident(&mut self, ident: &'ast Ident) {
        if ident == Self::NAME {
            self.0.push(line_of(ident.span()));
        }
    }

    fn visit_lit_str(&mut self, lit: &'ast LitStr) {
        if lit.value().contains(Self::NAME) {
            self.0.push(line_of(lit.span()));
        }
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

fn order_out_names(file: &syn::File) -> Vec<usize> {
    let mut names = OrderOutNames::default();
    names.visit_file(file);
    names.0
}

/// Finds `#[serde(flatten)]` on a field, as the 1-based line of the attribute.
/// A flattened field makes serde buffer every key it does not know, with
/// its whole value, before it decodes, so the decoder's count of a tree's
/// objects and lists no longer bounds what it allocates, and an error
/// loses its path.
#[derive(Default)]
struct FlattenedFields(Vec<usize>);

impl<'ast> Visit<'ast> for FlattenedFields {
    fn visit_field(&mut self, field: &'ast Field) {
        for attribute in field
            .attrs
            .iter()
            .filter(|attribute| attribute.path().is_ident("serde"))
        {
            let mut flattened = false;
            let parsed = attribute.parse_nested_meta(|meta| {
                flattened |= meta.path.is_ident("flatten");
                if meta.input.peek(syn::Token![=]) {
                    meta.value()?.parse::<syn::Expr>()?;
                }
                Ok(())
            });
            // An attribute serde itself would reject is no flatten here.
            if parsed.is_err() {
                continue;
            }
            if flattened {
                self.0.push(line_of(attribute.span()));
            }
        }
        visit::visit_field(self, field);
    }
}

fn flattened_fields(file: &syn::File) -> Vec<usize> {
    let mut fields = FlattenedFields::default();
    fields.visit_file(file);
    fields.0
}

#[test]
fn the_wire_crates_flatten_no_serde_field() {
    let offenders: Vec<PathBuf> = ["gadgets/gadget-ui/src", "gadgets/ui-kit/src"]
        .into_iter()
        .flat_map(|dir| rust_files(&workspace_root().join(dir)))
        .filter(|file| !flattened_fields(&parse_rust_file(file)).is_empty())
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

fn has_mpl_header(text: &str) -> bool {
    // A shebang line may come first.
    let text = match text.strip_prefix("#!") {
        Some(rest) => rest.split_once('\n').map_or("", |(_, rest)| rest),
        None => text,
    };
    text.starts_with(
        "// This Source Code Form is subject to the terms of the Mozilla Public\n\
         // License, v. 2.0. If a copy of the MPL was not distributed with this\n\
         // file, You can obtain one at https://mozilla.org/MPL/2.0/.",
    )
}

/// Finds the macros that write to a terminal. Output goes through the
/// `log` crate (ADR 0073, D19) so the console and the logger's level
/// rules see it. The macro is named by the last segment of its path, so
/// `std::println!` counts and `my_println!` does not.
///
/// The app's clippy.toml bans the same macros in its own crate, with the
/// exception named by an `#[expect]`. This rule covers `src/` of the
/// other crates as well, where a build script or an example may print and
/// clippy cannot tell the two apart.
#[derive(Default)]
struct TerminalPrints(usize);

impl TerminalPrints {
    const MACROS: [&'static str; 5] = ["eprintln", "println", "eprint", "print", "dbg"];

    fn scan_tokens(&mut self, tokens: &[Tok]) {
        for window in tokens.windows(2) {
            if let [Tok::Ident(name, _), Tok::Punct('!')] = window
                && Self::MACROS.contains(&name.as_str())
            {
                self.0 += 1;
            }
        }
    }
}

impl<'ast> Visit<'ast> for TerminalPrints {
    fn visit_macro(&mut self, mac: &'ast Macro) {
        let prints = mac
            .path
            .segments
            .last()
            .is_some_and(|last| Self::MACROS.contains(&last.ident.to_string().as_str()));
        if prints {
            self.0 += 1;
        }
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

fn prints_to_a_terminal(file: &syn::File) -> bool {
    let mut prints = TerminalPrints::default();
    prints.visit_file(file);
    prints.0 > 0
}

/// The single-instance guard runs before the logger is installed, so
/// its one `report` helper writes to stderr directly.
const PRE_LOGGER_PATHS: &[&str] = &["src/single_instance.rs"];

#[test]
fn no_gpui_crate_orders_a_window_out() {
    let offenders: Vec<PathBuf> = ["torchsnap-platform", "torchsnap-ui", "torchsnap-app"]
        .iter()
        .flat_map(|name| rust_files(&crate_dir(name).join("src")))
        .filter(|file| {
            parse_rust_file_mentioning(file, &[OrderOutNames::NAME])
                .is_some_and(|parsed| !order_out_names(&parsed).is_empty())
        })
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

#[test]
fn no_selectable_text_type_exists() {
    let offenders: Vec<PathBuf> = all_crate_files()
        .into_iter()
        .filter(|file| {
            parse_rust_file_mentioning(file, &[SelectableTextDefinitions::NAME])
                .is_some_and(|parsed| !selectable_text_definitions(&parsed).is_empty())
        })
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

/// Finds the string literal `"Menlo"`. A system font looked up by name
/// makes a reference image depend on the macOS that drew it. The text of
/// the UI is set in embedded fonts.
#[derive(Default)]
struct SystemFontNames(Vec<usize>);

impl SystemFontNames {
    // Put together, or this file would name the font itself.
    const NAME: &'static str = concat!("Men", "lo");

    fn scan_tokens(&mut self, tokens: &[Tok]) {
        for token in tokens {
            if let Tok::Literal(text, line) = token
                && text == &format!("\"{}\"", Self::NAME)
            {
                self.0.push(*line);
            }
        }
    }
}

impl<'ast> Visit<'ast> for SystemFontNames {
    fn visit_lit_str(&mut self, lit: &'ast LitStr) {
        if lit.value() == Self::NAME {
            self.0.push(line_of(lit.span()));
        }
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

fn system_font_names(file: &syn::File) -> Vec<usize> {
    let mut names = SystemFontNames::default();
    names.visit_file(file);
    names.0
}

#[test]
fn no_source_names_a_system_font() {
    let offenders: Vec<PathBuf> = all_crate_files()
        .into_iter()
        .filter(|file| {
            parse_rust_file_mentioning(file, &[SystemFontNames::NAME])
                .is_some_and(|parsed| !system_font_names(&parsed).is_empty())
        })
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

#[test]
fn every_rust_file_starts_with_the_mpl_header() {
    let offenders: Vec<PathBuf> = all_crate_files()
        .into_iter()
        .filter(|file| !has_mpl_header(&read(file)))
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

#[test]
fn no_source_prints_to_a_terminal() {
    let app = crate_dir("torchsnap-app");
    let offenders: Vec<PathBuf> = all_crate_files()
        .into_iter()
        .filter(|file| {
            let in_src = source_crate_dirs()
                .iter()
                .any(|dir| file.starts_with(dir.join("src")));
            let pre_logger = PRE_LOGGER_PATHS.iter().any(|path| *file == app.join(path));
            in_src && !pre_logger
        })
        .filter(|file| {
            parse_rust_file_mentioning(file, &TerminalPrints::MACROS)
                .is_some_and(|parsed| prints_to_a_terminal(&parsed))
        })
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

mod planted {
    use super::*;

    #[test]
    fn a_flattened_serde_field_is_caught_among_other_options_and_a_plain_field_is_not() {
        let found = |text: &str| flattened_fields(&snippet(text));
        assert_eq!(
            found("struct A {\n    #[serde(flatten)]\n    b: B,\n}"),
            [2]
        );
        assert_eq!(
            found("struct A {\n    #[serde(default, flatten)]\n    b: B,\n}"),
            [2]
        );
        assert_eq!(
            found("struct A {\n    #[serde(rename = \"x\", flatten)]\n    b: B,\n}"),
            [2]
        );
        assert!(found("struct A {\n    #[serde(default)]\n    b: B,\n}").is_empty());
        assert!(found("fn f(v: Vec<Vec<u8>>) {\n    v.iter().flatten();\n}").is_empty());
    }

    #[test]
    fn a_selectable_text_type_is_caught_in_every_form_and_a_longer_name_is_not() {
        for definition in [
            "pub struct SelectableText {}",
            "enum SelectableText {}",
            "union SelectableText { a: u8 }",
            "type SelectableText = String;",
            "trait SelectableText {}",
        ] {
            let text = format!("fn work() {{}}\n{definition}\n");
            assert_eq!(
                selectable_text_definitions(&snippet(&text)),
                [2],
                "{definition}"
            );
        }
        let nested = "fn work() {\n    struct SelectableText;\n}\n";
        assert_eq!(selectable_text_definitions(&snippet(nested)), [2]);
        let in_macro = "gen! {\n    struct SelectableText;\n}\n";
        assert_eq!(selectable_text_definitions(&snippet(in_macro)), [2]);
    }

    #[test]
    fn selectable_text_in_a_comment_a_string_or_a_longer_name_is_not_a_definition() {
        let text = "// struct SelectableText;\n\
                    struct SelectableTextRun;\n\
                    fn text() -> &'static str {\n    \"struct SelectableText\"\n}\n";
        assert!(selectable_text_definitions(&snippet(text)).is_empty());
    }

    #[test]
    fn a_quoted_system_font_name_is_caught_and_the_word_in_prose_is_not() {
        let font = |text: &str| system_font_names(&snippet(text));
        assert_eq!(font("fn f() {\n    gpui::font(\"Menlo\");\n}"), [2]);
        assert_eq!(
            font("fn f() {\n    let name = format!(\"{}\", \"Menlo\");\n}"),
            [2]
        );
        assert_eq!(font("odd! { => font(\"Menlo\") }"), [1]);
        assert!(font("// not the system font \"Menlo\"\nfn f() {}").is_empty());
        assert!(font("fn f() {\n    let words = \"Menlo Bold\";\n}").is_empty());
    }

    #[test]
    fn an_order_out_is_caught_as_a_call_a_selector_and_inside_a_macro() {
        let names = |text: &str| order_out_names(&snippet(text));
        assert_eq!(names("fn f() {\n    window.orderOut(None);\n}"), [2]);
        assert_eq!(names("fn f() {\n    let s = \"orderOut:\";\n}"), [2]);
        assert_eq!(
            names("fn f() {\n    msg_send![window, orderOut: nil];\n}"),
            [2]
        );
        assert_eq!(names("fn f() {\n    let s = sel!(orderOut:);\n}"), [2]);
        assert!(names("// window.orderOut(None)\nfn f() {}").is_empty());
        assert!(names("fn f() {\n    window.order_front();\n}").is_empty());
    }

    #[test]
    fn a_source_with_a_header_passes_and_one_without_is_caught() {
        assert!(!has_mpl_header("//! A module without its header.\n"));
        assert!(has_mpl_header(
            "#!/usr/bin/env run-cargo-script\n\
             // This Source Code Form is subject to the terms of the Mozilla Public\n\
             // License, v. 2.0. If a copy of the MPL was not distributed with this\n\
             // file, You can obtain one at https://mozilla.org/MPL/2.0/.\n"
        ));
    }

    #[test]
    fn terminal_prints_are_found_but_comments_and_names_are_not() {
        let prints = |text: &str| prints_to_a_terminal(&snippet(text));
        assert!(prints("fn f() {\n    eprintln!(\"x\");\n}"));
        assert!(prints("fn f() {\n    println!(\"x\")\n}"));
        assert!(prints("fn f() {\n    print!(\"x\");\n}"));
        assert!(prints("fn f() {\n    eprint!(\"x\");\n}"));
        assert!(prints("fn f() {\n    let v = dbg!(x);\n}"));
        assert!(prints("fn f() {\n    std::println!(\"x\");\n}"));
        assert!(prints("fn f() {\n    log::info!(\"{:?}\", dbg!(x));\n}"));
        assert!(prints(
            "macro_rules! shout {\n    () => {\n        println!(\"x\")\n    };\n}"
        ));
        assert!(!prints("// eprintln!(\"x\")\nfn f() {}"));
        assert!(!prints("fn f() {\n    let s = \"println!(x)\";\n}"));
        assert!(!prints("fn f() {\n    log::error!(\"x\");\n}"));
        assert!(!prints("fn f() {\n    my_println!(\"x\");\n}"));
    }
}
