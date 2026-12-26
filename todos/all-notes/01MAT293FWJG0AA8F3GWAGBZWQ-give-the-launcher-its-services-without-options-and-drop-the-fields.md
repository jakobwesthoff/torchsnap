---
title: "Give the launcher its services without options and drop the fields nothing reads"
kind: refactor
component: ui
origin: review
tags: [cleanup, simplification]
---
# Give the launcher its services without options and drop the fields nothing reads

The launcher window holds two of its models as `Option`, although one is always there and the other is missing only in tests. A few fields and return types beside them say something that is never true either. This comes from the cleanup review of 2026-12-26. Two reviewers found it independently. It was read in the code and not tried.

## What is there now

In `crates/torchsnap-app/src/windows/launcher/`:

- `session.rs` keeps the global `LauncherWindow` with `port`, `jobs`, `hero_icons`, `session`, `settings` and `gadgets: Option<Entity<GadgetsModel>>`. `LauncherWindow::new` takes all but the gadgets, and `with_gadgets` adds them.
- `Launcher::new` in `mod.rs` reads the global with `try_global` three times, for the gadgets, the session and the settings, and then calls `session::session(cx)`, which panics without the global. So `Launcher.session` is an `Option` that is never `None`. `refresh_notice`, `refresh_recovery`, `refresh_save_failure`, `dismiss_notice` and the closures in `notice_bar.rs` still handle that case.
- `gadgets` is `None` only in tests that do not look at the notice.
- `hero_icons` is stored and read nowhere.
- `Launcher::new` registers two `cx.on_release` closures one after the other.
- The doc of `session.rs` ends with "TODO: a window-scoped `LauncherModel` (F6)", which names a finding nobody can look up.

Smaller leftovers of the same kind:

- `ConfirmTarget::ViewActionable` in `confirm.rs` has a field `key`. `run_view_action` writes it, and every match in the product skips it with `..`.
- `convert_message` in `adapters/launcher.rs` returns an `Option` that is never `None`.
- `go_back` and `return_to_bottom` in `view_stack.rs` hold the same four steps to restore a level of results: write the field, set the search activation, start the search, set the remembered row.

## Why it is a problem

A reader has to work out what the launcher does without a session, and the answer is that this cannot happen. Each new use of a model copies the guard.

## Target shape

- `LauncherWindow::new(port, session, settings, gadgets)`, with every field required. `with_gadgets` and `hero_icons` go.
- `Launcher::new` reads the global once and clones what it needs. `Launcher.session` and `Launcher.gadgets` are plain entities.
- One `on_release` closure.
- `ConfirmTarget::ViewActionable` without `key`, `convert_message` without the `Option`, and one `restore_results(query, row, activation, ..)` in `view_stack.rs`.
- The TODO line goes. The open question it stands for is in the todo linked below.

## What to watch out for

- About 29 test sites call `LauncherWindow::new`, most of them in `tests.rs` and `screenshots.rs`. Give the tests one helper that builds the global with an empty gadgets model, so that the next change of the signature touches one place.
- `LauncherWindow` is a misleading name, since it holds the window's services and not the window. Every site changes anyway, so this is the moment to call it `LauncherServices`. Optional.
- The two release closures run in the order they were registered. Keep that order inside the one closure.

## Tests and done

The launcher's tests hold the behaviour, and no new behaviour appears. It is done when `rg "try_global::<.*LauncherWindow" crates/torchsnap-app/src/windows/launcher/mod.rs` finds nothing and no `if let Some(session)` guard is left.

## Against it

It changes no behaviour and touches many test lines. Without the test helper the diff is mostly noise.

Effort: small.

## Relations

- Relates to: [Write the app's start order as one function instead of a trait with a recording fake](01M8MK5ZAKEJMWW2JK0SK9NE40-write-the-apps-start-order-as-one-function-instead-of-a-trait-with-a.md), whose one struct of all models would leave only the port and the jobs in this global. Either order works.
- Relates to: [Move the windows state and repeated patterns into shared models and components](01M8755VZ3A4HH7TKYNN7JTA7V-move-the-windows-state-and-repeated-patterns-into-shared-models-and.md), which lists the order of all cuts in the launcher. This is the first.
