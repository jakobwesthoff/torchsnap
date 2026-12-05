---
title: "Give the launcher mascot a role and an alt text and a keyboard path to its info"
kind: improvement
component: ui
impact: low
origin: review
tags: [accessibility, gpui-rewrite]
---
# Give the launcher mascot a role and an alt text and a keyboard path to its info

The launcher mascot (`crates/torchsnap-app/src/shared/launcher_parts/launcher_mascot.rs`) is an `img` without id or role, so assistive technology sees no node and no alt text, and its info overlay opens only on a double click. Keyboard and VoiceOver users cannot reach it. The mascot is decorative, but the overlay holds the mascot's name and story, which is otherwise unreachable.

## Problem

- No node for the mascot, although the alt texts exist in `src/derived/mascots.json` (moving to `assets/mascot/`) and in the info overlay.
- The overlay opens on a double click only. Its text is now readable (`mascot_info_overlay.rs`), but nothing announces it when it opens, and it fades out on its own.

## Suggested fix

Give the mascot `Role::Image` and the alt text as its label. Give the overlay `Role::Status`. Decide whether the overlay needs a keyboard path (a key in the launcher context) or whether the alt text as the image's label is enough.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
