---
title: "Add an Acknowledgements entry to Settings that opens the shipped licence files"
kind: feature
status: needs-discussion
component: project
origin: implementation
tags: [gpui-rewrite, dependencies]
---
# Add an Acknowledgements entry to Settings that opens the shipped licence files

The bundle ships the notices a user can ask for: `THIRD-PARTY-NOTICES`, `licenses/Inter-OFL.txt`, `licenses/Heroicons-MIT.txt` and, since the rw-licences package (ADR 0099), `licenses/Rust-crates.txt` with the licence texts of the Rust crates (about 0.5 MB). Nothing in the app points to them. A user finds them only by opening the bundle in Finder.

## Suggested fix

Add an "Acknowledgements" entry in Settings, General that opens the shipped files, for example through the platform opener on the files below `Contents/Resources`. Open questions for the maintainer: one entry that opens a folder or one entry per file, and whether the 0.5 MB file should be shown in the app or left to the default text viewer.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
