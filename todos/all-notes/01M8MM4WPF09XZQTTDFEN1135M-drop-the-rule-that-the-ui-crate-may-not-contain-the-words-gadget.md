---
title: "Drop the rule that the ui crate may not contain the words gadget, launcher, torchsnap, react or tailwind"
kind: refactor
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, testing]
---
# Drop the rule that the ui crate may not contain the words gadget, launcher, torchsnap, react or tailwind

An architecture test reads every file of `torchsnap-ui` and fails when an identifier, a string, a macro body or a comment contains one of six words. To see the comments it carries its own scanner for Rust source, since `syn` drops them. The crate's independence from the product is already enforced where it matters, by the dependency rule: the ui crate may depend on the kit and the Markdown crate and on no other `torchsnap-*` crate.

## Changes a decision

ADR 0033 (Build the UI in GPUI and split the host into crates with a fixed layering), "The ui crate": "The ui crate names none of the words Torchsnap, gadget, launcher, React and Tailwind outside its gallery, test support, theme, `lib.rs`, `assets.rs`, `released.rs` and test modules." The same section says that seams only another project needs are added when a second consumer exists. The todo [Decide that `torchsnap-ui` is Torchsnap's own component crate and not a library for others](01MAT296YVWVSTG103V0Y22GYG-decide-that-torchsnap-ui-is-torchsnaps-own-component-crate-and-not-a.md) has the text of the amending ADR for this rule and two related ones, and answers the question under "To assess".

## Finding

`crates/torchsnap-architecture/tests/architecture/product_words.rs` (350 lines):

- `PRODUCT_WORDS` (lines 17-24): `torchsnap`, `gadget`, `gadgets`, `launcher`, `react`, `tailwind`, described as "words that tie a component to Torchsnap or to the React UI it was ported from".
- `UI_WORD_EXEMPT` (lines 31-37): five paths where the words are allowed after all (test support, the theme, `lib.rs`, `assets.rs`, `released.rs` "whose doctest has to name the crate it imports").
- `comment_lines`, `starts_a_token`, `raw_string_opening`, `skip_string`, `skip_char_literal` (lines 60-187): "a scan, not a lexer: it knows what hides a `//` from being a comment (string, raw string, byte string and char literals; a lifetime is no char literal) and nested block comments, and nothing else."
- `has_product_word` first removes the names of the crates the ui crate may use (`torchsnap_markdown`, `torchsnap_ui_kit`), which contain a banned word themselves.
- Seven tests of the rule's own machinery (lines 270-350).

## Why it is worth less than it costs

The rule guards the idea that `torchsnap-ui` is a general component crate. Nothing outside Torchsnap uses it, and what would really tie it to the product, a dependency on product code, cannot compile past the dependency rule. A comment that says "the launcher's footer uses this" is true and helpful, and the rule forbids it. The words `react` and `tailwind` belong to the port, which is over.

The cost is 350 lines, a hand-written source scanner with its own edge cases, a list of exemptions that grows with every file that has a reason, and wording contortions in comments of the ui crate to avoid a word.

## Proposal

Delete `product_words.rs` and its entry in `main.rs`. Keep the dependency rule as the statement of the crate's independence.

Smaller alternative: keep the check for identifiers and strings through `syn` (no scanner, no comments), so a type named `LauncherRow` cannot land in the ui crate, and drop the comment rule with `react` and `tailwind`.

What would be lost: the guarantee that the ui crate's text never mentions the product.

## Effort and risk

Small. One file of the architecture crate, `docs/development.md` where it lists the rules.

## To assess

- Is the ui crate meant to be published or reused on its own one day? Then the smaller alternative is the better cut.

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do (delete the rule). Effort: small.
- Holds (one rule test plus six machinery tests; it also skips test files). The ui crate is not published, so the smaller alternative has no user.
