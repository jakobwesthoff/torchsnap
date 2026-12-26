---
title: "Read the tray's facts from the models as the Dock does and delete the unused tray text"
kind: refactor
component: ui
origin: review
tags: [cleanup, simplification]
---
# Read the tray's facts from the models as the Dock does and delete the unused tray text

The tray menu and the Dock menu show the same two facts, whether the developer tools are on and whether an update waits. The Dock reads both from the models in one function. The tray collects them in three places. This comes from the cleanup review of 2026-12-26. One reviewer found it. It was read in the code and not tried.

## What is there now

- `crates/torchsnap-app/src/tray.rs`: `install` builds a `TrayView` from the settings alone. `observe_settings` replaces one of its fields and `sync_update_label` the other.
- `dock.rs`: `view_from_models(settings, cx)` reads both facts.
- `UpdateModel::tray_text` in `models/update.rs`, `tray_text` in `torchsnap_updates::state` and `TRAY_CHECK_TEXT` have no caller in the product. Only `the_tray_text_follows_the_phase` and `tray_names_a_postponed_update` use them, so two tests check a text no user sees.

## Target shape

`TrayView::of(cx)` in `tray.rs` reads both facts from the models and copes with a model that is not there yet. Both observers call `sync(TrayView::of(cx), cx)`, and the Dock uses the same function. The three unused items go with their two tests, and so does the doc link on `UpdateEvent::PhaseChanged`.

## What to watch out for

The menu is created with every item shown. The remembered state has to start as that (`developer_tools: true`, no waiting update) and one `sync` has to follow. Starting with the result of `TrayView::of` would find no difference and never hide the developer tools.

## Tests and done

`developer_tools_start_hidden`, `an_offer_that_waits_at_start_labels_the_item_at_once`, `the_relabel_keeps_the_developer_tools_flag` and `another_setting_changing_makes_no_platform_call` in `tray_tests.rs`, and `dock_tests.rs`. It is done when one function reads the facts for both menus and `rg tray_text crates` finds nothing.

Effort: small.

## Relations

- Relates to: [Let the tray run the app's actions instead of a second command table with its own handlers](01M8MKNRW4GWEC18C5AH2K1B0Y-let-the-tray-run-the-apps-actions-instead-of-a-second-command-table.md), which covers the commands of the menu, not what it shows. Either order works.
