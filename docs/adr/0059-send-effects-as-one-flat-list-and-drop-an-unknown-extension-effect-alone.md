# 59. Send effects as one flat list and drop an unknown extension effect alone

Date: 2026-12-03

## Status

Accepted

Amends [16. Give the gadget API its shape, schedule gadget work from the manifest and name the manifest ids and permissions](0016-give-the-gadget-api-its-shape-schedule-gadget-work-from-the-manifest-and-name-the-manifest-ids-and-permissions.md)

Amends [26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages](0026-version-the-gadget-api-in-lockstep-declare-it-in-the-manifest-and-evolve-the-interfaces-additively-in-two-packages.md)

## Context

A gadget's effects crossed WIT as one list per command, `list<list<effect>>`. One rule read the grouping: a command that held an `extension` the host does not know was dropped with every effect in it, unless the extension's args carried `optional: flag(true)`. A gadget whose action "copy and close" returned `copy` and `dismiss` lost both when a third effect in the same command was a future `notify`.

The host knows no extension kind. The manifest's `api` check runs a gadget only on the host's own `major.minor` (ADR 56), so every effect a loaded gadget's API defines is one the host knows. An unknown extension can only come from a gadget that uses more than its declared API has. For that case the code kept a nested wire shape, a second axis in `Cmd`, the `optional` convention, special cases in the SDK's settings-action and view code, a replay of the rule in the test harness and a per-kind count with two limits in the host.

## Decision

Both answers that carry effects, `view-update` and `gadget-update`, hold `effects: list<effect>`. `Cmd` holds a flat `Vec<Effect>`. `Cmd::batch` appends the effects of its commands in order.

The `extension` case stays in the WIT variants as the place where effects grow after 1.0 (ADR 26). The host drops each `extension` effect on its own and keeps the other effects of the answer. One call writes one warn record on the target `gadget.effect` with the count of dropped effects and the first kind, cut to 64 bytes. The `optional` flag has no meaning any more. `Effect::required_extension`, `Cmd::from_groups`, `Cmd::effect_groups` and `Cmd::retain_commands` are removed.

The SDK's test harness drops an extension the same way and writes a warn record per effect. The SDK keeps its private extension kinds for a view's messages to its gadget (`torchsnap.sdk.to-gadget` and its reply) and takes them out of the flat list before the effects cross WIT.

## Consequences

- The WIT change belongs to the unreleased 0.12. The released copy in `gadgets/released-api` is 0.10, so the change is a hard cut across minors that needs no accepted break (ADR 26). Every gadget and test fixture is rebuilt, and no gadget source changes.
- A gadget that asks for several effects in one command no longer loses them all because one is unknown. The rule "a command is dropped with every effect in it" is gone from the gadget guide.
- A future gadget cannot make a host drop "these effects together or not at all". By ADR 56 such a gadget does not load on an older host.
