// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading Rust source with syn: parsing, macro bodies and `cfg` conditions.

use crate::workspace::*;
use proc_macro2::{Delimiter, Span, TokenStream, TokenTree};
use std::path::Path;
use syn::punctuated::Punctuated;
use syn::visit::Visit;
use syn::{Attribute, Block, Expr, ExprLit, Lit, Macro, Meta, Stmt, Token};

/// The 1-based line a span starts on.
pub(crate) fn line_of(span: Span) -> usize {
    span.start().line
}

/// Parses `text` as a Rust file. `what` names the file in the panic.
pub(crate) fn parse_source(text: &str, what: &str) -> syn::File {
    syn::parse_file(text)
        .unwrap_or_else(|error| panic!("{what} is not Rust syn can parse: {error}"))
}

/// Parses the Rust file at `path`.
pub(crate) fn parse_rust_file(path: &Path) -> syn::File {
    parse_source(&read(path), &path.display().to_string())
}

/// Parses the Rust file at `path` if its text holds one of `needles`.
///
/// Parsing is what a rule over the whole workspace spends its time on. A
/// rule whose every offence is an identifier or a literal that spells a
/// needle as written skips the parse of every file without one, which is
/// nearly all of them, and still decides on the tree for the rest. A rule
/// that has to see a name put together by `concat!` or written with
/// escapes cannot use it.
pub(crate) fn parse_rust_file_mentioning(path: &Path, needles: &[&str]) -> Option<syn::File> {
    let text = read(path);
    needles
        .iter()
        .any(|needle| text.contains(needle))
        .then(|| parse_source(&text, &path.display().to_string()))
}

/// Parses a snippet of a planted test.
pub(crate) fn snippet(text: &str) -> syn::File {
    parse_source(text, "the planted snippet")
}

/// One token of a macro's body, groups opened and closed in place so a
/// rule can look for a short run of tokens without a tree.
#[derive(Debug)]
pub(crate) enum Tok {
    Ident(String, usize),
    Punct(char),
    Literal(String, usize),
    Open(Delimiter),
    Close(Delimiter),
}

pub(crate) fn flatten(tokens: TokenStream, out: &mut Vec<Tok>) {
    for tree in tokens {
        match tree {
            TokenTree::Ident(ident) => {
                out.push(Tok::Ident(ident.to_string(), line_of(ident.span())));
            }
            TokenTree::Punct(punct) => out.push(Tok::Punct(punct.as_char())),
            TokenTree::Literal(literal) => {
                out.push(Tok::Literal(literal.to_string(), line_of(literal.span())));
            }
            TokenTree::Group(group) => {
                out.push(Tok::Open(group.delimiter()));
                flatten(group.stream(), out);
                out.push(Tok::Close(group.delimiter()));
            }
        }
    }
}

/// What a macro invocation's tokens read as. A macro's body is a token
/// stream to syn. The common macros (`format!`, `assert!`, `vec![a, b]`,
/// `thread_local!`) take expressions or statements, which the rules then
/// walk like any other code. A body that is neither (a `matches!` pattern
/// with a guard, a `msg_send!` selector, a `macro_rules!` definition)
/// stays tokens, and a rule matches the few names it looks for there.
pub(crate) enum MacroBody {
    Exprs(Vec<Expr>),
    Statements(Vec<Stmt>),
    Tokens(Vec<Tok>),
}

pub(crate) fn macro_body(mac: &Macro) -> MacroBody {
    if let Ok(args) = mac.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated) {
        return MacroBody::Exprs(args.into_iter().collect());
    }
    if let Ok(statements) = mac.parse_body_with(Block::parse_within) {
        return MacroBody::Statements(statements);
    }
    let mut tokens = Vec::new();
    flatten(mac.tokens.clone(), &mut tokens);
    MacroBody::Tokens(tokens)
}

/// Walks what a macro invocation holds with `visitor`: its expressions or
/// statements through the visitor's own methods, a body that parses as
/// neither through `scan_tokens`.
pub(crate) fn visit_macro_body<V>(
    visitor: &mut V,
    mac: &Macro,
    scan_tokens: impl FnOnce(&mut V, &[Tok]),
) where
    V: for<'ast> Visit<'ast>,
{
    match macro_body(mac) {
        MacroBody::Exprs(exprs) => exprs.iter().for_each(|expr| visitor.visit_expr(expr)),
        MacroBody::Statements(statements) => {
            statements.iter().for_each(|stmt| visitor.visit_stmt(stmt));
        }
        MacroBody::Tokens(tokens) => scan_tokens(visitor, &tokens),
    }
}

/// The condition of a `cfg` attribute, as far as the rules need it. syn
/// does not evaluate `cfg`, so a rule asks what the condition says
/// about `test` and the features, never whether it holds in a build.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Cfg {
    Test,
    Feature(String),
    All(Vec<Cfg>),
    Any(Vec<Cfg>),
    Not(Box<Cfg>),
    Other,
}

pub(crate) fn cfg_of(meta: &Meta) -> Cfg {
    match meta {
        Meta::Path(path) if path.is_ident("test") => Cfg::Test,
        Meta::NameValue(pair) if pair.path.is_ident("feature") => match &pair.value {
            Expr::Lit(ExprLit {
                lit: Lit::Str(name),
                ..
            }) => Cfg::Feature(name.value()),
            _ => Cfg::Other,
        },
        Meta::List(list) => {
            let operands = list
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .map(|operands| operands.iter().map(cfg_of).collect::<Vec<_>>())
                .unwrap_or_default();
            if list.path.is_ident("all") {
                Cfg::All(operands)
            } else if list.path.is_ident("any") {
                Cfg::Any(operands)
            } else if list.path.is_ident("not") && operands.len() == 1 {
                Cfg::Not(Box::new(operands.into_iter().next().expect("one operand")))
            } else {
                Cfg::Other
            }
        }
        _ => Cfg::Other,
    }
}

/// The condition of `attr` when it is a `#[cfg(..)]`.
pub(crate) fn attr_cfg(attr: &Attribute) -> Option<Cfg> {
    if !attr.path().is_ident("cfg") {
        return None;
    }
    attr.parse_args::<Meta>().ok().map(|meta| cfg_of(&meta))
}

/// Whether the item behind the condition builds on a test build only:
/// `test`, `all(test, ..)`, or `any(test, ..)` whose other operands are
/// test features such as `feature = "test-support"`. An `any` with
/// another operand, `target_os = "macos"` for one, builds in production
/// too.
pub(crate) fn is_test_only(cfg: &Cfg) -> bool {
    match cfg {
        Cfg::Test => true,
        Cfg::All(operands) => operands.iter().any(is_test_only),
        Cfg::Any(operands) => {
            operands.iter().any(is_test_only)
                && operands.iter().all(|operand| {
                    is_test_only(operand)
                        || matches!(operand, Cfg::Feature(name) if name.contains("test"))
                })
        }
        Cfg::Feature(_) | Cfg::Not(_) | Cfg::Other => false,
    }
}

/// The first attribute of `attrs` that gates its item on a test build.
pub(crate) fn test_cfg_attr(attrs: &[Attribute]) -> Option<&Attribute> {
    attrs
        .iter()
        .find(|attr| attr_cfg(attr).is_some_and(|cfg| is_test_only(&cfg)))
}
