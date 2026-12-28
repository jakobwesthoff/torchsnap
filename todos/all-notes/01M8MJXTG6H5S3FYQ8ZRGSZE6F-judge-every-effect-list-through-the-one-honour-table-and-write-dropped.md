---
title: "Judge every effect list through the one honour table and write dropped effects in one record format"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification]
---
# Judge every effect list through the one honour table and write dropped effects in one record format

Found in the simplification review of 2026-11-29. `Effect::honoured_in` calls itself "the one table of the matrix; every judge maps its own call kind to a `Standing` and asks it". Two of the host's judges do not ask it and spell their part of the matrix again by hand, and the dropped effects reach the console in at least six differently built records, two of them with a singular and a plural variant each. On top, the SDK runs the same table inside the guest and drops effects there with a warn of its own, before the host would judge them again.

## Finding

- The table: `gadgets/gadget-ui/src/cmd.rs`, `Standing` (10 standings, lines 166-208) and `Effect::honoured_in` (210-257).
- Judges that use it: `crates/torchsnap-gadget-runtime/src/judge.rs`, `judge_background`; `crates/torchsnap-gadget-services/src/host_api/views/mod.rs`, `judge_view_effects`, which also special-cases the gadget-wide effects before asking the table.
- Judges that repeat it by hand:
  - `crates/torchsnap-gadget-host/src/lib.rs`, `apply_effects` (310-407): its own `match (entry_point, effect)` for `ResultAction` and `Shortcut`, plus the "first message only, none when the launcher closes or opens a view" rule, and its own per-kind drop counting.
  - `judge.rs`, `judge_settings_action` (41-62): its own match. It also ignores `OpenSettings` silently, where the table says `SettingsAction` honours it.
  - `convert_effects` in `crates/torchsnap-app/src/adapters/launcher.rs` (found 2026-12-26): folds the effects of a result action into the launcher's `PostAction` (first `OpenView` wins, `Dismiss`, first `ShowMessage` as the failure) and counts what it ignores per kind in its own `Dropped {count} {name} effect(s)` log line, beside the host's records of dropped effects.
- Drop counting and records, each built differently:
  - `judge.rs` `note_dropped` (per kind with count), written by `bridge/mod.rs` (around 1782: "Dropped {count} {name} effect(s) of a settings action ...") and `guest_lane.rs` (around 440: "... of a background call ...").
  - `guest_lane.rs` `settle_late` (around 489-505): a list form "applied: ...; dropped: ...".
  - `lane_sessions.rs` (around 1592): one string per effect, "Dropped the {effect} effect of a view's {kind}", pushed into `warnings`.
  - `gadget-host/src/lib.rs` `apply_effects`: four record variants (one and many show-messages, one and many of another kind).
  - `ServicesSink::apply` (lib.rs 239-264): a Debug record per effect for a stamp that died on the way.
  - SDK guest side: `gadgets/gadget-sdk/src/runtime/mod.rs`, `gate` (223-250) drops with "Dropped the {effect} effect at the {entry} entry point" for every entry but `Result` and `Shortcut`, which it leaves to the host.

## Why it is worth less than it costs

The matrix is one decision; today it lives in one table plus two hand-written copies, and a change of it (a new effect, a new standing) has to be made in three places and checked against a fourth in the SDK. The six record shapes serve one purpose, telling an author that an effect went nowhere; the singular and plural variants and the per-kind counting exist so that a gadget answering with thousands of effects does not fill the console, a case the effects' own limits already bound.

## Proposal

- One host judge, `judge(standing, effects) -> Judged { honoured, dropped }`, used by all five callers. `apply_effects` keeps only what is not a yes/no per effect: the first-message rule and the routing of `OpenSettings`/`OpenView` to the host services. `judge_settings_action` becomes the table plus "first message is the failure".
- One record helper, `record_dropped(console, gadget, context, &dropped)`, one warn per call listing the kinds with counts ("Dropped 3 effects of a settings action that have no meaning there: dismiss ×2, open-view"). No singular/plural variants.
- In the SDK, drop the `gate` filtering from the live runtime path and keep it only in the test harness (`gadgets/gadget-sdk/src/testing/`), where it tells the author's test what the host would drop. The host stays the one that drops and records in production, which it has to be anyway (the guest is not trusted).

What is lost: a gadget's own console line from the SDK at the moment of the drop (the host's record says the same, one step later), and the exact wording of today's records, which some tests pin.

## Effort and risk

Small to medium. Check the effect tests in `torchsnap-gadget-host` (`host_services_tests.rs`, around 3586-3920), `judge_tests.rs`, `guest_lane` and `lane_sessions` tests, and the SDK's runtime tests. No WIT change.

## To assess

- Is the `OpenSettings` difference between `judge_settings_action` (ignored) and the table (honoured) intended? It is invisible today, since the user is in Settings already.
- Should the SDK keep its guest-side gate in production for gadgets whose authors read the gadget's own log first?

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small to medium. No WIT change.
- Holds: `apply_effects` and `judge_settings_action` match by hand; `OpenSettings` is ignored at `judge.rs:57` where the table honours it. That difference is invisible to a user today, so no bug todo.
- On the SDK `gate`: keep it in the test harness only, as proposed; the host is the authority anyway.
- The effects are one flat list and an unknown extension is dropped alone (ADR 0016); do this before 01M8MKD59K (which counts this as one of its producers).

Found by Opus in the review of 2026-11-29 (simplification).
