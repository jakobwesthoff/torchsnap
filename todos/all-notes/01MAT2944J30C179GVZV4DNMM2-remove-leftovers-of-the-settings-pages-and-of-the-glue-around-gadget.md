---
title: "Remove leftovers of the settings pages and of the glue around gadget views"
kind: refactor
component: ui
origin: review
tags: [cleanup, simplification]
---
# Remove leftovers of the settings pages and of the glue around gadget views

Four small things that one person can do in one go, each as its own commit. They come from the cleanup review of 2026-12-26. Two reviewers found the first three independently, one found the last. They were read in the code and not tried.

## The list

- **`page_view` in `windows/settings/sources/gadget.rs` has no caller.** The live copy is written out in `render` of `pages/gadget.rs`, which also passes the shortcut renderer. The function is `pub`, so the compiler does not report it. Delete it.
- **Two functions named `stats_tree`.** One is private in `pages/host_pages.rs` and takes `Vec<Line>`. The other is in `page_view.rs`, takes `StatLine`s and is compiled only for tests and `test-support`. Keep one in `page_view.rs`, without the `cfg`, over pairs of label and value.
- **`set_disabled` always redraws.** `ShortcutRecorder::set_disabled` and `TextField::set_disabled` in `torchsnap-ui` call `cx.notify()` even when nothing changed. So `shortcut_renderer` in `pages/gadget.rs` keeps an extra keyed state `"{id}-disabled"`, and `page_view.rs` compares before it calls. Return early in both methods when the value is the same, and remove both guards. Each method gets a test that a second call with the same value does not notify.
- **Two kinds of path for the same node.** A gadget view's nodes have a path of the renderer and a path of the UI tree, which is the first without a prefix. The conversion is written in `ViewKeyboard::ui_tree_path`, `ViewOwner::ui_tree_path`, `ViewKeyboard::settle` and `document` in the launcher's `inline_owner.rs`. `ViewHandler::activate` and `point` get the renderer's path, `dismiss_overlay` and `open_link` the other, and the trait does not say so. The settings page's `open_view_link` converts once more. That works for its two callers, one of which passes a converted path already, only because the conversion leaves such a path alone. Write one shared function, say on the trait which path each method gets, and convert in the settings page's `run_view_selection` as the launcher does.

## What to watch out for

- `ShortcutRecorder::set_disabled(true)` also ends a running recording. A disabled recorder cannot start one, so the early return skips nothing.
- A type of its own for one of the two paths was considered. Nothing is broken today, and it would add conversions at every port, so a comment and one function are enough.

## Tests and done

The tests of the settings pages, of the two controls and of links in settings views hold the behaviour. It is done when each of the four is gone.

Effort: small.

## Relations

- Relates to: [Build the Developer settings page from page data as the other host pages are](01M8MKT9Z8VZBKRBKDQV0GZQ67-build-the-developer-settings-page-from-page-data-as-the-other-host.md), which works on `host_pages.rs` and `page_view.rs` too. Do this one first.
