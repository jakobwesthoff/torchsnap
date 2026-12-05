---
title: "Let the tray run the app's actions instead of a second command table with its own handlers"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification]
---
# Let the tray run the app's actions instead of a second command table with its own handlers

The app's commands (open the launcher, the settings, the console, check for updates, quit) are GPUI actions with handlers in `actions.rs`. The tray menu has its own table for the same commands: string ids, a `TrayAction` enum, a mapping from id to enum, and a `run` function that repeats what the action handlers do. The Dock menu and the menu bar have a third enum, `dock::Command`, that maps onto the GPUI actions. One table of commands, each naming its GPUI action, serves all three menus.

## Finding

- `crates/torchsnap-app/src/actions.rs`: `actions!(app, [Quit, CloseWindow, Minimize, OpenLauncher, OpenSettings, ShowAbout, OpenConsole, CheckForUpdates, ..])` and their handlers in `init` (lines 47 to 98).
- `crates/torchsnap-app/src/tray.rs`: the ids `OPEN_LAUNCHER`, `CHECK_UPDATES`, `SETTINGS`, `DEVELOPER_TOOLS`, `QUIT` (39 to 43), `enum TrayAction` (46 to 53), `action_for` (95 to 104), and `run` (283 to 294), which calls `registry::open(..)`, `update::check_for_updates` and `app_state::quit` itself. The two copies take different routes to the same call: the tray's "Open Launcher" goes through `registry::open(OpenRequest::Launcher)`, the action through `launcher_control(cx).show`, which is `session::show` and calls `registry::open` too.
- `crates/torchsnap-app/src/dock.rs`: `enum Command` with 17 variants and `Command::action` mapping each to a boxed GPUI action (34 to 76), `Entry`, `Section`, `menu_bar`, `dock_menu` (94 to 179), which exist so the menus can be compared in tests without GPUI's `Menu` type.
- The labels are shared through constants of `tray.rs` (`OPEN_LAUNCHER_LABEL` and so on), except the Dock menu's, which repeats them without the ellipsis (`dock.rs:171-177`).

## Why it is worth less than it costs

Three spellings of "open the settings" mean a new command or a changed behaviour is edited in three places. The tray's own enum buys nothing the GPUI action does not have: an id, a handler, a test seam (`cx.dispatch_action`).

## Proposal

One list in `actions.rs` or a small `commands.rs`: per command its id, its label and its GPUI action (`fn action(&self) -> Box<dyn Action>`). The tray builds its menu from the list and handles a click with `cx.dispatch_action(command.action().as_ref())`; `TrayAction`, `action_for` and `run` go. `dock::Command` becomes that same list (the edit commands stay in `dock.rs` or join it).

What it loses: the tray no longer works without the action handlers installed (`actions::init`), which the start installs before the tray (the `keymap` step runs before `tray`).

## Effort and risk

Small. `tray_tests.rs` (464 lines) asserts on `TrayAction`; it would assert on dispatched actions. Check that a dispatched action reaches the app-level handler when no window is open (the tray's normal case): `App::dispatch_action` falls back to the global handlers.

## To assess

- Does `App::dispatch_action` reach the app-level handlers while no window is open, which is the tray's normal case? If not, the tray calls the handler functions of `actions.rs` directly, still from one table.

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Open from the todo, still unanswered by the code: whether `App::dispatch_action` reaches the app-level handlers with no window open. Check it first; if not, the tray calls the handler functions from the same list.
- Show in Dock stays (Jakob, asqr round 96, 2026-11-30), so `dock::Command` stays and this does not shrink.
