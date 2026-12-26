---
title: "Check shortcuts on gadget actions against the allowlist once actions can carry one"
kind: feature
component: ui
status: needs-discussion
origin: discussion
tags: [gpui-rewrite, security, api-design]
---
# Check shortcuts on gadget actions against the allowlist once actions can carry one

Deferred while planning step U4 of the gadget UI plan, launcher views with lists driven by gadget sessions (2026-11-20). Decision Q18 lets a gadget give an action a keyboard shortcut only from an allowlist. Step U4 builds neither the shortcut nor the allowlist, because the view vocabulary gives actions no shortcut property. Whether per-action shortcuts come at all is open for Jakob; this todo holds the rule for the step that adds them.

## Context

- The vocabulary of the gadget UI architecture (section 11.10) gives actions no shortcut. Items, inlines and the empty state have the six action slots with fixed host keys, and an `action.<slot>.shortcut` property is ignored as unknown. U4 therefore delivers slot keys only, which is not the option Q18 chose. Nothing can break Q18 meanwhile, since no gadget can name a key.
- The rule as the trust section of the architecture (7.3) states it:
  - The validator accepts only combinations with Cmd, Ctrl or Alt held, the rule of `Modifiers::guards_typing` (`crates/torchsnap-ui/src/keys.rs`), which is `pub(crate)` today, so a validator outside that crate needs it opened. Shift alone does not count.
  - Refused: an app key of `crates/torchsnap-app/src/keymap.rs` (`app_keys()`: Cmd+Q, Cmd+W, Cmd+M, Cmd+comma, Cmd+H, Alt+Cmd+H), a slot key and a text-field key.
  - At most 16 per surface, active only while the surface shows.
  - Footer and action menu draw a shortcut from the same validated value (ADR 0034).
  - A refused shortcut drops the shortcut, not the action.
- U4's ADR (ADR 0005, "Run launcher views as gadget sessions", renumbered by the consolidation of 2026-12-05) is where step U4 recorded its decisions.

## Proposal

The step that adds a shortcut property to actions, or a seventh slot with a key the gadget chooses, builds the validator with it. It needs a test per refused class (no guarding modifier, app key, slot key, text-field key) and one for the 16-per-surface cap, plus a test that a refused shortcut leaves its action in place.

## Decisions

- 2026-11-20, maintainer: shortcuts on gadget actions come only from an allowlist (Q18).
- 2026-11-20, rewrite lead: step U4 builds no shortcut property and no allowlist (U4 plan D4); this todo carries the rule. Jakob still has to confirm the deferral.

## Open questions

- For Jakob: do per-action shortcuts come at all, or do gadget actions keep the fixed slot keys only? If they do not come, this todo is dropped.

## Relations

- Relates to: [Build a keybind system with user rebinding and gadget shortcuts](01KMH12N6R0MQ94RWAV32ECZDN-build-a-keybind-system-with-user-rebinding-and-gadget-shortcuts.md), user rebinding of gadget keys should follow the same rule
