---
title: "Choose and package the Linux app icon"
kind: feature
component: project
status: needs-discussion
origin: discussion
tags: [linux]
---
# Choose and package the Linux app icon

A Linux package needs an app icon for the `.desktop` file and the AppImage. An SVG exists, `assets/app-icon/snappy-emblem-flat.svg`. On 2026-11-24 Jakob said it will most likely be the icon, but it is not finally decided (asqr 01M86GBS7YK5TWB4ARGSW0BHRQ). Split out of the todo on the missing visual assets on 2026-12-10, since the Linux part of that todo is now needed for the first Linux release.

## Goal

The icon is confirmed, and the Linux layout carries it in the form a `.desktop` file and an AppImage need (SVG, PNG sizes or both). Generated assets follow the repository's asset rules (ADR 0030).

## Open questions

- Whether `snappy-emblem-flat.svg` is the icon.
- Which sizes and formats the AppImage and the `.desktop` file need.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
- Relates to: [Add the missing visual assets for Windows, the README and GitHub](01KMH1H2B95JVTFK76HWYD80KE-add-the-missing-visual-assets-for-windows-the-readme-and-github.md), the other missing visual assets
