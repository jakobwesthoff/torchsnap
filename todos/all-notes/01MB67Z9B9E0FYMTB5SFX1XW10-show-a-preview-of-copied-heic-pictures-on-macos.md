---
title: "Show a preview of copied HEIC pictures on macOS"
kind: feature
component: platform
status: blocked
origin: discussion
tags: [ux]
---
# Show a preview of copied HEIC pictures on macOS

The clipboard history is meant to keep every copied picture in the format its app wrote. The host interface `images` turns pictures into other formats, and the clipboard gadget uses it to make the preview. Its decoders are written in Rust and read PNG, JPEG, WebP, GIF, TIFF and BMP. A picture in another format, such as HEIC, gets an entry that names the format and pastes the original, but it has no preview.

## Goal

A copied HEIC picture shows a preview on macOS, like every other picture.

## Proposal

macOS has decoders of its own, which apps reach through its ImageIO framework. When the Rust decoders do not know a picture's format, `images` hands the bytes to the system on macOS. Every gadget that uses `images` gains the formats with it, and the interface stays as it is.

The limits on side length, pixels and memory hold for this path too. They are checked before the picture is decoded.

## Open questions

- Which formats to accept: only HEIC, or every format the system can read, such as AVIF.
- What a decoder of the system does with a broken file. It runs in Torchsnap's own process, where a crash ends the app.
- What a gadget author is told about a format that works on macOS and not on Linux.

## Decisions

- 2026-12-31, user: pictures in a format we cannot read are kept without a preview for now. The preview through macOS comes later.

## Relations

- Blocked by: the host interface `images`, which is not on `main` yet
