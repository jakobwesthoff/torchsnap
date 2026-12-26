---
title: "Set the launcher's footer line through functions that know when a key clears it"
kind: refactor
component: ui
origin: review
tags: [cleanup, simplification]
---
# Set the launcher's footer line through functions that know when a key clears it

The launcher sets its footer line in about a dozen places. Four of them have to wait until the key that caused the line is handled, and repeat the same spawned task for it. This comes from the cleanup review of 2026-12-26. Two reviewers found it independently. It was read in the code and not tried.

## What is there now

Any key clears the footer line, through a keystroke observer that runs after the key's action. A line set inside the action would vanish at once. So these four spawn a task that sets it afterwards:

- the run of a result in `mod.rs`, for "Changed, press again" (`CHANGED_NOTICE`)
- `open_view_with` in `view.rs`, for a refused view
- `run_view_action` in `view.rs`, for `CHANGED_NOTICE`
- `open_view_link` in `view.rs`, for `CHANGED_NOTICE`

The others assign `footer_line` directly. The text `"{name}: {text}"` for a gadget's message is formatted in several of them.

## Why it is a problem

Whoever adds a line has to know about the observer. If they do not, the line never shows, and nothing says why.

## Target shape

Next to `FooterLine` in `mod.rs`:

- `show_footer(line, cx)` sets the line now.
- `show_footer_after_key(line, cx)` sets it once the current key is handled. Its comment is the only place that explains the observer.
- `refuse_changed(cx)` shows `CHANGED_NOTICE` after the key.
- `FooterLine::from_gadget(name, text)` builds the text with the gadget's name.

## What to watch out for

The task ignores a window that closed in the meantime (`ignore_released`). Keep that. Do not send every line through the task: a line that comes from a gadget's message is not tied to a key and would only come later.

## Tests and done

The tests in `view_session_tests.rs`, `inline_tests.rs` and `tests.rs` that expect "Changed, press again" hold the behaviour. It is done when `footer_line = Some(` appears only in these functions and in tests.

## Against it

Four copies of six lines are bearable. The reason to do it is the hidden rule, not the line count.

Effort: small.

## Relations

- Relates to: [Let the launcher hand its footer to the hint bar without the wrapper types in between](01M8MKVKPB3BWZ7MTC74X5MQA7-let-the-launcher-hand-its-footer-to-the-hint-bar-without-the-wrapper.md). That todo changes how the line is drawn, this one how it is set. Do both in one go.
- Relates to: [Move the windows state and repeated patterns into shared models and components](01M8755VZ3A4HH7TKYNN7JTA7V-move-the-windows-state-and-repeated-patterns-into-shared-models-and.md), which lists the order of all cuts in the launcher.
