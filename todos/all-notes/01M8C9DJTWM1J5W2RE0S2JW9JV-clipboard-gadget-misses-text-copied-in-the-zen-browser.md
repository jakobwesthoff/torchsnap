---
title: "Clipboard gadget misses text copied in the Zen browser"
kind: bug
component: gadgets
origin: incident
tags: [macos]
---
# Clipboard gadget misses text copied in the Zen browser

Jakob saw it on 2026-11-26 on the Mac with the rewrite: text selected on
a web page in the Zen browser (Firefox-based) and copied with Cmd-C never
shows up in the clipboard history. The pasteboard holds it, since pasting
into a terminal or Neovim gives the plain text. Other browsers were not
tried, and it is not known whether the release version (`main`) does the
same.

## Problem

Observed in real use, not reproduced or traced yet (2026-11-26). A browser
copy puts several types on the pasteboard besides text (HTML, and
Firefox adds types of its own), so the mix of types is the first
suspect. Places in the rewrite where a change can be dropped:

- `crates/torchsnap-builtin-gadgets/src/clipboard/watcher.rs`,
  `WatcherHandler::on_clipboard_change`: the change is skipped when
  `is_sensitive()` or `is_self_written()` answers yes. Both are type
  checks in `crates/torchsnap-app/src/adapters/system.rs`
  (`PasteboardMarks`): `org.nspasteboard.ConcealedType` and
  `app.torchsnap.clipboard-self-write`. If the browser sets the concealed
  type on an ordinary copy, the entry is dropped without a log line.
- `crates/torchsnap-builtin-gadgets/src/clipboard/formats.rs`,
  `extract_all_formats`: reads text, HTML, RTF, files and image through
  `clipboard-rs`. A format whose read fails is left out silently. Only
  when nothing is captured is the change dropped, also without a log
  line.
- `process_clipboard_change` logs a warning when storing fails, so the
  app log of a failing copy tells this case apart from the two above.

The release 0.16 (Tauri) has the same concealed-type filter
(`src-tauri/src/platform/macos/clipboard.rs` at tag `v0.16.0`; the
file is gone from the rewrite).

## Impact

Text copied from web pages in that browser is missing from the history.

## Suggested fix

First find out what the pasteboard holds after such a copy: list
`NSPasteboard.generalPasteboard.types` (or use a pasteboard viewer) right
after copying from Zen, and compare with Safari or Chrome. Then check the
release on the same page. With the cause known, fix the filter or the
read, add a debug log line for every change the watcher drops and why,
and cover the case with a watcher test.
