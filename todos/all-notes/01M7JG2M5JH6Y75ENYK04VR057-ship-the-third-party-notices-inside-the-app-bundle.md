---
title: "Ship the third-party notices inside the app bundle"
kind: bug
status: needs-discussion
component: project
impact: high
horizon: next
origin: implementation
tags: [gpui-rewrite, dependencies]
---
# Ship the third-party notices inside the app bundle

Found on 2026-11-16 by the rw-settingsfix package. The bundle ships `THIRD-PARTY-NOTICES` since rw-polish (the file and the two licence texts `licenses/Inter-OFL.txt` and `licenses/Heroicons-MIT.txt`), which covers the notices for code and data the repository carries itself: the text field derived from Zed's `crates/gpui/examples/input.rs` (Apache-2.0) and the emojibase-data files (MIT). What remains is the licence texts of the Rust crates linked into the binary.

## Problem

The Rust crates in the normal dependency tree of `torchsnap-app` (`cargo metadata --locked --filter-platform aarch64-apple-darwin`, normal edges only, read on 2026-11-17) are 569 external crates besides the four workspace crates. Almost all are dual or multi-licensed with MIT, Apache-2.0 or both as an option: 224 `MIT OR Apache-2.0`, 105 `MIT`, 41 `Apache-2.0 OR MIT`, 29 `Apache-2.0 WITH LLVM-exception`, 27 `MIT/Apache-2.0`, 19 `Apache-2.0`, 18 `Unicode-3.0`, 12 `BSD-3-Clause`, 6 `MPL-2.0`, 5 `BSD-2-Clause`, 4 `ISC`, and a tail of Zlib, Unlicense, CC0, 0BSD and combined expressions (about 40 distinct strings in all). None is GPL, LGPL or AGPL. MIT, BSD, Apache-2.0 and the like ask for their copyright and permission text to travel with binary copies, and the repository has no tool that collects those texts (`rg -i 'cargo-about'` finds nothing). Whether the Tauri build shipped them is not known.

## Suggested fix

Needs Jakob's decision on a new tool (the licence check of the tool itself comes first):

1. Generate the Rust dependency notices at bundle time (for example `cargo about` with an allow-list matching the project's licence rule in `CLAUDE.md`), ship them as one file next to `THIRD-PARTY-NOTICES` through the manifest and `required-resources.txt`, and fail the bundle when a crate's licence is not on the list. The facts above show an allow-list of permissive licences is satisfiable today.
2. Consider an "Acknowledgements" entry in Settings, General that opens the shipped files.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
