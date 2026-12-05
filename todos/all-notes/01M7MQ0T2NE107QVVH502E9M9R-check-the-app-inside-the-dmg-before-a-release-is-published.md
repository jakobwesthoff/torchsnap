---
title: "Check the app inside the DMG before a release is published"
kind: chore
component: project
origin: review
tags: [gpui-rewrite, rewrite-review, tooling]
---
# Check the app inside the DMG before a release is published

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S3-5, at `542da996`). `release-build` checks that the DMG file is notarized and stapled, but never checks the app inside it, which is the copy users run.

## Scope

`just/release.just` runs `check_notarized_app` (codesign, spctl, stapler, version) on `target/bundle/Torchsnap.app` and on the unpacked update archive; for the DMG only `spctl --context context:primary-signature` and `stapler validate` on the `.dmg`. `tools/build-dmg` hands the app to dmgbuild, which copies it into the image. The DMG test (`tools/tests/test_build_dmg.py`, around line 73) only lists `Torchsnap.app/Contents` of a stub. Whether dmgbuild 2.0.0's copy keeps modes, symlinks and the stapled ticket is unverified (a hypothesis, 2026-11-17). If it did not, the DMG would still notarize, and the first Gatekeeper-offline launch or `codesign --verify --strict` of the dragged-out app could fail with no recipe step noticing.

## Done when

After the DMG is built and stapled, `release-build` mounts it read-only (`hdiutil attach -readonly -nobrowse`), runs `check_notarized_app` on the mounted `Torchsnap.app` and detaches in a trap. `test_build_dmg.py` builds from an ad-hoc signed stub app and asserts `codesign --verify --strict` of the mounted copy, which also settles whether dmgbuild keeps the seal.
