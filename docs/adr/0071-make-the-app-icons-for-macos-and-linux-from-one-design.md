# 71. Make the app icons for macOS and Linux from one design

Date: 2026-10-01

## Status

Accepted

## Context

macOS can show an app's icon in several appearances, such as light, dark and
tinted. An app brings all of them in an asset catalog, a compiled file named
`Assets.car`. A single picture, an `.icns` file, can't follow the
appearance.

The catalog comes from Icon Composer, a tool in Apple's Xcode. It keeps an
icon as a document with separate layers, and Xcode compiles that document.
Linux has no such thing. Its desktops show the files of an icon just as they
are.

`assets/app-icon/` holds several designs for Torchsnap's icon, called
candidates. Each one is an Icon Composer document and also a plain SVG of
the same picture.

## Decision

The app icons for macOS and Linux are made from one candidate, the one that
`app_icon` in `just/assets.just` names. The other candidates stay in the
repository as options.

**macOS gets an asset catalog.** It is compiled from the candidate's Icon
Composer document. An `.icns` file made in the same step is the fallback.

**A recipe compiles the icon, not the build.** `just app-icon-compile`
writes the result into `assets/app-icon/compiled/`, which is tracked.
Building Torchsnap takes the files from there and needs no Icon Composer,
neither on a developer's computer nor on CI.

The recipe also writes the icon as a plain picture. `just
asset-document-icon` draws the icon that Finder shows for a `.torchsnap`
file from it.

**Linux gets an icon with a shape of its own.** macOS cuts an app icon into
its rounded shape itself, so the picture fills the whole square. Linux
desktops don't do that. `tools/build-linux-icon` takes the SVG of the
candidate, makes it a little smaller and clips it to a rounded square. The
margin keeps the corners off the edge, as the icons of other apps do. The
tool writes an SVG and PNGs in the usual sizes to `packaging/linux/icons/`,
and these are tracked too (ADR 72).

## Consequences

- Whoever changes the app icon sets `app_icon`, runs `just app-icon-compile`
  and `just asset-document-icon` on a Mac with Xcode and Icon Composer and
  then `just app-icon-linux`. All outputs belong in the same commit.
- A test compares the tracked Linux SVG with the candidate and fails when
  somebody forgets `just app-icon-linux`. For the compiled macOS icon there
  is no such test. `tools/verify-bundle` only checks that the icon files are
  in the app and that `Info.plist` names them.
