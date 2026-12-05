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

/// How many `text_size(px(<number>))` and `rounded(px(<number>))` sites
/// the app's windows and shared components hold outside their tests,
/// measured on 2026-11-24. Tokens (`Metrics`) are the way to size text
/// and corners; the count may only go down. Sizes named by a constant do
/// not count.
const RAW_SIZE_CEILING: usize = 60;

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

/// Counts the `text_size` and `rounded` calls whose one argument is
/// `px(<number>)`. The calls of a macro body that reads as expressions
/// count too, a body that does not by its tokens.
#[derive(Default)]
struct RawSizes(usize);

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
                && (method == "text_size" || method == "rounded")
                && px == "px"
                && literal.starts_with(|c: char| c.is_ascii_digit())
            {
                self.0 += 1;
            }
        }
    }
}

impl<'ast> Visit<'ast> for RawSizes {
    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        if (call.method == "text_size" || call.method == "rounded")
            && Self::is_sized_by_a_raw_px(&call.args)
        {
            self.0 += 1;
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

fn raw_size_sites(file: &syn::File) -> usize {
    let mut sizes = RawSizes::default();
    sizes.visit_file(file);
    sizes.0
}

#[test]
fn raw_pixel_sizes_in_windows_and_shared_do_not_grow() {
    let app = crate_dir("torchsnap-app").join("src");
    let mut total = 0;
    let mut sites = Vec::new();
    for dir in ["windows", "shared"] {
        for file in rust_files(&app.join(dir)) {
            if is_test_file_name(&file) {
                continue;
            }
            let count = raw_size_sites(&parse_rust_file(&file));
            if count > 0 {
                sites.push(format!("{}: {count}", file.display()));
            }
            total += count;
        }
    }
    assert!(
        total <= RAW_SIZE_CEILING,
        "{total} raw pixel sizes, above the ceiling of {RAW_SIZE_CEILING}: {sites:#?}"
    );
}

mod planted {
    use super::*;

    #[test]
    fn raw_sizes_count_numbers_but_not_names() {
        let text = "fn f() {\n    div().text_size(px(12.)).rounded(px(4.)).text_size(px(SIZE)).rounded(px(r));\n}";
        assert_eq!(raw_size_sites(&snippet(text)), 2);
    }

    #[test]
    fn a_raw_size_is_counted_over_line_breaks_and_in_a_macro_body() {
        let split = "fn f() {\n    div()\n        .text_size(\n            px(12.),\n        );\n}";
        assert_eq!(raw_size_sites(&snippet(split)), 1);
        let in_arguments = "fn f() {\n    let row = vec![div().text_size(px(9.))];\n}";
        assert_eq!(raw_size_sites(&snippet(in_arguments)), 1);
        let in_tokens = "fn f() {\n    odd! { => div().rounded(px(3.)) }\n}";
        assert_eq!(raw_size_sites(&snippet(in_tokens)), 1);
    }

    #[test]
    fn a_size_that_starts_with_a_number_is_raw_and_one_that_does_not_is_not() {
        let raw = "fn f() {\n    div().text_size(px(12. * scale));\n}";
        assert_eq!(raw_size_sites(&snippet(raw)), 1);
        let named = "fn f() {\n    div().text_size(px(scale * 12.)).rounded(px(-1.));\n}";
        assert_eq!(raw_size_sites(&snippet(named)), 0);
    }

    #[test]
    fn a_comment_or_a_string_that_names_a_raw_size_is_not_counted() {
        let text =
            "// .text_size(px(12.))\nfn text() -> &'static str {\n    \"rounded(px(3.))\"\n}\n";
        assert_eq!(raw_size_sites(&snippet(text)), 0);
    }
}
