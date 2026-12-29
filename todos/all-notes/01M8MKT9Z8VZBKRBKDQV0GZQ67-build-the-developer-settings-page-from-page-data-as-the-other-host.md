---
title: "Build the Developer settings page from page data as the other host pages are"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification]
---
# Build the Developer settings page from page data as the other host pages are

The settings window builds a page in one of two ways. Appearance, Frecency and Website metadata are data: a `SettingsPage` of sections and items that `PageView` draws, the same way a gadget's page is drawn (ADR 15 at HEAD, "Settings pages are data"). General, Gadgets and Developer are hand-written views. For Developer the hand-written form holds nothing the data form lacks: a choice, a button, a line of text and two switches, in 288 lines with a host trait, a global to swap it in tests and a view entity of its own.

## Finding

- `crates/torchsnap-app/src/windows/settings/pages/developer.rs` (288 lines, tests 369 on 2026-12-05): `DeveloperHost` with one method (`log_file`), `AppHost`, `Wiring` as a global and `install_host` (lines 43 to 75), `Services`, the `Developer` entity with a settings observer, `flag_row`, and a `render` that builds a `Select` for the log level, a "Show in Finder" button, the path as text and two `SwitchRow`s by hand.
- The data form: `pages/host_pages.rs` (`appearance`, `frecency`, `website_metadata`, lines 215 to 340) with `Item::Choice`, `Item::Toggle`, notes, stats and actions from `gadgets/gadget-manifest/src/page.rs`, drawn by `page_view.rs` through a `PageSource` (`sources/host.rs`), whose `HostCalls` already serves stats and actions for the host's own pages (`MaintenanceCalls`).
- What Developer needs, item by item: log level is a `Choice` on `LogFileLevel`; Control API and Developer console are `Toggle`s; "Show in Finder" is an action; the path line is a note or a one-line stats item.

## Why it is worth less than it costs

The hand-written page exists because it was built before, or beside, the data form. It gives the page nothing a user sees. It costs a second way to write a settings row (the labels, selectors and accessibility of a switch row are spelled out again), a test seam of its own (`DeveloperHost` and `Wiring`, used by `screenshots.rs` and the page's tests), and 369 lines of tests that repeat what `page_view/tests.rs` already proves for toggles and choices.

## Proposal

`HostPage::Developer` in `host_pages.rs`: two sections of items, with "Show in Finder" as an action of `HostCalls::run` and the log file's path as a note built when the page is made. `developer.rs` and its tests shrink to the page's data and one test of the action. The route in `routes.rs` calls `host_pages::page_view`.

The General page is the same question at a larger size: four of its rows are plain toggles and a choice, while the shortcut recorder, launch at login (a platform model, not a setting), Show in Dock (a setting with a side effect) and the emblem are not. `PageView` already takes a shortcut renderer and a link opener. Whether General becomes data with two custom items, or stays hand-written as the one page that is special, is the second decision; I would do Developer first and judge by how it reads.

General has the same test seam as Developer, whichever form its page takes (2026-12-26): the trait `GeneralHost` (`build_info`, `check_for_updates`, `show_welcome`), `AppHost`, the global `Wiring` and `install_host` in `pages/general.rs`. Its comment gives as the reason that the welcome and update windows could land later. They have landed. Only `screenshots.rs` and `docs_gallery.rs` call `install_host`, to show a fixed version and commit. The tests of `AppHost` already observe the update model and the window registry directly. A `BuildInfo` value in the page's `Services`, which the screenshots can replace, is enough, and the two calls become direct calls. Decide `DeveloperHost` and `GeneralHost` together.

What it loses: the Developer page's exact layout (the select's fixed width of 160 points, the path under the button) becomes whatever `PageView` gives a choice and a note. Reference pictures of the page change.

## Effort and risk

Small for Developer. Check that a `Choice` can store the `FileLevel` values as the setting expects them (the hand-written page maps labels to levels), and that an action can be disabled when a debug build has no log file, or shows its failure as a note.

## To assess

- Is the rule "every settings page that only edits settings is data" wanted? Then Gadgets stays hand-written (it is a list with installs), General is a judgement call, Developer moves.

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds. `HostCalls::run` takes only an action name, so the log file's path and the disabled state need a new input. The log level row stays on this page (Jakob, asqr round 96, 2026-11-30: the log file level setting is kept).

## Relations

- Relates to: [Move the windows state and repeated patterns into shared models and components](01M8755VZ3A4HH7TKYNN7JTA7V-move-the-windows-state-and-repeated-patterns-into-shared-models-and.md), whose remaining list names the General and Developer pages together
