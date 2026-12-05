---
title: "Show the command rule bounds in the gadget install review"
kind: feature
component: gadget-host
horizon: next
origin: discussion
tags: [gpui-rewrite, security, capabilities, ux]
---
# Show the command rule bounds in the gadget install review

ADR 0051 says the install review does not show the per-rule command limits `timeout-ms-max`, `max-output-bytes` and `max-stdin-bytes` "because the host does not enforce them". Limits C7 (ADR 0118) now enforces all three, so the reason is gone. Jakob decided on 2026-11-23 (asqr 01M83THQCK1FW9HY2X2JQMXS3Z) that the review shows them now, as an item of its own.

## Where the code stands

- `crates/torchsnap-core/src/gadget_install/review.rs`: `Permission::Command { binary, argv, cwd, env, ... }` documents that "the rule's timeout, output and stdin limits are left out of the review", and the test `command_items_carry_no_per_rule_limits` asserts that `timeout` and the value `1000` do not appear in the item.
- Enforcement is in `crates/torchsnap-core/src/caps/command.rs`: the call's timeout is cut to the rule's `timeout-ms-max` (and to 30 minutes), its output to `max-output-bytes` (and to 64 MiB), and a stdin longer than `max-stdin-bytes` is refused as `permission-denied` (ADR 0118, "Commands").
- ADR 0118 says the install review "still does not show them", so it names this gap.

## Proposal

- The command item shows the three bounds the rule sets and the host default where the rule sets none (the timeout cap of 30 minutes and the output cap of 64 MiB from ADR 0118; read what applies to stdin in `caps/command.rs` first), worded as limits the host enforces. Change detection between versions (`Permission` equality) then sees a raised bound as a changed permission, which is wanted: a replace that raises `timeout-ms-max` shows as new.
- The same facts go on the gadget cards of the Gadgets page, which show the review's groups for every loaded gadget (ADR 0051).
- A new ADR amends ADR 0051 (the sentence "are not shown, because the host does not enforce them") and notes ADR 0118. Create it with `EDITOR=true adrs new`, link both ways below the status, and record only the decision.
- Tests: the item carries each bound, a rule without bounds shows the defaults, a bump of one bound is a changed permission in a replace review, and the test `command_items_carry_no_per_rule_limits` is replaced.
- Docs: `../torchsnap-docs` page of the install review and the manifest page of command rules, on its `next` branch; `CHANGELOG.md` `Added`.

## Open questions

- How a bound is worded in the review's group (a line under the rule, or an item of its own) and whether a bound that equals the host cap is shown.
