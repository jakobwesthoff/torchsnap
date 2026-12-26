---
title: "Show a gadget's state the same way in the list and on its page in Settings"
kind: improvement
component: ui
status: needs-discussion
origin: review
tags: [cleanup, simplification, ux]
---
# Show a gadget's state the same way in the list and on its page in Settings

Settings show what is wrong with a gadget in two places, the list of gadgets and the gadget's own page. Each has its own code for it, and the two tell the user different things. This comes from the cleanup review of 2026-12-26. Two reviewers found it independently. It was read in the code and not tried.

## What the user sees today

| State | List of gadgets | The gadget's page |
| --- | --- | --- |
| The start failed and the gadget also reported a problem | both cards | only the failed start, or only "Retrying <name>..." |
| A note of the host: a picture hangs, a given-up SQL statement still runs, a call is slow | one card per note, also while the gadget is off or crashed | nothing |
| A change waits for a restart, such as "Removed on restart" | the text, and dimmed cards | a disabled switch without a reason |
| The start failed and the removal waits for a restart | the card without Retry | the card with Retry (reported as a bug of its own on 2026-12-26) |
| The gadget is not loaded | no cards | the page does not check it |

Both show the same words for a failed start, a retry, a crash and a reported problem, and both hide a crash note while the gadget is on. Uninstall, version, source and permissions are only in the list, and prefixes and settings only on the page. That is a sensible division and not part of this.

## Where it is

- List: `failure_card`, `crash_card`, `problem_card`, `host_note_cards`, `is_switch_disabled` and the switch in `render_row`, all in `crates/torchsnap-app/src/windows/settings/pages/gadgets.rs`.
- Page: `Settings::start_failure` in `windows/settings/mod.rs` and the switch in `render` of `pages/gadget.rs`.

The host notes came with `074b804ef` (2026-12-05), which changed only the list. No comment or ADR says that the page leaves them out on purpose. ADR 12 speaks of a banner on the gadget's Settings page, ADR 44 of text under the gadget's switch, ADR 45 of a note on the gadget's card. None of them compares the two places.

## Why it is a problem

Somebody who opens the page of a gadget whose pictures are missing finds no reason there, although the host knows it. Each new kind of note has to be added twice, and the last one was not.

## Target shape

A module `windows/settings/gadget_state.rs`:

```rust
enum GadgetNotice {
    Retrying,
    Failed { reason: String, retry: bool },
    Crashed(String),
    Problem(String),
    HostNote(String),
}

fn notices(id: &GadgetId, gadgets: &GadgetsModel, pending: Option<PendingKind>) -> Vec<GadgetNotice>
fn banner(id: &GadgetId, notice: &GadgetNotice, ..) -> Banner
fn enable_switch(id: &GadgetId, ..) -> Switch
```

`notices` is plain data and can be tested without a window. The list and the page both draw what it returns. The lookup of a gadget's name by its id, repeated in `mod.rs`, `pages/gadget.rs` and twice in the gadgets model, becomes `GadgetsModel::name_of(id)`.

## To decide

1. **The page shows every notice, as the list does.** The price is a taller top of the page in the rare case of several notices.
2. **The page shows only the first notice.** The top stays short, and a host note behind a reported problem stays hidden.
3. **Leave the two as they are.** No work, and the next kind of note is forgotten on one side again.

I recommend 1. The page is where somebody looks for the reason, and several notices at once are rare.

Also to decide: whether the page says which change waits for a restart. I recommend yes, with the text the list uses, since a switch that cannot be used should say why.

## What to watch out for

- The element ids differ (`start-failure`, `crash` and `problem` on the page, with the gadget's id added in the list). Accessibility and tests use them.
- The page draws its banner in the scroll area above the page. Several banners need the same gap as in the list.
- The screenshots `settings_gadget_page_problem`, `settings_gadget_page_crash`, `settings_gadgets_problem`, `settings_gadgets_crash` and `settings_retrying` cover the drawing. A new one shows a page with a host note.

## Tests and done

The banner tests in `windows/settings/tests.rs` and the card tests in `pages/gadgets_tests.rs` hold the behaviour. It is done when both places call `notices` and the table above has no difference left that nobody chose.

Effort: medium.

## Relations

- Relates to: [Keep what is wrong with a gadget in one status record instead of four stores](01M8MJPCFXNRKS3M85B8YX2A81-keep-what-is-wrong-with-a-gadget-in-one-status-record-instead-of-four.md), the same subject on the host's side. Either order works.
