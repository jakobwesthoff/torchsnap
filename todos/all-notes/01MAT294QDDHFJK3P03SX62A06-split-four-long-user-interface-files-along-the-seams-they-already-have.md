---
title: "Split four long user interface files along the seams they already have"
kind: refactor
component: ui
impact: low
origin: review
tags: [cleanup]
---
# Split four long user interface files along the seams they already have

Four files hold parts that do not need each other and are already set apart by banners or by a neighbour that shows the pattern. Each split is a move without a change of behaviour and a commit of its own. This comes from the cleanup review of 2026-12-26. Two reviewers found the first two independently, one found the others. It was read in the code and not tried.

The maintainer's rule of 2026-11-24 applies: split a file where that makes sense for its content, never only to make it smaller.

## The files, in the order I would do them

1. **`crates/torchsnap-ui/src/primitive/collection.rs`** (929 lines). Lines 30 to 505 are arithmetic over lines and need no window. Move them to `primitive/lines.rs`. The search results may use the same arithmetic one day.
2. **`crates/torchsnap-ui/src/text/text_field.rs`** (1395 lines). Move the accessibility part (`LineMeasure`, `RunGeometry`, `text_run`, `text_selection`, `ActiveOption` and their helpers) to `text_field/a11y.rs` and `TextElement` with `Prepaint` to `text_field/element.rs`. The field with its actions stays.
3. **`crates/torchsnap-app/src/windows/settings/page_view.rs`** (1180 lines). Move fields, stats and actions to files of their own beside `page_view/view_item.rs`, which already holds one kind of item with its state and its drawing. One reviewer wanted to separate the drawing from the state instead. I prefer the split by kind, because the pattern exists and a change to one kind then touches one file.
4. **`ConsoleWindow::render`** in `crates/torchsnap-app/src/windows/console/mod.rs`, about 325 lines in one function. Cut it into `toolbar`, `records` and `footer` in the same file.

## What to watch out for

- Move first, change later, never in one commit.
- `render` of the collection is long too. Its parts share many local values, so judge it again after the move.

## Tests and done

The tests stay unchanged apart from paths. Each point is done by itself, and dropping one does not hurt the others.

## Against it

A move makes `git blame` harder to follow and disturbs every open branch on the file. If nobody works on a file soon, leave it.

Effort: medium.

## Relations

- Relates to: [Draw the search results with the list a view uses instead of a second list in the launcher](01M8MJRXH62MK9KF5P6TZDMYJQ-draw-the-search-results-with-the-list-a-view-uses-instead-of-a-second.md), which gives the collection a second user. Do point 1 before it.
- Relates to: [Give the selected item's detail to VoiceOver through the active option](01M7XKCGZERQZ6PXSEN4VGH8ZP-give-the-selected-items-detail-to-voiceover-through-the-active-option.md), which changes `ActiveOption`. Do not have both open at once.
- Relates to: [Build the Developer settings page from page data as the other host pages are](01M8MKT9Z8VZBKRBKDQV0GZQ67-build-the-developer-settings-page-from-page-data-as-the-other-host.md), which adds to `page_view.rs`. Do point 3 before it.
