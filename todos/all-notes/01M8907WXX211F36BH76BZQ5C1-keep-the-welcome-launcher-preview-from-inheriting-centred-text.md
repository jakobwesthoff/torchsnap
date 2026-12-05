---
title: "Keep the welcome launcher preview from inheriting centred text"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, ux]
---
# Keep the welcome launcher preview from inheriting centred text

The first welcome page shows a launcher preview with two sample rows
(Ghostty, Google Chrome). Their title, path and the query text are
centred, so the preview does not look like the real launcher, whose
rows are left-aligned. Jakob noticed it on 2026-11-25 (asqr
01M88ZFENNXC4FTJ1MHG5MH9XY); the reference pictures show it before and
after the welcome lean-down, so it predates that.

## Problem

`crates/torchsnap-app/src/windows/welcome/preview.rs` builds the preview
from the real `ListRow` and `search_row`, but the welcome page's column
sets `.text_center()` (`windows/welcome/mod.rs`, near line 343) and the
row components do not set their own alignment, so they inherit it.
Read in the code, not reproduced in a test yet.

## Decision

Jakob, 2026-11-25: the inheritance is wrong for the entries, so the fix
belongs into the entries. `ListRow` and the search row set their own
text alignment, so no centred parent changes them; the welcome page
keeps its centred column. Red first: a visual reference of the preview
that shows left-aligned rows, and a ui test that a row inside a centred
parent stays left-aligned.
