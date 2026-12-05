---
title: "Add the missing visual assets for Linux, Windows, the README and GitHub"
kind: feature
component: project
horizon: someday
---
# Add the missing visual assets for Linux, Windows, the README and GitHub

Torchsnap's visual identity exists: the app icon (ADR 0060), the macOS tray template, the mascot set, and the favicons and OpenGraph image of torchsnap.app and the docs site. Four assets are still missing: a Linux SVG app icon, dedicated tray icons for Linux and Windows, a README banner and a custom GitHub social preview.

## Scope

- **Linux app icon as SVG.** The app icon candidates live in `assets/app-icon/` and the macOS bundle uses the compiled icon in `assets/app-icon/compiled/` (ADR 0060). No Linux bundle exists yet (see the todo for the Linux build), and nothing there is an SVG ready for a Linux package.
- **Tray icons for Linux and Windows.** `assets/tray-icon/` holds the macOS tray template, and the tray of other platforms is the `unsupported` stub of `crates/torchsnap-platform`. Linux wants a full-color SVG or PNG (it varies by desktop environment), Windows an `.ico` at 16x16 and 32x32.
- **README banner.** The README opens with text only.
- **GitHub social preview.** The repository uses GitHub's generated card (1280x640). torchsnap.app's `og.png` (torchsnap-web: `web/public/og.png`, built by `web/tools/build-og.tsx`) may serve as a base.

## Done when

- The four assets exist and are wired up: the SVG and the tray icons in the bundle and the tray implementation of each platform, the banner in the README, the preview set in the GitHub repository settings.
- Generated assets follow the repository's asset rules (ADR 0061).

## Revisit when

A Linux or Windows release is prepared.
