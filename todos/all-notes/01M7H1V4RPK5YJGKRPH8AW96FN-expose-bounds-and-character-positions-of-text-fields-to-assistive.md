---
title: "Expose bounds and character positions of text fields to assistive technology"
kind: improvement
component: ui
impact: low
origin: review
tags: [accessibility, gpui-rewrite]
---
# Expose bounds and character positions of text fields to assistive technology

The launcher query field, the console filter and the settings text and number fields expose their text, the caret, the selection and the placeholder to assistive technology since commit 8e2c08b5, but not where the text is on screen. The field node gets one synthetic `Role::TextRun` child with the whole text and per-grapheme lengths (`crates/torchsnap-ui/src/text/text_field.rs`), built only while assistive technology is active.

## Problem

AccessKit treats bounds, character positions, character widths and word starts of a text run as optional, and the field leaves them out. The VoiceOver cursor box and the macOS magnifier therefore do not follow the caret, and the highlight cursor does not track it. A masked field exposes none of this on purpose.

## Suggested fix

Report the run's bounds and the position and width of each character from the shaped line the field already holds for painting, and word starts from the grapheme boundaries. Check with VoiceOver, the magnifier following the caret and the Accessibility Inspector.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
