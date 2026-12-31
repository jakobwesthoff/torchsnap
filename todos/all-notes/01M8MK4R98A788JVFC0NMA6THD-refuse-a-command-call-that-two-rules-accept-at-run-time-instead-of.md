---
title: "Refuse a command call that two rules accept at run time instead of guessing rule overlap from the manifest"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, security, capabilities]
---
# Refuse a command call that two rules accept at run time instead of guessing rule overlap from the manifest

Found in the simplification review of 2026-11-29. ADR 0021 (WASM plugin command API) refuses a manifest in which two `[[permissions.command]]` rules for one binary could accept the same call, so that a permission decision never depends on rule order. The check works on the rule shapes before any call and cannot compare `glob`, `regex` or `path-under`, so it assumes those always overlap. The one gadget that runs commands had to fold its three scripts into one anchored regex alternation because of it. Counting the matching rules when a call is made gives the same guarantee exactly, with no false positives and almost no code.

## Finding

- `gadgets/gadget-manifest/src/permissions/command.rs`: `validate_rules` calls `detect_command_rule_overlap` (around 418-440), `argv_shapes_can_overlap` (from 444), `fixed_compatible_with_rest_rule` (487-504), `unwrap_rest` (506-511) and `position_overlaps` (526-544), which returns `true` for any pair that involves a pattern. About 150 lines with their doc comments; 16 mentions in `command_tests.rs`; `PermissionError::OverlappingRules` in `error.rs:217`; two pinned texts in `crates/torchsnap-gadget-host/src/error_texts.rs` (`two_command_rules_that_can_accept_the_same_call`, `the_second_rule_carries_its_own_index`).
- The runtime matcher already scans the rules: `crates/torchsnap-gadget-services/src/gadget_source/argv_matcher.rs`, `matches` "return the first rule that accepts", which is correct only because the manifest check ran.
- The cost to an author: `gadgets/app-torchsnap-awake/manifest.toml` lines 20-41 explain that "an `enum` rule for the fixed status/stop scripts plus a `regex` rule for the parameterized start script cannot coexist. Everything is folded into one anchored alternation instead." The resulting rule is one regex of about 600 characters that the install review shows to the user.
- Docs: ADR 0021 (lines 104-107: "If two rules accept the same `(binary, argv)`, the manifest fails to load"), https://docs.torchsnap.app/development/manifest/#overlap-detection.

## Why it is worth less than it costs

The property worth keeping is that a call's permission and its bounds (`cwd`, `env`, `timeout-ms-max`, `max-output-bytes`, `max-stdin-bytes`) never depend on which of two rules happened to come first. A static overlap check is one way to get it, and it is conservative by construction: any rule with a pattern overlaps every other rule of the same binary in its eyes. So in practice an author gets one rule per binary as soon as a pattern is involved, which makes the manifest harder to review, the opposite of what the ADR wanted. Real ambiguity, two rules that accept the same concrete call, is rare and only shows when a call is made.

## Proposal

Remove the overlap analysis. At run time `argv_matcher::matches` collects every rule that accepts the call: none is `permission-denied` as today, one runs with that rule's bounds, two or more is refused as `permission-denied` with a log text that names the rule indices ("the call matches rules 1 and 3 of `osascript`; rules must not overlap"). The order of rules still never decides anything. The awake gadget can go back to readable rules (an `enum` rule and a `regex` rule).

What is lost: the author learns of an ambiguous pair when the call is made (in the gadget's own tests, which drive the matcher through the SDK harness) instead of at install. A reviewer reading the manifest can no longer rely on "these rules are disjoint" having been proven; with patterns it was never proven anyway.

## Effort and risk

Small. Check the command permission tests in `gadget-manifest` and the `caps` module of `torchsnap-gadget-services`, the pinned error texts in `torchsnap-gadget-host/src/error_texts.rs`, the awake manifest tests (`backend/amphetamine_tests.rs` asserts the pattern), ADR 0021 (WASM plugin command API; amend with a new ADR) and the gadget development guide.

## To assess

- Is a refusal at call time acceptable for the install review's promise ("what you approve is what runs")? The approved rules do not change; only an ambiguous call is refused.
- Should the SDK test harness flag a call that matches two rules as a test failure with the rule indices, so authors still find it before shipping?

Found by Opus in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds. The runtime caller of `argv_matcher::matches` is `crates/torchsnap-gadget-services/src/caps/command/mod.rs` (`let Ok(rule) = ... else`); it changes with the matcher.
- The install review's promise holds: the approved rules do not change, only an ambiguous call is refused. Add the SDK harness check the todo asks for, so authors meet the refusal in their own tests.
- Depends on the decision of 01M8MKH7DV (the rule shape it matches); do after it. Lets awake go back to readable rules.

## Found in the check of 2026-11-29 (verify batch 02)

The runtime caller of `matches` that has to change too is `crates/torchsnap-gadget-services/src/caps/command/mod.rs`.
