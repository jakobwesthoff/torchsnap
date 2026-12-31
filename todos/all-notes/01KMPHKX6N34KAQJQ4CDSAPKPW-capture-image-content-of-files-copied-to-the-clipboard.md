---
title: "Capture image content of files copied to the clipboard"
kind: improvement
component: gadgets
status: needs-discussion
---
# Capture image content of files copied to the clipboard

When an image file (PNG, JPEG and so on) is copied in Finder, macOS puts the file's type icon on the clipboard as its image representation, not the picture. The clipboard gadget stores that icon, so a history entry for a copied photo has the file path and a file-type icon but no preview of the photo. It should load the real image from disk, so file copies get the same image preview as directly copied images.

## Current behaviour

The gadget stores every format of a copy, so a Finder copy holds `files` (the paths) and `image` (the file-type icon) side by side, and pasting the entry restores both as Finder offered them. `files` ranks above `image` (`Excerpt::primary_format` and `describe` in `gadgets/app-torchsnap-clipboard-manager/src/describe.rs`), so the list row names the files. The detail pane shows a file icon beside the paths (`src/detail.rs` of the gadget) and not the stored picture, and a files entry gets no preview (`src/record.rs`, ADR 134).

## Proposal

1. When a copy holds `files`, find the paths that are image files (by extension or magic bytes).
2. Get the picture, make a preview of it with the `images` interface and keep it as the entry's preview, the blob `<id>/preview`, which the detail pane draws for image entries already.
3. Keep paste-back faithful: the stored icon is what Finder offered and is restored as it is. The preview is not written back to the clipboard.

## Open questions

- Who reads the file. The gadget is a WASM gadget, so it reads only the paths its manifest grants under `[permissions.filesystem]`, and a copied file can lie anywhere. Either the gadget asks for that wide a grant, or the host hands it the picture of a copied image file, which is a new part of the gadget API.
- Multiple files: one preview per image file, or one entry with several previews. The "one clipboard change = one entry" model suggests one entry.
- A size cap for loaded pictures (raw photos can be large). `images` takes at most 16384 pixels a side and 64 megapixels, and a blob a gadget builds from bytes at most 48 MiB.
