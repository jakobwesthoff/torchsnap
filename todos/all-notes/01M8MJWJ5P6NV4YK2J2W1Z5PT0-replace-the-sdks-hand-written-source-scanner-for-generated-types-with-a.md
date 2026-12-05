---
title: "Replace the SDK's hand-written source scanner for generated types with a syn rule or drop it"
kind: refactor
component: gadget-sdk
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, api-design]
---
# Replace the SDK's hand-written source scanner for generated types with a syn rule or drop it

The gadget SDK guards one rule, "no public item shows a type of the generated WIT bindings", with a parser for Rust source written by hand in its test code: 840 lines that read the crate's files line by line, track indentation to find where a block ends, and depend on how rustfmt breaks lines. Thirteen of its sixteen tests test the scanner itself. The architecture crate already parses Rust with `syn` for rules of the same kind.

## Finding

`gadgets/gadget-sdk/src/surface_tests.rs` (737 lines) and `prelude_tests.rs` (105 lines):

- `exposed(source)` (lines 188 to 322) walks `source.lines()` with five state variables (`hidden`, `after_cfg_test`, `skip_until`, `open_body`, the line iterator). It decides that an item is public by `line.starts_with("pub ")`, that a block ends where a line has the same indentation and a `}`, that a statement ends at `;`, `{` or `,`. Helpers: `imported_raw_names` (a `use` parser by string splitting), `test_item_end`, `closes_block`, `without_display_text`, `declared_modules`, `unaccounted_modules`, `public_use_statements`, `lib_aliases`.
- `SOURCES` and `TESTING_SOURCES` list 32 files by hand with `include_str!`, and `the_list_of_sources_covers_every_module_the_crate_declares` exists to keep that list complete. `NOT_SCANNED` and `NOT_EXPORTED` are exception lists; `NOT_EXPORTED` matches three function signatures by their exact text, so reformatting one of them fails the test.
- Two tests apply the rule (`no_public_item_of_the_sdk_shows_a_generated_type`, `lib_rs_exports_none_of_the_functions_it_keeps_back`). Thirteen test the scanner on planted snippets, for example `a_test_only_item_that_ends_with_a_semicolon_after_its_block_is_skipped_whole` and `a_crate_whose_name_ends_in_a_raw_word_is_not_a_generated_path`.
- `prelude_tests.rs` has a second, smaller scanner (`public_statements`) for nearly the same rule on `lib.rs` and the wrapper modules.
- `crates/torchsnap-architecture` has `syn` with `full` and `visit`, the helpers `parse_rust_file`, `rust_files`, `visit_macro_body`, and already reads `gadgets/gadget-ui/src`, `gadgets/ui-kit/src` and the SDK's `Cargo.toml`.

## Why it is worth less than it costs

The rule is worth having: a gadget that names a generated type breaks with every WIT change. The way it is checked is the problem. A line scanner for Rust is wrong in ways nobody can list (a `pub fn` inside a macro, a signature rustfmt breaks differently, a `where` clause, a `pub` item in an inline module), and each case found so far became another helper and another test of the scanner. The names of the scanner tests read like a bug list of the scanner. What the gadget author gets from all of it is two assertions.

## Proposal

Move the rule to `crates/torchsnap-architecture` as a `syn` visitor: for every public item of the SDK that is not `#[doc(hidden)]` or `#[cfg(test)]`, collect the paths in its signature, fields and variants, resolve the first segment through the file's `use` items, and fail when it leads into the generated module or the testing fakes. `rust_files` finds the files, so the source list and its completeness test go. The exceptions become item names instead of signature text. Expected size: one visitor of about 100 lines and two or three planted tests, like the other rules in `bans.rs`.

Alternative that removes the scan: make the property hold by construction. If the modules of the generated bindings were not nameable from outside the crate except through the hidden `adapter` path the macros use, a leak would have to be a re-export, and the only thing to check is the list of `pub use` lines in `lib.rs`. Whether `wit_bindgen::generate!` allows that (`pub_export_macro`, the module's visibility) has to be tried.

Alternative that drops it: before 1.0 a WIT change is a hard cut anyway (ADR 26), every bundled gadget is rebuilt with it, and a leaked type would show as a compile error in a gadget the first time the WIT changes. That loses the early warning for authors outside the repository.

What would be lost with the `syn` rule: nothing of the protection. The architecture tests run in the root workspace, so `just test-gadgets` alone would no longer check the rule.

## Effort and risk

Medium: one new architecture rule, 840 lines of tests removed. Check with a planted leak in each position the current scanner knows (a `pub use`, a field, a variant payload, a trait method, an associated type) that the new rule finds it.

## To assess

- Is the rule still wanted in full, or only for the prelude and the crate root, where a gadget's imports come from?
- Does the visibility route work with `wit_bindgen::generate!` and `define_gadget!`?
- Todo `01M83VEE4Z78BXQYZPYB5BARSB` (apply the architecture source rules to the gadget-ui crate) moves in the same direction; do both in one step?

Found by Fable in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do (the syn rule in `torchsnap-architecture`). Effort: medium.
- Holds exactly. Do it with `01M83VEE4Z` (architecture source rules for gadget-ui), as the todo suggests.
