---
title: "Show the launcher's notice from one value computed from the models"
kind: refactor
component: ui
origin: review
tags: [cleanup, simplification, testing]
---
# Show the launcher's notice from one value computed from the models

The launcher copies three facts from three models into three fields and picks one of them when it draws. One function that computes the notice to show would replace the fields and the three functions that refresh them. This comes from the cleanup review of 2026-12-26. Two reviewers found it independently. It was read in the code and not tried.

## What is there now

In `crates/torchsnap-app/src/windows/launcher/`:

- `Launcher` has `notice: Option<String>` for failed and crashed gadgets, `recovery: Option<PathBuf>` for recovered settings and `save_failure: Option<SaveState>`.
- `refresh_notice`, `refresh_recovery` and `refresh_save_failure` in `mod.rs` fill them, from three observers and once each at the end of `Launcher::new`.
- `notice_row` in `notice_bar.rs` holds the order: recovery, then the failed save, then the gadgets. `notice_height` tests the three fields again.
- `refresh_notice` also writes. It removes keys of gadgets that work again from the session's dismissed notices (`set_dismissed_gadgets`). A function that reads for the window therefore changes state that outlives the window, and only while a window exists.

## Why it is a problem

A fourth notice needs a field, a refresh function, an observer, a call in `new` and a branch in two functions. The order of the notices is a rule, but it can only be tested by drawing a window.

## Target shape

In `notice_bar.rs`:

```rust
enum Notice {
    Recovery(PathBuf),
    SaveFailure(SaveState),
    Gadgets(String),
}

fn current_notice(
    session: &LauncherSession,
    settings: &SettingsModel,
    gadgets: &GadgetsModel,
) -> Option<Notice>
```

`Launcher` has one field, `notice: Option<Notice>`, and one callback that all three observers share. It computes the notice and redraws only when it changed. Removing dismissed keys moves to the `LauncherSession`, which follows the gadgets model itself, or stays where a fix of the dismissed notice has put it by then.

## What to watch out for

- `crash_noticed` in `view.rs` asks `self.notice.is_some()` and means the notice about gadgets. That field is set today even when a recovery or save notice covers it. With one field it has to ask the function for the gadgets' part, or the rule becomes "the user sees the crash". Keep today's rule and test it.
- `SaveState` changes while a save is tried again. The redraw only on a change has to stay.
- `dismiss_notice` dismisses all current problems of gadgets at once. That stays.

## Tests and done

`the_save_failure_comes_before_the_notice_of_failed_gadgets`, `the_recovery_notice_comes_before_the_save_failure` and the tests of dismissing hold the behaviour. About eight places in `tests.rs` read the three fields, and four in `view_session_tests.rs` set `launcher.notice`. The order gets tests of `current_notice` that need no window. It is done when the three fields and the three refresh functions are gone.

## Against it

The present code works and each function is short. The gain is one place for the rule and tests without a window, not many lines.

Effort: medium.

## Relations

- Relates to: [Give the launcher its services without options and drop the fields nothing reads](01MAT293FWJG0AA8F3GWAGBZWQ-give-the-launcher-its-services-without-options-and-drop-the-fields.md). Do that one first, since it removes the guards these functions carry.
- Relates to: [Move the windows state and repeated patterns into shared models and components](01M8755VZ3A4HH7TKYNN7JTA7V-move-the-windows-state-and-repeated-patterns-into-shared-models-and.md), which planned a `NoticesModel` for this. A function is enough.
- Relates to: [Keep what is wrong with a gadget in one status record instead of four stores](01M8MJPCFXNRKS3M85B8YX2A81-keep-what-is-wrong-with-a-gadget-in-one-status-record-instead-of-four.md), which changes where the gadgets' part comes from. Either order works.
