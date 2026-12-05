---
title: "Test the settings page errors once in gadget-manifest instead of again in gadget-host"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, simplification]
---
# Test the settings page errors once in gadget-manifest instead of again in gadget-host

`crates/torchsnap-gadget-host/src/page_error_texts.rs` holds 65 tests that pin the full text of each `[settings-page]` validation error. All but one call only `Manifest::parse` from `torchsnap-gadget-manifest` and format the error. So they test the manifest crate from the host crate, where `gadgets/gadget-manifest/src/settings_page_tests.rs` (31 tests) and `page_tests.rs` (44 tests) already check the same rules, many with the same full text. One place for the texts, a table there, and two host tests for what the host adds would cover the same.

## Finding

`crates/torchsnap-gadget-host/src/page_error_texts.rs` (727 lines, 65 tests, one commit: `1d7174f26`, when the host moved into its crate):

- `rejected(manifest)` (line 28) is `Manifest::parse(&minimal(manifest)).expect_err(..)` turned into `anyhow::Error` and printed with `{error:#}`. `rejects_item` and `page` only build TOML around it. Sections "The document and its sections", "Reading an item", "Keys and defaults", "Numbers", "Choices", "Shortcuts, ids and links" (lines 50 to 630) are all of this kind, one test per message, for example `a_page_without_sections` asserts `"invalid settings page: the page has no sections"`.
- `reason()` (line 40) goes through the host's `LoadFailure::reason`, used by one test: `the_gadgets_page_shows_the_located_problem`.
- `mod typed` (line 649): five tests that the error carries a `PageLocation` and a `PageProblem` and sits under `ManifestError::InvalidSettingsPage`, again from `Manifest::parse` alone.

The same rules in the manifest crate:

- `gadgets/gadget-manifest/src/settings_page_tests.rs` asserts full texts with the same prefix: `"invalid settings page: the page has no sections"` (line 233), `"... section 1 \"Main\", item 1: type must be a string, found integer"` (line 188), `integer_item_with_fractional_step_is_rejected` (line 401).
- `gadgets/gadget-manifest/src/page_tests.rs` asserts the inner texts (`"the page has no sections"` line 209, `"section 2: the section has no items"` line 230, `"section 1 \"  \": title must not be empty"` line 245) and many `ends_with(".. must not be empty")`.

The messages themselves are `#[error(...)]` attributes in `gadgets/gadget-manifest/src/page_error.rs`.

## Why it is worth less than it costs

The case the host file serves: the text an author reads on the install review and the Gadgets page. That text is produced by the manifest crate; the host only prefixes the gadget and passes it on, which one test shows. The other 64 tests check the manifest crate a second (and for some rules a third) time, so a reworded message has to be changed in two or three crates, in two workspaces. They are cheap to run, but they make the host crate's test suite the owner of wording it does not produce.

## Proposal

1. Move the verbatim-text cases into `gadgets/gadget-manifest/src/settings_page_tests.rs` as one table, `(manifest fragment, expected text)`, run by one test that reports every mismatch, and drop the cases there that already exist.
2. Keep in `torchsnap-gadget-host` the one `LoadFailure::reason` test and the check that the error sits under `ManifestError::InvalidSettingsPage`; move the `typed` tests that look at `PageProblem` and `PageLocation` to the manifest crate as well.
3. Delete `page_error_texts.rs`.

Alternative: keep the file but make it the only place, and delete the duplicate full-text tests in `settings_page_tests.rs`. Then the rule crate's own tests check only the problem values, and the wording lives in the host. That fits less well, since the wording is the manifest crate's `#[error]` attributes.

What would be lost: nothing checked, if the table carries every message of the 64 tests. A table loses one test name per message; the expected text names the case well enough.

## Effort and risk

Small to medium: about 60 cases moved, a table test written, one file deleted. No product code changes. The two workspaces must both pass (`just test-gadgets` and the host's tests).

## To assess

- Is a table preferred over one test function per message here? The current style is one function per case, which names each message; a table reports all mismatches in one run.
- Is there a host-side reason for the duplication, such as the text an older host showed? The file came in with the host's move into its own crate, so its origin may be a copy from before the rule crate existed.

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do (move the texts into one table in `gadget-manifest`, keep the one `LoadFailure::reason` test). Effort: small to medium.
