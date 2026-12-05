---
title: "Run settings actions and stats through the Gadget trait instead of messaging"
kind: refactor
component: gadget-sdk
status: blocked
origin: discussion
tags: [gpui-rewrite, api-design, migration]
---
# Run settings actions and stats through the Gadget trait instead of messaging

Step R2 of the gadget UI and API plan. The settings page's `stats` and `action` items reach a gadget today as `messaging.handle-message` calls with a method name such as `settings_stats`. This step routes them to the `Gadget` trait of R1: an `action` item arrives as `GadgetEvent::SettingsAction(message)` in `Gadget::update`, a `stats` item asks `Gadget::stats(message)`. Settings stay data (Q30): the manifest items are unchanged and their `message` value is the id. With this step the views of U4 to U7 never see `messaging`, and R6 can remove it. Architecture: `plans/gadget-ui2/architecture.md in the GPUI rewrite logbook`, sections 11.3 and 14.2 (R2).

## Scope

- SDK, `gadgets/gadget-sdk/src/messaging.rs` and `settings_page.rs`: until R3 the SDK maps today's `handle-message` calls for `settings_*` methods onto `Gadget::stats(item)` and `GadgetEvent::SettingsAction(message)`. From R3 the host calls the `gadget-events` export instead (its `settings-action(string)` event and `stats` function), and that mapping becomes the SDK's own.
- `Gadget::stats` returns `Result<StatsReply, String>` (11.3); `StatsReply` stays (`gadgets/gadget-sdk/src/settings_page.rs`). The default answers `Err("gadget has no statistics: <item>")`.
- A `show-message` effect from a settings action shows under its item. Today `ActionReply::message(text)` does this and a failure is the `Err` of `handle-message`; after this step a failure is a `Cmd::show_message` or an `Err` the SDK turns into the same line. How the line reaches the settings page before R3 (through the old reply) and after R3 (through the effect list of `gadget-update`) is the part to design carefully: the settings page code is `crates/torchsnap-app/src/adapters/gadgets.rs` and the host side is `handle_message` in `crates/torchsnap-core/src/gadget_host.rs` and `crates/torchsnap-core/src/wasm/bridge.rs`.
- Effects a settings action honours in this step (architecture 6.5, gadget-scope columns): `show-message` (shown under its item). `report-problem`, `refresh-search` and tasks come with R3, which builds them. `open-settings` is an honoured no-op, since the user is already in Settings. `dismiss`, `open-view`, `set-query` and `select` are dropped with a warn record naming the effect and the entry point.
- Gadgets to migrate: calculator (`settings_stats`, `settings_clear_history`, `gadgets/calculator/manifest.toml`), bangs (`settings_stats`, `settings_refresh`, `gadgets/bangs/manifest.toml`), template (`settings_stats`, `gadgets/template/manifest.toml`). Small.
- zerotier's `Messaging` impl (`forget` and its former views) is not a settings item and stays until R6.
- R1 adds a hidden interim hook `handle_message` on `Gadget` and `testing::message(method, payload)` so the messaging gadgets keep their handlers (R1 plan G2, `plans/rw-r1state-plan.md` in the GPUI rewrite logbook). This step removes the hook's `settings_*` use; the hook itself goes once zerotier's `forget` no longer needs it (R6 at the latest).

## Breaks

No. No WIT change, so no built gadget stops loading. "Breaks" here means builds from outside the repository stop loading; none exist before U7 (Q31).

## Decisions

- 2026-11-20, maintainer: no gadget views in Settings; settings stay data and are extended by a new item type when needed (Q30).
- 2026-11-20, lead: the manifest items keep their `message` value; it is the id the gadget matches on.

## Open questions

None. Architecture 14.2 lists nothing open for R2.

## Done when

- Calculator, bangs and template answer their `stats` and `action` items through `Gadget::stats` and `GadgetEvent::SettingsAction`; none implements `Messaging` for a settings item.
- Tests: SDK mapping of each `settings_*` call to the right event, an unknown item id answers the default `Err`, a `show_message` shows under its item, an `Err` reaches the user as it does today; the existing settings-page tests of core still pass.
- The settings page looks and behaves as before for the three gadgets. `just fullcycle` is green. No user-visible change, so no CHANGELOG entry.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
- Depends on: [Move gadget state into one value with a single Gadget trait](01M7V7QT1TFQRDAY6DMGVH9TNZ-move-gadget-state-into-one-value-with-a-single-gadget-trait.md)
