---
title: "Clipboard gadget misses text copied in the Zen browser"
kind: bug
component: gadgets
origin: incident
tags: [macos]
---
# Clipboard gadget misses text copied in the Zen browser

Seen on 2026-11-26 on macOS: text selected on
a web page in the Zen browser (Firefox-based) and copied with Cmd-C never
shows up in the clipboard history. The pasteboard holds it, since pasting
into a terminal or Neovim gives the plain text. Other browsers were not
tried, and it is not known whether release 0.16 does the same.

## Problem

Observed in real use, not reproduced or traced yet (2026-11-26). A browser
copy puts several types on the pasteboard besides text (HTML, and
Firefox adds types of its own), so the mix of types is the first
suspect. Places where a copy can be dropped:

- `crates/torchsnap-clipboard`: a change with `own_write` or `concealed`
  is not read (`reads_content` in `src/marks.rs`).
  `ClipboardWatchService`
  (`crates/torchsnap-gadget-services/src/clipboard_watch.rs`) drops an
  own write without a log line and a concealed copy with the Debug record
  "Passed over a clipboard copy marked as secret". Both marks are
  type checks in `src/macos/marks.rs`:
  `app.torchsnap.clipboard-self-write` and
  `org.nspasteboard.ConcealedType`. If the browser sets the concealed
  type on an ordinary copy, the entry is dropped.
- `crates/torchsnap-clipboard/src/macos/clipboard.rs`, `watch_loop`: reads
  text, HTML, RTF, files and image through `clipboard-rs`. A change none
  of whose formats could be read is dropped with a debug log line.
- The watch service writes the Debug record "Noticed a clipboard copy",
  with the formats and the size, for a copy it hands on, and "Passed over
  a clipboard copy: it has no format a gadget can take" for one it can't.
- The gadget logs a warning when storing fails
  (`record_waiting_copies` in
  `gadgets/app-torchsnap-clipboard-manager/src/lib.rs`), so the app log
  of a failing copy tells this case apart from the two above.

The bug was seen with an earlier clipboard watcher; whether the watch
of `torchsnap-clipboard` and the gadget still miss the copy has not been tried.

The release 0.16 (Tauri) has the same concealed-type filter
(`src-tauri/src/platform/macos/clipboard.rs` at tag `v0.16.0`).

## Impact

Text copied from web pages in that browser is missing from the history.

## Suggested fix

First copy such a text with the log level at Debug, or with the
developer console open, and see which of the records above appears, if
any. Then find out what the pasteboard holds after the copy: list
`NSPasteboard.generalPasteboard.types` (or use a pasteboard viewer) right
after copying from Zen, and compare with Safari or Chrome. Then check the
release on the same page. With the cause known, fix the filter or the
read, and cover the case with a watcher test.
