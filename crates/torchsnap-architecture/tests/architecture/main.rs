// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rules of ADR 77, ADR 79 and ADR 213 that the compiler does not
//! enforce: which crate may depend on which, which module of the app may name
//! which, and a few source-wide bans.
//!
//! Three kinds of rule, by what they need:
//!
//! - The dependency rules read `cargo metadata`.
//! - A call or type that only named places may use is a clippy
//!   `disallowed-methods` or `disallowed-types` entry in the crate's
//!   `clippy.toml` (`Window::remove_window`, `UserActivation::from_user_input`),
//!   each allowed site with an `#[expect]`. Clippy resolves types, so a
//!   re-export or an alias cannot hide the call. A rule that scopes by
//!   directory or by target (`src/` against `build.rs`), or that matches a
//!   name and not a resolved item, cannot be one and stays here.
//! - The other source rules parse each file with `syn` and walk it with
//!   `syn::visit::Visit`. Comments, strings and line breaks do not fool
//!   them. What syn does not do, the rules inherit: it expands no macro,
//!   resolves no name and evaluates no `cfg`. A macro body is a token
//!   stream to it, so a rule walks it as expressions or statements when
//!   it parses as those and looks for the few names it needs in the
//!   tokens when it does not. A rule names a path by the segments the
//!   source writes (`use crate::windows as w;` hides what follows from
//!   it), so `windows/mod.rs` declares the window modules and re-exports
//!   nothing. A `cfg` is read for what it says about `test` and the
//!   features, never evaluated.
//!
//! Rules about text stay text: the license header is a comment, and a
//! manifest or a `just` recipe is no Rust. The product words of the ui
//! crate also read the comments of a file, which syn drops, with a small
//! scan that knows string, raw string and char literals.
//!
//! Each rule is a function over a parsed file or plain data, and the
//! `planted` tests of its module feed it a violation to show it fires.
//!
//! One module per kind of rule: `workspace` walks the crates, `syntax`
//! reads Rust, `dependencies`, `manifests`, `imports`, `modules`, `bans`,
//! `product_words`, `sizes` and `geometry` hold the rules.

mod bans;
mod dependencies;
mod geometry;
mod imports;
mod manifests;
mod modules;
mod product_words;
mod sizes;
mod syntax;
mod workspace;
