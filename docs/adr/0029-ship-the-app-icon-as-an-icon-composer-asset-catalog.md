# 29. Ship the app icon as an Icon Composer asset catalog

Date: 2026-10-01

## Status

Accepted

Amends [27. Deliver the mascot set from torchsnap-mascot, keep it in assets/mascot, ship it as a stored zip and draw the mascot when the launcher opens](0027-deliver-the-mascot-set-from-torchsnap-mascot-keep-it-in-assets-mascot-ship-it-as-a-stored-zip-and-draw-the-mascot-when-the-launcher-opens.md)

Amended by [24. Assemble, sign, notarize and package the macOS release as one Apple silicon DMG and publish releases locally](0024-assemble-sign-notarize-and-package-the-macos-release-as-one-apple-silicon-dmg-and-publish-releases-locally.md): the icon files enter the bundle through `packaging/macos/resources.manifest`, and the catalog stays compiled for macOS 10.13 although the app needs 12.0.

## Context

macOS draws an app icon from an asset catalog (`Assets.car`) that follows the
system's appearance, with an `.icns` file as the fallback. Icon Composer
documents compile into such a catalog. The app icon exists as several
candidates in `assets/app-icon/`, each an Icon Composer document.

## Decision

The app icon is a candidate of `assets/app-icon/`, named by `app_icon` in
`just/assets.just`. The candidate is `aurora-rise`: the colour owl rising over
the bottom edge under teal and violet aurora ribbons. The other candidates stay
in `assets/app-icon/`.

`just app-icon-compile` compiles the chosen candidate with `actool` into
`assets/app-icon/compiled/` (`Assets.car` and `AppIcon.icns`, with the minimum
deployment target 10.13) and renders its Default appearance at 1024 px with
Icon Composer's `ictool` (`app-icon-1024.png`). These files are tracked.
`packaging/macos/resources.manifest` puts `Assets.car` and `AppIcon.icns`
(as `icon.icns`) into the bundle, and `Info.plist.in` sets `CFBundleIconName`
to `AppIcon` and `CFBundleIconFile` to `icon.icns`. `just asset-document-icon`
draws the document icon of `.torchsnap` files from `app-icon-1024.png`.

`tools/verify-bundle` checks `CFBundleIconName`, `CFBundleIconFile` and that
`Assets.car` and `icon.icns` are in a built bundle.

## Consequences

Changing the app icon means setting `app_icon` in `just/assets.just`, running
`just app-icon-compile` on a Mac with Xcode and Icon Composer, and committing
`assets/app-icon/compiled/`. Building, including on CI, needs neither.
