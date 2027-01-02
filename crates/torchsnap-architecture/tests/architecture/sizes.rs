// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Text sizes and corner radii come from the metrics.

use crate::syntax::*;
use crate::workspace::*;
use proc_macro2::Delimiter;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Expr, ExprLit, ExprMethodCall, Lit, Macro, Token};

/// Whether `expr` starts with a number, as the argument of `px(` does for
/// `px(12.)` and `px(12. * scale)`. A constant, a variable or a
/// parenthesised sum does not.
fn starts_with_number(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Int(_) | Lit::Float(_),
            ..
        }) => true,
        Expr::Binary(binary) => starts_with_number(&binary.left),
        Expr::Cast(cast) => starts_with_number(&cast.expr),
        Expr::MethodCall(call) => starts_with_number(&call.receiver),
        _ => false,
    }
}

/// Counts the calls of the `methods` (`text_size` or `rounded`) whose one
/// argument is `px(<number>)`. The calls of a macro body
/// that reads as expressions count too, a body that does not by its tokens.
struct RawSizes {
    methods: &'static [&'static str],
    count: usize,
}

impl RawSizes {
    fn is_sized_by_a_raw_px(args: &Punctuated<Expr, Token![,]>) -> bool {
        let Some(Expr::Call(px)) = args.first().filter(|_| args.len() == 1) else {
            return false;
        };
        matches!(&*px.func, Expr::Path(path) if path.path.is_ident("px"))
            && px.args.len() == 1
            && px.args.first().is_some_and(starts_with_number)
    }

    fn scan_tokens(&mut self, tokens: &[Tok]) {
        for window in tokens.windows(5) {
            if let [
                Tok::Ident(method, _),
                Tok::Open(Delimiter::Parenthesis),
                Tok::Ident(px, _),
                Tok::Open(Delimiter::Parenthesis),
                Tok::Literal(literal, _),
            ] = window
                && self.methods.contains(&method.as_str())
                && px == "px"
                && literal.starts_with(|c: char| c.is_ascii_digit())
            {
                self.count += 1;
            }
        }
    }
}

impl<'ast> Visit<'ast> for RawSizes {
    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        if self.methods.contains(&call.method.to_string().as_str())
            && Self::is_sized_by_a_raw_px(&call.args)
        {
            self.count += 1;
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

fn raw_size_sites(file: &syn::File, methods: &'static [&'static str]) -> usize {
    let mut sizes = RawSizes { methods, count: 0 };
    sizes.visit_file(file);
    sizes.count
}

/// The raw sites of `methods` below each of `dirs` under `src`, with the
/// files that hold them.
fn raw_sites_below(
    src: &std::path::Path,
    dirs: &[&str],
    methods: &'static [&'static str],
) -> (usize, Vec<String>) {
    let mut total = 0;
    let mut sites = Vec::new();
    for dir in dirs {
        for file in rust_files(&src.join(dir)) {
            if is_test_file_name(&file) {
                continue;
            }
            let count = raw_size_sites(&parse_rust_file(&file), methods);
            if count > 0 {
                sites.push(format!("{}: {count}", file.display()));
            }
            total += count;
        }
    }
    (total, sites)
}

const TEXT_SIZE: &[&str] = &["text_size"];
const ROUNDED: &[&str] = &["rounded"];

#[test]
fn corner_radii_in_the_ui_components_windows_and_shared_name_a_step() {
    let ui = crate_dir("torchsnap-ui").join("src");
    let (in_ui, mut sites) = raw_sites_below(&ui, &["."], ROUNDED);
    let app = crate_dir("torchsnap-app").join("src");
    let (in_app, in_app_sites) =
        raw_sites_below(&app, &["windows", "components", "shared"], ROUNDED);
    sites.extend(in_app_sites);
    assert!(
        in_ui + in_app == 0,
        "{} raw corner radii. Name a step of `Metrics`, such as `metrics.radius_md`: {sites:#?}",
        in_ui + in_app
    );
}

#[test]
fn text_in_windows_and_shared_is_on_the_type_scale() {
    let app = crate_dir("torchsnap-app").join("src");
    let (total, sites) = raw_sites_below(&app, &["windows", "components", "shared"], TEXT_SIZE);
    assert!(
        total == 0,
        "{total} raw text sizes in windows and shared. Use `Label` or `text_scale` with a `TextSize`: {sites:#?}"
    );
}

#[test]
fn text_in_the_ui_components_is_on_the_type_scale() {
    let ui = crate_dir("torchsnap-ui").join("src");
    let (total, sites) = raw_sites_below(&ui, &["."], TEXT_SIZE);
    assert!(
        total == 0,
        "{total} raw text sizes in the ui components. Use `Label` or `text_scale` with a `TextSize`: {sites:#?}"
    );
}

// =========================================================
// Constants that state a size
// =========================================================

/// What a constant's name ends in when it states a corner radius or a text
/// size, as `CORNER_RADIUS` or `TITLE_TEXT_SIZE`, or is that word. The
/// height of a component is a constant of that component.
const SIZE_NAMES: &[&str] = &["RADIUS", "TEXT_SIZE"];

fn names_a_size(name: &str) -> bool {
    SIZE_NAMES.iter().any(|word| {
        name == *word
            || name
                .strip_suffix(word)
                .is_some_and(|rest| rest.ends_with('_'))
    })
}

/// Whether an expression holds a number literal anywhere, as `20.0` and
/// `16.0 + 28.0 + 16.0` do and `EntrySize::Single.height()` does not.
struct HasNumber(bool);

impl<'ast> Visit<'ast> for HasNumber {
    fn visit_lit(&mut self, lit: &'ast Lit) {
        if matches!(lit, Lit::Int(_) | Lit::Float(_)) {
            self.0 = true;
        }
    }
}

/// The names of the constants of a file that state a size with a number.
#[derive(Default)]
struct SizeConstants {
    names: Vec<String>,
}

impl SizeConstants {
    fn check(&mut self, name: &syn::Ident, value: &Expr) {
        let name = name.to_string();
        let mut number = HasNumber(false);
        number.visit_expr(value);
        if number.0 && names_a_size(&name) {
            self.names.push(name);
        }
    }
}

impl<'ast> Visit<'ast> for SizeConstants {
    fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
        self.check(&item.ident, &item.expr);
        visit::visit_item_const(self, item);
    }

    fn visit_impl_item_const(&mut self, item: &'ast syn::ImplItemConst) {
        self.check(&item.ident, &item.expr);
        visit::visit_impl_item_const(self, item);
    }
}

fn size_constants(file: &syn::File) -> Vec<String> {
    let mut constants = SizeConstants::default();
    constants.visit_file(file);
    constants.names
}

/// The constants that keep a number for a radius or a text size, by the
/// file below `crates/` and the name, each with why it is not a step of
/// `Metrics`.
const ALLOWED_SIZE_CONSTANTS: &[(&str, &str, &str)] = &[(
    "torchsnap-ui/src/layout/window_chrome/mod.rs",
    "CORNER_RADIUS",
    "the corner radius of a macOS window, measured from a screenshot, which no step of the metrics states",
)];

#[test]
fn a_radius_or_a_text_size_is_not_a_number_in_a_constant() {
    let mut refused = Vec::new();
    let mut seen = Vec::new();
    for name in ["torchsnap-ui", "torchsnap-app"] {
        let crate_dir = crate_dir(name);
        for file in rust_files(&crate_dir.join("src")) {
            let relative = file
                .strip_prefix(&crate_dir)
                .expect("the file is below its crate")
                .display()
                .to_string();
            let key = format!("{name}/{relative}");
            // The metrics are where the numbers are stated.
            if is_test_file_name(&file) || key == "torchsnap-ui/src/theme/metrics.rs" {
                continue;
            }
            for constant in size_constants(&parse_rust_file(&file)) {
                seen.push((key.clone(), constant.clone()));
                let listed = ALLOWED_SIZE_CONSTANTS
                    .iter()
                    .any(|(path, listed, _)| *path == key && *listed == constant);
                if !listed {
                    refused.push(format!("{key}: {constant}"));
                }
            }
        }
    }
    assert!(
        refused.is_empty(),
        "constants that state a corner radius or a text size with a number. Read a step of `Metrics`, or list the constant with its reason in ALLOWED_SIZE_CONSTANTS: {refused:#?}"
    );
    let stale: Vec<_> = ALLOWED_SIZE_CONSTANTS
        .iter()
        .filter(|(path, name, _)| !seen.iter().any(|(p, n)| p == path && n == name))
        .map(|(path, name, _)| format!("{path}: {name}"))
        .collect();
    assert!(
        stale.is_empty(),
        "listed constants that no longer exist or no longer hold a number, delete them from ALLOWED_SIZE_CONSTANTS: {stale:#?}"
    );
}

mod planted {
    use super::*;

    /// The sites of both methods in `text`, as (text_size, rounded).
    fn sites(text: &str) -> (usize, usize) {
        let file = snippet(text);
        (
            raw_size_sites(&file, TEXT_SIZE),
            raw_size_sites(&file, ROUNDED),
        )
    }

    #[test]
    fn raw_sizes_count_numbers_but_not_names() {
        let text = "fn f() {\n    div().text_size(px(12.)).rounded(px(4.)).text_size(px(SIZE)).rounded(px(r)).text_size(px(13.));\n}";
        assert_eq!(sites(text), (2, 1));
    }

    #[test]
    fn a_raw_size_is_counted_over_line_breaks_and_in_a_macro_body() {
        let split = "fn f() {\n    div()\n        .text_size(\n            px(12.),\n        );\n}";
        assert_eq!(sites(split), (1, 0));
        let in_arguments = "fn f() {\n    let row = vec![div().text_size(px(9.))];\n}";
        assert_eq!(sites(in_arguments), (1, 0));
        let in_tokens = "fn f() {\n    odd! { => div().rounded(px(3.)).text_size(px(10.)) }\n}";
        assert_eq!(sites(in_tokens), (1, 1));
    }

    #[test]
    fn a_size_that_starts_with_a_number_is_raw_and_one_that_does_not_is_not() {
        let raw = "fn f() {\n    div().text_size(px(12. * scale));\n}";
        assert_eq!(sites(raw), (1, 0));
        let named = "fn f() {\n    div().text_size(px(scale * 12.)).rounded(px(-1.));\n}";
        assert_eq!(sites(named), (0, 0));
    }

    #[test]
    fn a_size_taken_from_a_token_is_not_raw() {
        let token = "fn f() {\n    div().text_size(metrics.text_sm.size).text_scale(TextSize::Sm, &metrics);\n}";
        assert_eq!(sites(token), (0, 0));
    }

    #[test]
    fn a_comment_or_a_string_that_names_a_raw_size_is_not_counted() {
        let text =
            "// .text_size(px(12.))\nfn text() -> &'static str {\n    \"rounded(px(3.))\"\n}\n";
        assert_eq!(sites(text), (0, 0));
    }

    /// The constants of `text` that state a size with a number.
    fn size_constants_of(text: &str) -> Vec<String> {
        size_constants(&snippet(text))
    }

    #[test]
    fn a_constant_named_for_a_radius_or_a_text_size_with_a_number_is_refused() {
        let text = "const CORNER_RADIUS: f32 = 6.0;\nconst RADIUS: f32 = 1.0 + 3.0;\nconst TITLE_TEXT_SIZE: f32 = 20.;\nconst TEXT_SIZE: u32 = 12;";
        assert_eq!(
            size_constants_of(text),
            ["CORNER_RADIUS", "RADIUS", "TITLE_TEXT_SIZE", "TEXT_SIZE"]
        );
    }

    #[test]
    fn an_associated_constant_is_refused_too() {
        let text = "struct Row;\nimpl Row {\n    pub const RADIUS: f32 = 4.0;\n}";
        assert_eq!(size_constants_of(text), ["RADIUS"]);
    }

    #[test]
    fn a_constant_without_a_number_or_without_such_a_name_is_not() {
        let named = "const CORNER_RADIUS: f32 = METRICS.radius_md;\nconst INNER: f32 = 2.0 * CORNER_RADIUS;";
        assert!(size_constants_of(named).is_empty());
        let other = "const ROW_HEIGHT: f32 = 20.0;\nconst ICON_SIZE: u32 = 256;\nconst RADIUS_STEPS: usize = 3;\nconst SUBTEXT_SIZE: f32 = 9.0;";
        assert!(size_constants_of(other).is_empty());
    }
}
