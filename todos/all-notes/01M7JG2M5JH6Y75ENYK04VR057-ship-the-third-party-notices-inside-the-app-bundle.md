---
title: "Ship the third-party notices inside the app bundle"
kind: bug
component: project
impact: high
horizon: next
origin: implementation
tags: [gpui-rewrite, dependencies]
---
# Ship the third-party notices inside the app bundle

Found on 2026-11-16 by the rw-settingsfix package while adding Heroicons to the notices: `THIRD-PARTY-NOTICES` (repository root) is not copied into the GPUI bundle. `packaging/macos/resources.manifest` ships only two licence texts, `licenses/Inter-OFL.txt` and (since 1628bf19) `licenses/Heroicons-MIT.txt`. The notices for code and data compiled into the binary therefore travel only with the source: the text field derived from Zed's `crates/gpui/examples/input.rs` (Apache-2.0, which asks for the licence and a notice of changes with redistributions) and the emojibase-data 18.0.0 files in `gadgets/emoji-picker/src/emojibase/` (MIT, which asks for the copyright and permission notice in copies). Read in the manifest and the notices file by the lead the same day.

## Problem

A binary distribution (the DMG) without these notices does not meet the Apache-2.0 and MIT conditions. Beyond the entries in `THIRD-PARTY-NOTICES`, the Rust crates linked into the binary (several hundred, mostly MIT or Apache-2.0) carry the same condition; the repository has no tool that collects their licence texts (`rg -i 'cargo-about'` finds nothing). Whether the Tauri build shipped them is not known.

## Suggested fix

1. Copy `THIRD-PARTY-NOTICES` into `Contents/Resources` through the manifest and list it in `required-resources.txt` (and the platform's pinned `REQUIRED_RESOURCES`), with the python packaging test pinning the line, like the Heroicons fix.
2. Generate the Rust dependency notices at bundle time (for example `cargo about` with an allow-list matching the project's licence rule in `CLAUDE.md`), ship them as one file, and fail the bundle when a crate's licence is not on the list. Licence check of the tool itself first.
3. Consider an "Acknowledgements" entry in Settings, General that opens the shipped file.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
