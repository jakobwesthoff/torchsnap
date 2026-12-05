// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The layout engine sizes everything drawn inside a window (ADR 0132).
//!
//! The rules find the shapes that compute geometry in code, by name and
//! form, in the production source of the app and the ui crate:
//!
//! - G1: `fit_content(..)` on a scroll view. A scroll area takes its
//!   height from its parent's flex, not from a cap passed down.
//! - G2: an identifier that names a `room`. A room is a height handed down
//!   so a child can cap itself, and the child's parent can size it.
//! - G3: a `+` or `-` that has a `*HEIGHT` constant among its operands
//!   outside a `const` or `static`. A height built from other heights
//!   repeats what the layout engine computes.
//! - G4: arithmetic on a non-literal operand inside the argument of a size
//!   or offset call (`h`, `max_w`, `mt`, `top`, ..).
//! - G5: a name that says `measured` or `bounds` inside the argument of
//!   such a call. A measured value written back into layout feeds the
//!   last frame's result into the next one.
//!
//! What stays is on [`ALLOWED`], each entry with its reason. An entry
//! that waits for a fix names the violation of the layout review it
//! waits for (`V1` to `V18`); the fix removes the entry. The list may only
//! shrink: an entry that no longer matches a finding fails the test.

use crate::syntax::*;
use crate::workspace::*;
use proc_macro2::Ident;
use std::path::Path;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    BinOp, Expr, ExprBinary, ExprLit, ExprMethodCall, ExprPath, ExprUnary, ImplItemConst,
    ImplItemFn, ItemConst, ItemFn, ItemImpl, ItemMod, ItemStatic, Lit, Macro, TraitItemConst, UnOp,
};

/// The crates whose sources the rules read.
const SCANNED_CRATES: &[&str] = &["torchsnap-app", "torchsnap-ui"];

/// The calls whose argument is a size or an offset.
const SIZE_METHODS: &[&str] = &[
    "h", "max_h", "min_h", "w", "max_w", "min_w", "size", "mt", "mb", "ml", "mr", "top", "left",
    "bottom", "right",
];

#[derive(Debug, Clone, PartialEq)]
struct Finding {
    rule: &'static str,
    /// The 1-based line, for the message.
    line: usize,
    /// The function the finding stands in, `""` outside one.
    function: String,
    /// The name or call the rule matched.
    detail: String,
}

/// Reads one file for the rules G1 to G5, skipping what builds on a test
/// build only.
#[derive(Default)]
struct Geometry {
    findings: Vec<Finding>,
    functions: Vec<String>,
    in_constant: bool,
    in_height_sum: bool,
}

impl Geometry {
    fn record(&mut self, rule: &'static str, line: usize, detail: &str) {
        self.findings.push(Finding {
            rule,
            line,
            function: self.functions.last().cloned().unwrap_or_default(),
            detail: detail.to_owned(),
        });
    }

    fn scan_tokens(&mut self, tokens: &[Tok]) {
        for token in tokens {
            if let Tok::Ident(name, line) = token
                && names_a_room(name)
            {
                self.record("G2", *line, name);
            }
        }
    }
}

/// Whether `name` has `room` as one of its words: `room`, `view_room`,
/// `with_room`, `CAPPING_ROOM`, `RoomCap`.
fn names_a_room(name: &str) -> bool {
    name.split('_')
        .any(|word| word.eq_ignore_ascii_case("room"))
        || name.contains("Room")
}

fn is_literal(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Int(_) | Lit::Float(_),
            ..
        }) => true,
        Expr::Unary(ExprUnary {
            op: UnOp::Neg(_),
            expr,
            ..
        }) => is_literal(expr),
        Expr::Paren(paren) => is_literal(&paren.expr),
        Expr::Binary(binary) => is_literal(&binary.left) && is_literal(&binary.right),
        _ => false,
    }
}

fn is_arithmetic(op: &BinOp) -> bool {
    matches!(
        op,
        BinOp::Add(_) | BinOp::Sub(_) | BinOp::Mul(_) | BinOp::Div(_) | BinOp::Rem(_)
    )
}

/// What the argument of a size call holds that G4 and G5 look for.
#[derive(Default)]
struct SizeArgument {
    arithmetic_line: Option<usize>,
    written_back: Vec<(usize, String)>,
}

impl<'ast> Visit<'ast> for SizeArgument {
    fn visit_expr_binary(&mut self, binary: &'ast ExprBinary) {
        if is_arithmetic(&binary.op) && !is_literal(&Expr::Binary(binary.clone())) {
            self.arithmetic_line
                .get_or_insert(line_of(binary.op.span()));
        }
        visit::visit_expr_binary(self, binary);
    }

    fn visit_ident(&mut self, ident: &'ast Ident) {
        let name = ident.to_string();
        let lower = name.to_ascii_lowercase();
        if lower.contains("measured") || lower.contains("bounds") {
            self.written_back.push((line_of(ident.span()), name));
        }
    }
}

/// Whether a path in `expr` ends in `HEIGHT`: `ROW_HEIGHT`, `SearchRow::HEIGHT`.
fn holds_a_height_constant(expr: &Expr) -> bool {
    struct Found(bool);
    impl<'ast> Visit<'ast> for Found {
        fn visit_expr_path(&mut self, path: &'ast ExprPath) {
            if path
                .path
                .segments
                .last()
                .is_some_and(|segment| segment.ident.to_string().ends_with("HEIGHT"))
            {
                self.0 = true;
            }
        }
    }
    let mut found = Found(false);
    found.visit_expr(expr);
    found.0
}

impl<'ast> Visit<'ast> for Geometry {
    fn visit_item_mod(&mut self, item: &'ast ItemMod) {
        if test_cfg_attr(&item.attrs).is_none() {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_impl(&mut self, item: &'ast ItemImpl) {
        if test_cfg_attr(&item.attrs).is_none() {
            visit::visit_item_impl(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast ItemFn) {
        if test_cfg_attr(&item.attrs).is_some() {
            return;
        }
        self.functions.push(item.sig.ident.to_string());
        visit::visit_item_fn(self, item);
        self.functions.pop();
    }

    fn visit_impl_item_fn(&mut self, item: &'ast ImplItemFn) {
        if test_cfg_attr(&item.attrs).is_some() {
            return;
        }
        self.functions.push(item.sig.ident.to_string());
        visit::visit_impl_item_fn(self, item);
        self.functions.pop();
    }

    fn visit_item_const(&mut self, item: &'ast ItemConst) {
        let outer = std::mem::replace(&mut self.in_constant, true);
        visit::visit_item_const(self, item);
        self.in_constant = outer;
    }

    fn visit_impl_item_const(&mut self, item: &'ast ImplItemConst) {
        let outer = std::mem::replace(&mut self.in_constant, true);
        visit::visit_impl_item_const(self, item);
        self.in_constant = outer;
    }

    fn visit_trait_item_const(&mut self, item: &'ast TraitItemConst) {
        let outer = std::mem::replace(&mut self.in_constant, true);
        visit::visit_trait_item_const(self, item);
        self.in_constant = outer;
    }

    fn visit_item_static(&mut self, item: &'ast ItemStatic) {
        let outer = std::mem::replace(&mut self.in_constant, true);
        visit::visit_item_static(self, item);
        self.in_constant = outer;
    }

    fn visit_ident(&mut self, ident: &'ast Ident) {
        if names_a_room(&ident.to_string()) {
            self.record("G2", line_of(ident.span()), &ident.to_string());
        }
    }

    fn visit_expr_binary(&mut self, binary: &'ast ExprBinary) {
        let sums = matches!(binary.op, BinOp::Add(_) | BinOp::Sub(_));
        let starts_sum = sums
            && !self.in_constant
            && !self.in_height_sum
            && holds_a_height_constant(&Expr::Binary(binary.clone()));
        if starts_sum {
            self.record("G3", line_of(binary.op.span()), "HEIGHT sum");
            self.in_height_sum = true;
        }
        visit::visit_expr_binary(self, binary);
        if starts_sum {
            self.in_height_sum = false;
        }
    }

    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        let method = call.method.to_string();
        let line = line_of(call.method.span());
        if method == "fit_content" {
            self.record("G1", line, &method);
        }
        if SIZE_METHODS.contains(&method.as_str()) {
            let mut argument = SizeArgument::default();
            call.args.iter().for_each(|arg| argument.visit_expr(arg));
            if argument.arithmetic_line.is_some() {
                self.record("G4", line, &method);
            }
            for (_, name) in argument.written_back {
                self.record("G5", line, &format!("{method}({name})"));
            }
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

fn findings_of(file: &syn::File) -> Vec<Finding> {
    let mut geometry = Geometry::default();
    geometry.visit_file(file);
    geometry.findings
}

/// One thing the rules let stand.
struct Allowed {
    rule: &'static str,
    /// A file below `crates/`, or a directory when it ends in `/`.
    file: &'static str,
    /// The function or name the entry covers; `*` covers the file.
    what: &'static str,
    reason: &'static str,
    /// The violations of the layout review the entry waits for; empty for
    /// an exception that stays.
    waits_for: &'static [&'static str],
}

const ALLOWED: &[Allowed] = &[
    // Waiting for a fix. Each fix of the layout work removes its entries.
    Allowed {
        rule: "G1",
        file: "torchsnap-app/src/windows/launcher/gadget_view/content.rs",
        what: "scroll",
        reason: "a scroll area is capped at the room it is given",
        waits_for: &["V14"],
    },
    Allowed {
        rule: "G2",
        file: "torchsnap-app/src/windows/launcher/gadget_view/content.rs",
        what: "*",
        reason: "the room is handed down to images, code and scroll areas to cap them",
        waits_for: &["V1", "V11", "V12", "V13", "V14", "V15"],
    },
    Allowed {
        rule: "G4",
        file: "torchsnap-app/src/windows/launcher/gadget_view/content.rs",
        what: "image",
        reason: "the image box is capped at the room times 4:3",
        waits_for: &["V11", "V12"],
    },
    Allowed {
        rule: "G4",
        file: "torchsnap-app/src/windows/launcher/gadget_view/content.rs",
        what: "node",
        reason: "the speech image wrapper is capped at the room times 4:3",
        waits_for: &["V11"],
    },
    Allowed {
        rule: "G4",
        file: "torchsnap-app/src/windows/launcher/gadget_view/content.rs",
        what: "code",
        reason: "the code block is capped by the room; its lines times the line height are the windowing extent",
        waits_for: &["V15"],
    },
    Allowed {
        rule: "G2",
        file: "torchsnap-app/src/windows/launcher/gadget_view/detail.rs",
        what: "*",
        reason: "the detail body room is the pane room minus constants",
        waits_for: &["V1"],
    },
    Allowed {
        rule: "G2",
        file: "torchsnap-app/src/windows/launcher/gadget_view/inline.rs",
        what: "render",
        reason: "the inline frame draws with a room",
        waits_for: &["V13"],
    },
    Allowed {
        rule: "G2",
        file: "torchsnap-app/src/windows/launcher/gadget_view/mod.rs",
        what: "*",
        reason: "the view surface passes a room to its parts and caps the above part by it",
        waits_for: &["V4", "V5"],
    },
    Allowed {
        rule: "G4",
        file: "torchsnap-app/src/windows/launcher/gadget_view/mod.rs",
        what: "render",
        reason: "the split's above part is capped at the room minus a row",
        waits_for: &["V4"],
    },
    Allowed {
        rule: "G2",
        file: "torchsnap-app/src/windows/launcher/view.rs",
        what: "*",
        reason: "the view session computes the list room from the view room and the height above",
        waits_for: &["V7", "V8"],
    },
    Allowed {
        rule: "G2",
        file: "torchsnap-app/src/windows/launcher/mod.rs",
        what: "*",
        reason: "the launcher card builds the view room and the page size from constants",
        waits_for: &["V5", "V6", "V9", "V10"],
    },
    Allowed {
        rule: "G3",
        file: "torchsnap-app/src/windows/launcher/mod.rs",
        what: "*",
        reason: "heights of the card and the page are sums of height constants",
        waits_for: &["V9", "V10"],
    },
    Allowed {
        rule: "G4",
        file: "torchsnap-app/src/windows/welcome/preview.rs",
        what: "launcher_preview",
        reason: "the mascot's offset is the mascot size minus its feet depth",
        waits_for: &["V18"],
    },
    Allowed {
        rule: "G4",
        file: "torchsnap-app/src/windows/settings/pages/emblem.rs",
        what: "render",
        reason: "the emblem picture's zoom is a formula; whether it has a layout equivalent is undecided",
        waits_for: &[],
    },
    // Accepted: the list window, the one number the host needs before it renders.
    Allowed {
        rule: "G2",
        file: "torchsnap-app/src/windows/launcher/view_stops.rs",
        what: "*",
        reason: "list windowing: which entries the host asks a gadget for is decided before render, from the list's height",
        waits_for: &[],
    },
    Allowed {
        rule: "G2",
        file: "torchsnap-app/src/windows/launcher/actions.rs",
        what: "page_selection",
        reason: "list windowing: a page of rows moves the selection",
        waits_for: &[],
    },
    // Accepted: reasons that stay.
    Allowed {
        rule: "G2",
        file: "torchsnap-ui/src/overlay/popover.rs",
        what: "place",
        reason: "placement reads the room below and above a trigger from the measured window and trigger bounds",
        waits_for: &[],
    },
    Allowed {
        rule: "G2",
        file: "torchsnap-app/src/file_log.rs",
        what: "*",
        reason: "not geometry: the room a log stack has for another file",
        waits_for: &[],
    },
    Allowed {
        rule: "G2",
        file: "torchsnap-ui/src/layout/sidebar.rs",
        what: "*",
        reason: "a design token: the space under the last item of the scroll",
        waits_for: &[],
    },
    Allowed {
        rule: "G2",
        file: "torchsnap-app/src/windows/launcher/gadget_view/screenshots.rs",
        what: "*",
        reason: "the screenshot harness draws scenes at fixed sizes on purpose",
        waits_for: &[],
    },
    Allowed {
        rule: "G3",
        file: "torchsnap-app/src/windows/settings/install/modal.rs",
        what: "body",
        reason: "the body's scroll cap is a token plus the room of the focus ring on both sides",
        waits_for: &[],
    },
    Allowed {
        rule: "G4",
        file: "torchsnap-app/src/windows/settings/install/modal.rs",
        what: "body",
        reason: "the body's scroll cap is a token plus the room of the focus ring on both sides",
        waits_for: &[],
    },
    Allowed {
        rule: "G3",
        file: "torchsnap-ui/src/controls/select.rs",
        what: "list_height",
        reason: "the height the popover wants for its options, which placement needs before the list is laid out",
        waits_for: &[],
    },
    Allowed {
        rule: "G3",
        file: "torchsnap-ui/src/controls/slider.rs",
        what: "render",
        reason: "the thumb and the rail are centred in the control's fixed height by its tokens",
        waits_for: &[],
    },
    Allowed {
        rule: "G4",
        file: "torchsnap-ui/src/controls/slider.rs",
        what: "render",
        reason: "the thumb and the rail are centred in the control's fixed height by its tokens",
        waits_for: &[],
    },
    Allowed {
        rule: "G4",
        file: "torchsnap-ui/src/controls/switch.rs",
        what: "render",
        reason: "the thumb's travel follows the animation progress, which layout cannot animate",
        waits_for: &[],
    },
    Allowed {
        rule: "G4",
        file: "torchsnap-ui/src/loading/shimmer.rs",
        what: "band",
        reason: "paint only: the band's width follows the measured width of the skeleton",
        waits_for: &[],
    },
    Allowed {
        rule: "G4",
        file: "torchsnap-ui/src/scroll/columns.rs",
        what: "handle",
        reason: "the resize handle straddles the gap between two columns",
        waits_for: &[],
    },
    Allowed {
        rule: "G4",
        file: "torchsnap-ui/src/scroll/scrollbar.rs",
        what: "render",
        reason: "the thumb is centred in the track's strip by the tokens",
        waits_for: &[],
    },
];

fn covers(entry: &Allowed, file: &str, finding: &Finding) -> bool {
    let file_matches = if entry.file.ends_with('/') {
        file.starts_with(entry.file)
    } else {
        file == entry.file
    };
    file_matches
        && entry.rule == finding.rule
        && (entry.what == "*" || entry.what == finding.function || entry.what == finding.detail)
}

/// Every finding of the scanned crates, with its file below `crates/`.
fn all_findings() -> Vec<(String, Finding)> {
    let mut all = Vec::new();
    for name in SCANNED_CRATES {
        let src = crate_dir(name).join("src");
        for file in rust_files(&src) {
            if is_test_file_name(&file) {
                continue;
            }
            let relative = relative_to_crates(&file);
            for finding in findings_of(&parse_rust_file(&file)) {
                all.push((relative.clone(), finding));
            }
        }
    }
    all
}

fn relative_to_crates(file: &Path) -> String {
    file.strip_prefix(workspace_root().join("crates"))
        .unwrap_or(file)
        .to_string_lossy()
        .into_owned()
}

#[test]
fn geometry_is_laid_out_not_computed_beyond_the_allowlist() {
    let unlisted: Vec<String> = all_findings()
        .into_iter()
        .filter(|(file, finding)| !ALLOWED.iter().any(|entry| covers(entry, file, finding)))
        .map(|(file, finding)| {
            format!(
                "{file}:{} {} in `{}`: {}",
                finding.line, finding.rule, finding.function, finding.detail
            )
        })
        .collect();
    assert!(unlisted.is_empty(), "{unlisted:#?}");
}

#[test]
fn every_allowlist_entry_still_covers_a_finding() {
    let findings = all_findings();
    let stale: Vec<String> = ALLOWED
        .iter()
        .filter(|entry| {
            !findings
                .iter()
                .any(|(file, finding)| covers(entry, file, finding))
        })
        .map(|entry| {
            format!(
                "{} {} {}: {}",
                entry.rule, entry.file, entry.what, entry.reason
            )
        })
        .collect();
    assert!(stale.is_empty(), "leave the list: {stale:#?}");
}

#[test]
fn an_entry_that_waits_for_a_fix_names_a_violation_of_the_review() {
    for entry in ALLOWED {
        for waits_for in entry.waits_for {
            let number = waits_for
                .strip_prefix('V')
                .and_then(|n| n.parse::<u8>().ok());
            assert!(
                number.is_some_and(|n| (1..=18).contains(&n)),
                "{} {}: `{waits_for}` is not V1 to V18",
                entry.file,
                entry.what
            );
        }
    }
}

mod planted {
    use super::*;

    fn rules_of(text: &str) -> Vec<&'static str> {
        findings_of(&snippet(text))
            .iter()
            .map(|finding| finding.rule)
            .collect()
    }

    #[test]
    fn g1_fit_content_is_caught() {
        let text = "fn f(view: V) { view.fit_content(self.limit); }";
        assert_eq!(rules_of(text), ["G1"]);
    }

    #[test]
    fn g2_a_room_name_is_caught_as_a_field_a_function_and_a_parameter() {
        for text in [
            "struct S { room: f32 }",
            "fn view_room() -> f32 { 0.0 }",
            "fn f(split_room: f32) {}",
            "const CAPPING_ROOM: f32 = 1.0;",
            "fn f() { let with_room = 1; }",
        ] {
            assert!(rules_of(text).contains(&"G2"), "{text}");
        }
    }

    #[test]
    fn g2_a_word_that_only_contains_room_is_not_caught() {
        for text in [
            "fn f() { let broom = 1; let mushroom = 2; let roomy = 3; }",
            "// room\nfn f() { let s = \"room\"; }",
        ] {
            assert!(!rules_of(text).contains(&"G2"), "{text}");
        }
    }

    #[test]
    fn g2_a_room_in_a_macro_body_that_is_no_expression_is_caught() {
        let text = "fn f() { odd! { => room } }";
        assert_eq!(rules_of(text), ["G2"]);
    }

    #[test]
    fn g3_a_sum_with_a_height_constant_is_caught_once_and_a_constant_is_not() {
        let sum = "fn f() -> f32 { Row::HEIGHT + 2.0 * GAP - FOOTER_HEIGHT }";
        assert_eq!(rules_of(sum), ["G3"]);
        let constant = "const TOTAL: f32 = Row::HEIGHT + FOOTER_HEIGHT;";
        assert!(rules_of(constant).is_empty());
        let associated = "impl Bar { pub const HEIGHT: f32 = 1.0 + Key::HEIGHT; }";
        assert!(rules_of(associated).is_empty());
        let product = "fn f() -> f32 { rows * ROW_HEIGHT }";
        assert!(rules_of(product).is_empty());
    }

    #[test]
    fn g4_arithmetic_on_a_name_in_a_size_call_is_caught_and_literals_are_not() {
        let caught = "fn f() { div().h(px(base - 4.0)).mt(px(size * 0.5)); }";
        assert_eq!(rules_of(caught), ["G4", "G4"]);
        let literal = "fn f() { div().h(px(2.0 * 3.0)).w(px(-4.0)).mt(px(base)); }";
        assert!(rules_of(literal).is_empty());
        let other_call = "fn f() { div().gap(px(a - b)); other(a - b); }";
        assert!(rules_of(other_call).is_empty());
    }

    #[test]
    fn g5_a_measured_value_written_back_into_a_size_is_caught() {
        let caught = "fn f() { div().h(px(self.measured_height)).w(bounds.size.width); }";
        let rules = rules_of(caught);
        assert_eq!(rules, ["G5", "G5"]);
        let read = "fn f() { let measured = 1; div().h(px(6.0)); }";
        assert!(rules_of(read).is_empty());
    }

    #[test]
    fn code_that_builds_on_a_test_build_only_is_not_read() {
        let text = "#[cfg(test)]\nmod t { fn f(room: f32) { v.fit_content(room); } }\n#[cfg(test)]\nfn g(room: f32) {}";
        assert!(rules_of(text).is_empty());
    }

    #[test]
    fn an_entry_covers_by_rule_file_and_function_or_name() {
        let entry = Allowed {
            rule: "G2",
            file: "torchsnap-app/src/a/",
            what: "view_room",
            reason: "x",
            waits_for: &[],
        };
        let finding = Finding {
            rule: "G2",
            line: 1,
            function: "f".into(),
            detail: "view_room".into(),
        };
        assert!(covers(&entry, "torchsnap-app/src/a/b.rs", &finding));
        assert!(!covers(&entry, "torchsnap-app/src/c/b.rs", &finding));
        let other_rule = Finding {
            rule: "G1",
            ..finding.clone()
        };
        assert!(!covers(&entry, "torchsnap-app/src/a/b.rs", &other_rule));
        let other_name = Finding {
            detail: "room".into(),
            ..finding
        };
        assert!(!covers(&entry, "torchsnap-app/src/a/b.rs", &other_name));
    }
}
