---
title: "Fix the code view line count and the warning tone of inline text"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, accessibility]
---
# Fix the code view line count and the warning tone of inline text

The adversarial review of 2026-11-21 found two flaws in the UI side, verified at gpui-rewrite ca345752 (logbook `plans/night-review-ledger.md`, S2 and S3).

## Problems and agreed fixes

1. **(S2) A text ending in a newline gets a blank last row and one line too many.** `lines()` in `crates/torchsnap-ui/src/text/code_view.rs:37-38` splits at every `\n`, so "a\nb\nc\n" draws a trailing empty 20 pt row and the accessible description says "4 lines". Fix: drop one final empty segment when the text ends in `\n`; keep "" as one empty line. Tests: "a\nb\n" gives 2 rows and "2 lines"; "" gives one empty line.
2. **(S3) Inline text with the warning tone is unreadable on the light theme.** `tone_colour` in `crates/torchsnap-app/src/windows/launcher/inline_view.rs:127` draws `Tone::Warning` text in `palette.warning`, 2.13:1 on the light surface (the KNOWN_MISSES entry in colors.rs). The decision to keep that colour covers the badge, where it is a fill; the footer already sets warning text in `text_primary` and keeps the amber for the icon (hint_bar.rs:228). Fix: text nodes draw the warning tone in `text_primary`; icon nodes keep `palette.warning`; the badge stays as decided; `tones_map_to_the_palette` updated.
