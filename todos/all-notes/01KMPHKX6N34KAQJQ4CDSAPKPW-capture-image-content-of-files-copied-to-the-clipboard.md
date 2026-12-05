---
title: "Capture image content of files copied to the clipboard"
kind: improvement
component: gadgets
---
# Capture image content of files copied to the clipboard

When an image file (PNG, JPEG and so on) is copied in Finder, macOS puts the file's type icon on the clipboard as its image representation, not the picture. The clipboard gadget stores that icon, so a history entry for a copied photo has the file path and a file-type icon but no preview of the photo. It should load the real image from disk, so file copies get the same image preview as directly copied images.

## Current behaviour

Checked at base `93d8336a` on 2026-11-20. `extract_all_formats` (`crates/torchsnap-builtin-gadgets/src/clipboard/formats.rs`) reads every format in `KNOWN_FORMATS` that is present, so a Finder copy stores `files` (the paths as JSON) and `image` (the PNG of the file-type icon) side by side. The earlier rule that skipped the image when files were present (`f578c795`) was replaced by this format-agnostic capture in `68cfe7fe`, which keeps paste-back faithful: pasting the entry restores both formats as Finder offered them. `display_text` and `primary_format_from_csv` rank `files` above `image`, so the list row names the files.

## Proposal

1. When `files` is captured, check which paths are image files (by extension or magic bytes).
2. Load the image data from disk and keep it for the preview, the way a directly copied image is stored (`FileStorage` through `store_entry` in `storage.rs`).
3. Keep paste-back faithful: the stored icon `image` format is what Finder offered and is restored as it is; the loaded picture is preview data, not a format written back to the pasteboard.

## Open questions

- Multiple files: one preview per image file, or one entry with several previews. The "one clipboard change = one entry" model suggests one entry.
- A size cap for loaded images (raw photos can be large). The image preview of the clipboard history view (`clipboard/preview.rs`) caps its picture at 2048 px.
- Where the preview data lives: a separate format name excluded from `captured_to_clipboard_contents`, or a column of its own.

The clipboard history view and its image preview exist, so a loaded picture shows as soon as the capture side stores it.
