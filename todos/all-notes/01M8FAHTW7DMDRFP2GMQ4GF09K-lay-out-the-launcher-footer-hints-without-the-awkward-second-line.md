---
title: "Lay out the launcher footer hints without the awkward second line"
kind: improvement
component: ui
origin: request
tags: [ux, gpui-rewrite]
---
# Lay out the launcher footer hints without the awkward second line

When the selected entry has more hints than fit on one line, the launcher
footer puts the primary hint alone on the first line and the other hints
right-aligned on a second line. That reads as broken. Seen on 2026-11-27 in
the references `launcher-light.png` and `launcher-dark.png` (macOS and
Linux alike); the stale macOS references show the same layout.

## How it works today

- `hints_bar` in `crates/torchsnap-ui/src/layout/hint_bar.rs` lays out
  the primary hint on the left and a right-aligned group of the other
  hints, both in a wrapping flex row. When the two do not fit side by
  side, the group moves onto a second line, and a group wider than the bar
  wraps hint by hint. `HintBar::MAX_HEIGHT` reserves two lines, and
  `LauncherFooter::MAX_HEIGHT`
  (`crates/torchsnap-app/src/shared/launcher_parts/launcher_footer.rs`)
  passes that room on to the launcher card.
- The screenshot fixture (`fixture_entries` in
  `crates/torchsnap-app/src/windows/launcher/screenshots.rs`) gives every
  entry all six slots without labels. `action_label` in
  `crates/torchsnap-app/src/shared/launcher_parts/slots.rs` falls back to
  the entry title for an unlabelled primary and secondary action, so the
  footer shows "Safari" twice: once for Return, once for Command-Return.

## To decide

A layout that keeps the hints readable when they do not fit on one line,
chosen from comparison pictures, light and dark, with a few and with all
six hints. Candidates to draw:

1. One line only: the primary hint and as many others as fit, the rest
   behind one more hint that lists them.
2. One line with shorter labels or keys only for the slots with a fixed
   meaning (copy, reveal, delete, settings).
3. Two lines that both start on the left, so the second line reads as a
   continuation.

Separately: whether an unlabelled secondary action should fall back to the
entry title at all, since it then repeats the primary hint's label.

## A third line is cut off (found 2026-12-01)

The review of the new macOS references (`design/mac-refs-18f8930f/review.md` in the logbook, sheet `review/sheet-025.png`) found that the story `hint-bar-wrapped` (`crates/torchsnap-ui`) differs between the platforms: on the Mac the hints fit on two lines (Return Open Safari; then Copy, Reveal in Finder, Open settings, left-aligned), on Linux the second line holds Copy and Reveal in Finder pushed to the right and "Open settings" falls onto a third line that the bar's `MAX_HEIGHT` (two lines, `crates/torchsnap-ui/src/layout/hint_bar.rs`) cuts off. The key caps with Command and Option symbols are about 3 px wider on Linux (another fallback font for U+2318 and U+2325), which is enough to need the third line. So whenever the hints need a third line, the bar drops hints without saying so, on either platform; the Linux reference has recorded that broken state. The fix of this todo should cover it: never cut a hint in half, and decide what happens to hints that do not fit.

## Stopgap in place (2026-12-01)

Jakob, asqr round 103: until the layout is decided, the bar grows by every line its hints need (`5ac85c39`: `max_h` and `overflow_hidden` removed from `hints_bar`; test `hints_on_a_third_line_stay_inside_the_bar`). Side effect, read in the code, not seen in a picture: in list mode the window reserves two footer lines (`LauncherFooter::MAX_HEIGHT` in `page_rows`), so a third line makes the card about 24 pt taller than that and it reaches into the 64 pt shadow pad below the card; in view mode the view's content gives up the room. The layout this todo decides replaces the stopgap; comparison pictures of the three candidates are being rendered.

## Decided: one line, the rest behind "… N more" (2026-12-01)

Jakob, asqr round 117, after comparison pictures of the three candidates (Linux logbook `design/round-103/pictures-hints-keycaps/hints-*`; prototype diffs `hints-1.diff` to `hints-3.diff` there, against `c79732e5`, before the stopgap): **candidate 1**, one line with the primary hint and as many others as fit, the rest behind one more hint "… N more". How the hidden hints are reached (asqr round 120): a **popover** on "… N more" (hover or click) lists the hidden hints with key and label as in the bar, and a click on one runs it; their keys keep working anyway. No action palette (ADR 9's Cmd+K list stays unbuilt). Jakob's note: the popover can only show inside the launcher's window, so it opens upwards over the card above the footer and must fit the card's height (cut the list or scroll it, never draw outside the window). The prototype measures each hint with `scroll::columns::widest` and needs the bar's width (`HintBar::within(width)`, the launcher passing `CARD_WIDTH`); a real implementation should measure the element instead of that estimate. Key caps with a symbol are set in Inter since 2026-12-01, so the widths are measured with the final font; on Linux `hint-bar-wrapped` still needs three lines with Inter. Once built, the stopgap's growing bar is no longer needed for the footer.

## Build plan approved (asqr round 131, 2026-12-01)

The plan (Linux logbook `design/footer-hints/plan.md`): a canvas in the bar measures the line in its own prepaint (no estimate, no width passed in); the existing `Popover` gains `within(area)` (stays inside the card) and `on_leave` (closes when the pointer leaves trigger and list); `HintAction` and `HintItem.action` let a hidden hint's row run the same GPUI action as its key; `RunSlot` gets a handler; `HintBar::MAX_HEIGHT` and `LauncherFooter::MAX_HEIGHT` go, the window keeps room for one footer line. Jakob's answers: Escape keeps its meaning while the list is open (it closes on pointer leave or a click outside); the list opens on hover at once ("mach das was weniger neuen code braucht"); the visible hints in the bar stay unclickable for now (own todo, filed the same day). Lead's technical decisions: the hidden Scroll row scrolls down on a click, an ADR amending ADR 9 is written, the story "wrapped" becomes "more".

## Relations

- Relates to: [Give gadget views actions of their own in the footer](01M85WCRF6QN5KDEGX6H0GDN4V-give-gadget-views-actions-of-their-own-in-the-footer.md)
