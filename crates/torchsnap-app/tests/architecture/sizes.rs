// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sizes come from the metrics.

use crate::syntax::*;
use crate::workspace::*;
use proc_macro2::Delimiter;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Expr, ExprLit, ExprMethodCall, Lit, Macro, Token};

/// How many `rounded(px(<number>))` sites the app's windows and shared
/// components hold outside their tests, measured on 2026-11-25. Tokens
/// (`Metrics`) are the way to size corners; the count may only go down.
/// Sizes named by a constant do not count.
const RAW_ROUNDED_CEILING: usize = 6;

/// How many `text_size(px(<number>))` sites `torchsnap-ui` holds outside
/// its tests. Text takes its size from the type scale (`Label`,
/// `StepStyled::text_step`); the rest are icon glyph sizes and components
/// still to be merged. The count may only go down. The app's windows hold
/// none, which `text_in_windows_and_shared_is_on_the_type_scale` checks.
const RAW_TEXT_SIZE_CEILING_UI: usize = 4;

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

/// Counts the calls of one method (`text_size` or `rounded`) whose one
/// argument is `px(<number>)`. The calls of a macro body that reads as
/// expressions count too, a body that does not by its tokens.
struct RawSizes {
    method: &'static str,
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
                && method == self.method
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
        if call.method == self.method && Self::is_sized_by_a_raw_px(&call.args) {
            self.count += 1;
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

fn raw_size_sites(file: &syn::File, method: &'static str) -> usize {
    let mut sizes = RawSizes { method, count: 0 };
    sizes.visit_file(file);
    sizes.count
}

/// The raw sites of `method` below each of `dirs` under `src`, with the
/// files that hold them.
fn raw_sites_below(
    src: &std::path::Path,
    dirs: &[&str],
    method: &'static str,
) -> (usize, Vec<String>) {
    let mut total = 0;
    let mut sites = Vec::new();
    for dir in dirs {
        for file in rust_files(&src.join(dir)) {
            if is_test_file_name(&file) {
                continue;
            }
            let count = raw_size_sites(&parse_rust_file(&file), method);
            if count > 0 {
                sites.push(format!("{}: {count}", file.display()));
            }
            total += count;
        }
    }
    (total, sites)
}

#[test]
fn raw_corner_radii_in_windows_and_shared_do_not_grow() {
    let app = crate_dir("torchsnap-app").join("src");
    let (total, sites) = raw_sites_below(&app, &["windows", "shared"], "rounded");
    assert!(
        total <= RAW_ROUNDED_CEILING,
        "{total} raw corner radii, above the ceiling of {RAW_ROUNDED_CEILING}: {sites:#?}"
    );
}

#[test]
fn text_in_windows_and_shared_is_on_the_type_scale() {
    let app = crate_dir("torchsnap-app").join("src");
    let (total, sites) = raw_sites_below(&app, &["windows", "shared"], "text_size");
    assert!(
        total == 0,
        "{total} raw text sizes in windows and shared. Use `Label` or `text_step` with a `TextStep`: {sites:#?}"
    );
}

#[test]
fn text_in_the_ui_components_is_on_the_type_scale() {
    let ui = crate_dir("torchsnap-ui").join("src");
    let (total, sites) = raw_sites_below(&ui, &["."], "text_size");
    assert!(
        total <= RAW_TEXT_SIZE_CEILING_UI,
        "{total} raw text sizes, above the ceiling of {RAW_TEXT_SIZE_CEILING_UI}. Use `Label` or `text_step` with a `TextStep`: {sites:#?}"
    );
}

mod planted {
    use super::*;

    /// The sites of both methods in `text`, as (text_size, rounded).
    fn sites(text: &str) -> (usize, usize) {
        let file = snippet(text);
        (
            raw_size_sites(&file, "text_size"),
            raw_size_sites(&file, "rounded"),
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
        let token = "fn f() {\n    div().text_size(metrics.text_xs.size).text_step(TextStep::Xs, &metrics);\n}";
        assert_eq!(sites(token), (0, 0));
    }

    #[test]
    fn a_comment_or_a_string_that_names_a_raw_size_is_not_counted() {
        let text =
            "// .text_size(px(12.))\nfn text() -> &'static str {\n    \"rounded(px(3.))\"\n}\n";
        assert_eq!(sites(text), (0, 0));
    }
}
