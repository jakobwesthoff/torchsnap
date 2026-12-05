---
title: "Drop an unknown effect extension alone and send effects as one flat list"
kind: refactor
component: gadget-sdk
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, api-design]
---
# Drop an unknown effect extension alone and send effects as one flat list

A gadget's effects cross WIT as one list per command (`list<list<effect>>`), and the only reader of that grouping is one rule: a command that holds an `extension` the host does not know is dropped whole unless the extension's args say `optional: flag(true)`. The host knows no extension kind at all, and the version rule keeps a gadget of a newer API from loading, so the rule serves a gadget that uses an extension its declared API does not have. The grouping, the `optional` flag and the aggregated record could go, and an unknown extension could be one warn record that drops that effect.

## Finding

- WIT: `gadgets/gadget-sdk/wit/torchsnap-gadget.wit`, `view-update.effects` (line 227) and the gadget-scope answer (line 288) are `list<list<effect>>`; the `extension` record's doc (lines 54-55) states the `optional` rule.
- Model: `gadgets/gadget-ui/src/cmd.rs`. `Cmd.effects` is `Vec<Vec<Effect>>` ("one group per command ... so an effect it cannot honour takes down only the command it belongs to"), with `from_groups`, `effect_groups`, `retain_commands`, `into_effects`, `into_parts` built around the groups, and `Effect::required_extension` (lines 137-146), which reads the `optional` flag out of the args.
- Host: `crates/torchsnap-gadget-runtime/src/bindings.rs`, `outcome_of` (lines 167-259). About 70 of its 90 lines count dropped commands and effects per extension kind in a `HashMap`, name the first `MAX_KINDS_NAMED` (8) kinds cut to `MAX_KIND_TEXT_BYTES` (64), and fold the rest into "and N more kinds". The doc says it outright: "the host knows no extension".
- SDK: `gadgets/gadget-sdk/src/adapter.rs` `one_failure` (lines 245-262) and `gadgets/gadget-sdk/src/views.rs` `selected_by` (lines 613-628) each special-case "a command the host drops whole"; `gadgets/gadget-sdk/src/testing/driver.rs` `without_dropped_commands` (lines 758-771) replays the rule in the test harness; `gadgets/gadget-sdk/src/runtime/mod.rs` holds and passes `Vec<Vec<Effect>>` throughout.
- The honour rule itself (`Effect::honoured_in`, the `Standing` table) judges each effect alone. Nothing but the extension rule reads a group.
- Tests that pin the rule: 22 mentions in `gadgets/gadget-ui/src/cmd_tests.rs`, 13 in `crates/torchsnap-gadget-runtime/src/bindings_tests.rs`, more in `adapter_tests.rs`, `session_tests.rs`, `session_cause_tests.rs`.
- Docs: `docs/api/gadget-development.md` line 1682 explains the rule to authors.

## Why it is worth less than it costs

`gadgets/gadget-manifest/src/api.rs`, `judge`: before 1.0 only the same minor runs, from 1.0 on any minor up to the host's. A gadget that declares a newer API than the host never starts. So every effect a loaded gadget's API defines is one the host knows, and an unknown extension kind can only come from a gadget that declares a lower API than it uses, or invents a kind. For that case the code keeps a nested wire shape, a second axis in `Cmd` (five methods), the `optional` convention, three special cases in the SDK, a replay in the test harness and a per-kind aggregation with two limits.

The grouping also gives authors a rule to learn ("a command is dropped with every effect in it") that today never fires for a correct gadget.

## Proposal

Keep the `extension` case in the WIT variants: ADR 96 wants it as the place where effects grow after 1.0. Change what happens to one the host does not know:

- `effects: list<effect>` in both answers; `Cmd.effects: Vec<Effect>`; `from_groups`, `effect_groups`, `retain_commands` go, `into_effects` returns the flat list.
- The host drops an unknown extension alone and writes one warn record per call with the count and the first kind. No `optional` flag, no `required_extension`, no per-kind table.
- `one_failure`, `selected_by` and the test driver lose their special cases.

Alternative, closer to "refuse rather than handle": an answer that holds an unknown extension is refused whole with an error record, as a tree that breaks a rule is. That keeps "all or nothing" without the grouping.

What breaks: a future gadget that batches "new effect, required" with "old effect" and relies on both being dropped together on an older host. By the version rule that gadget does not load on the older host in the first place.

Related, same file: the SDK sends a view's `to_gadget` messages through `Effect::Extension` with the private kinds `torchsnap.sdk.to-gadget` and `torchsnap.sdk.to-gadget-reply` (`gadgets/gadget-sdk/src/views.rs` lines 64-110 and `split`, lines 268-300) and takes them out again before the effects cross WIT. They are the only extension kinds anything produces. If they stay a tunnel, `split` keeps working on a flat list.

## Effort and risk

Medium. The WIT changes (both answers), so gadget API 0.12 changes before its release: the bundled gadgets and fixtures rebuild, `gadgets/released-api` is unaffected until the release snapshot. Check: the SDK runtime and views, the test driver, `bindings_tests.rs`, `cmd_tests.rs`, ADR 96 and ADR 104 (both state the per-command rule and need an amending ADR), `docs/api/gadget-development.md`, torchsnap-docs.

## To assess

- Does anything planned for after 1.0 need "these effects together or not at all" across an API gap that the version rule does not already close?
- Drop the one effect, or refuse the whole answer?
- Should `to_gadget` stay an extension tunnel inside the SDK or become a field of the SDK's own `Cmd` handling?

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: medium. WIT change of 0.12.
- Holds (`list<list<effect>>` at both answers, `required_extension`, the per-kind aggregation in `outcome_of`, the SDK special cases, `judge` in api.rs).
- Of the two variants I prefer dropping the unknown effect alone with one warn record, over refusing the whole answer: it keeps the other effects of a call and is the smaller rule. The `to_gadget` tunnel can stay an SDK-internal extension on a flat list.
- Batch with the other WIT changes before the 0.12 snapshot (01M8MM1567; the props lists and the N7b WIT step of the naming plan already landed). Amending ADR for ADR 96 and ADR 104.
