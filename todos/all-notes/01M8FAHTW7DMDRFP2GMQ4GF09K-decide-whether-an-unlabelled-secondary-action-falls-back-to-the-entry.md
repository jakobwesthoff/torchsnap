---
title: "Decide whether an unlabelled secondary action falls back to the entry title in the footer"
kind: improvement
component: ui
status: needs-discussion
origin: request
tags: [ux, gpui-rewrite]
---
# Decide whether an unlabelled secondary action falls back to the entry title in the footer

The launcher footer's hints are laid out on one line since 2026-12-01 (the primary hint and as many others as fit, the rest behind "… N more" with a popover; ADR 0006). What remains of the original footer todo is one question about the labels.

`action_label` in `crates/torchsnap-app/src/shared/launcher_parts/slots.rs` gives a slot without its own label a default: Copy, Reveal in Finder, Delete, Open settings for the slots with a fixed meaning, and the entry's title for an unlabelled primary and secondary action. With an entry whose actions carry no labels (the screenshot fixture `fixture_entries` in `crates/torchsnap-app/src/windows/launcher/screenshots.rs` gives every entry all six slots that way), the footer shows "Safari" twice: once for Return, once for Command-Return. Seen in `launcher-light.png` on 2026-11-27 and still so on 2026-12-01.

## To decide

Whether an unlabelled secondary action should fall back to the entry title at all, since it then repeats the primary hint's label. Candidates: a fixed default such as "Alternate action", leave the secondary hint out when it has no label, or keep the title.

## Relations

- Relates to: [Give gadget views actions of their own in the footer](01M85WCRF6QN5KDEGX6H0GDN4V-give-gadget-views-actions-of-their-own-in-the-footer.md)
