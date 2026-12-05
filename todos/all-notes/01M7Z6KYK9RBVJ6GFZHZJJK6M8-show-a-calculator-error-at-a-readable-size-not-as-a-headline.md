---
title: "Show a calculator error at a readable size, not as a headline"
kind: bug
component: ui
impact: high
origin: request
tags: [gpui-rewrite, ux]
---
# Show a calculator error at a readable size, not as a headline

In the calculator's view behind `=` (and the inline view in the result list), an error such as `=s` shows as a huge red headline: "Variable identifier is not bound to anything by context: "s"." in roughly 30 pt bold red over two lines, with the query "s" in small grey below. Jakob, 2026-11-21, with a screenshot: far too big and hard to read, especially compared with the released app, where the error was a normal-sized line.

## Where it comes from

`gadgets/calculator/src/lib.rs`, `view()` (rw-u5core at 8599ca44, about line 413): an error is `ui::inline("error", message, ui::content::error(message, query))`. `ui::content::error` is the model crate's error content, which the launcher draws in the inline view's answer style: the large text meant for a result like "4", in the error colour. A long engine message in that style wraps into a headline.

## What it should be

An error reads like a sentence, not like an answer: body or caption size, regular weight, a colour with enough contrast (the warning tone of inline text already fails contrast on the light theme: todo `01M7YQJMWW0AYT5883NPWQYAYM-fix-the-code-view-line-count-and-the-warning-tone-of-inline-text.md`), with the query or a short label as context. Compare with the released app's calculator error on `main` (`src/` of the Tauri app) and match its size and weight, then show Jakob a before/after screenshot.

Decide where the fix belongs: the host's drawing of `content::error` (every gadget's error inline gets it) rather than only the calculator, unless the model crate's error content is meant to be large.

## Relations

- Relates to: [Fix the code view line count and the warning tone of inline text](01M7YQJMWW0AYT5883NPWQYAYM-fix-the-code-view-line-count-and-the-warning-tone-of-inline-text.md)
