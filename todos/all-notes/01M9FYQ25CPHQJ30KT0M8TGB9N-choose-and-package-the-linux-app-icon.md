---
title: "Choose and package the Linux app icon"
kind: feature
component: project
origin: discussion
tags: [linux]
---
# Choose and package the Linux app icon

A Linux package needs an app icon for the `.desktop` file and the AppImage. An SVG exists, `assets/app-icon/snappy-emblem-flat.svg`. On 2026-11-24 Jakob said it will most likely be the icon, but it is not finally decided (asqr 01M86GBS7YK5TWB4ARGSW0BHRQ). Split out of the todo on the missing visual assets on 2026-12-10, since the Linux part of that todo is now needed for the first Linux release.

## Goal

The icon is confirmed, and the Linux layout carries it in the form a `.desktop` file and an AppImage need (SVG, PNG sizes or both). Generated assets follow the repository's asset rules (ADR 0030).

## Decisions

- 2026-12-11, Jakob (asqr 01M9JFY9G8): the Linux icon is the app icon `aurora-rise` (ADR 29, `assets/app-icon/aurora-rise/aurora-rise.svg`, a full-bleed square) with rounded corners, generated from that SVG by a tool and shipped as SVG plus PNG sizes. `snappy-emblem-flat.svg` is not the icon.
- 2026-12-11, Jakob (asqr 01M9JRG190): a Python tool renders the icon with `rsvg-convert` (librsvg, a development tool only) and its outputs are tracked, as for the macOS icon. The motif is inset to 896 of 1024 with a corner radius of about 20 % of its edge; PNG sizes 16, 24, 32, 48, 64, 128, 256 and 512 plus the SVG.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
- Relates to: [Add the missing visual assets for Windows, the README and GitHub](01KMH1H2B95JVTFK76HWYD80KE-add-the-missing-visual-assets-for-windows-the-readme-and-github.md), the other missing visual assets
