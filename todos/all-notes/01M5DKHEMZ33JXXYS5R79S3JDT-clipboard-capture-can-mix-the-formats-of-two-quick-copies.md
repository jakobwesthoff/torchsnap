---
title: "Clipboard capture can mix the formats of two quick copies"
kind: bug
component: gadgets
impact: low
origin: review
tags: [concurrency]
---
# Clipboard capture can mix the formats of two quick copies

The clipboard watcher reads every format of a change one after the other (`formats::extract_all_formats`, called from `process_clipboard_change` in `crates/torchsnap-builtin-gadgets/src/clipboard/watcher.rs`) without checking that the pasteboard did not change in between. Two copies in quick succession can then produce one history entry that holds formats from both. Found on 2026-10-20 while fixing the display-text race (the fix removed the second pasteboard read for the display text but not this one; its commit ID, 359815c4, is not in the rewritten history and no map entry resolves it), read in the code, not reproduced.

## Impact

Rare. Pasting such an entry can paste the text of one copy and the image or files of another, depending on which format the target app asks for.

## Suggested fix

Read the pasteboard's `changeCount` before and after the capture loop and discard (or retry once) a capture whose count changed. `clipboard_rs::Clipboard` does not expose the count (its macOS watcher polls `NSPasteboard.changeCount` internally), so it comes through the gadget's own platform trait: add a `change_count() -> Option<u64>` to `ClipboardPlatform` (`crates/torchsnap-builtin-gadgets/src/platform/clipboard.rs`), implemented with `NSPasteboard.changeCount` on macOS and `None` (no check) elsewhere.

Test it with the `FakeClipboard` of the formats tests (`crates/torchsnap-builtin-gadgets/src/clipboard/formats_tests.rs`), which already queues different values per read (`with_files`), plus a fake platform whose count changes between two format reads. Still as described at base `58eff3b4` on 2026-11-20 and at HEAD on 2026-12-05 (`extract_all_formats` in `formats.rs` line 73, `process_clipboard_change` in `watcher.rs` line 68, `ClipboardPlatform` in `platform/clipboard.rs` line 23 without a `change_count`).
