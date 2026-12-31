---
title: "Test what a user sees when a 0.16 third-party gadget is installed or found"
kind: chore
component: gadget-host
origin: review
tags: [gpui-rewrite, error-handling, testing, ux]
---
# Test what a user sees when a 0.16 third-party gadget is installed or found

Found in the beta-gaps audit of 2026-12-02. Every third-party gadget built for Torchsnap 0.16 stops working since 0.17.0, and nobody has checked what the user is told. 0.16 shipped the gadget API `torchsnap:gadget@0.2.0`. Torchsnap 0.17.0 shipped the gadget API 0.14.0, and both it and `main` refuse older minors. 0.16 manifests have no `api` key, and a manifest without `api` fails to load before any version check (`Manifest::parse` in `gadgets/gadget-manifest/src/lib.rs`, ADR 26), so the "made for an older version" message never appears for them. The message they get instead (`ManifestError::MissingApi`) tells the gadget's author that the key is missing and does not say that the gadget is too old. A manifest that does not parse shows only its first line on the Gadgets page, which todo `01M83VEYMEB5Y1FQD4KW0V9XY4-show-the-cause-of-a-refused-manifest-on-the-gadgets-page-not-only-its.md` covers separately.

## Scope

Neither path has been tried with a real 0.16 gadget. Build one against the 0.16 SDK and package it as a `.torchsnap` archive, then check both paths:

- Install: open the archive in the install review and read what the review says before and after the user confirms.
- Startup scan: leave the same gadget unpacked in the gadgets directory, update the app and start it for the first time. Read what the Gadgets page, the launcher and the log say.

For each path, judge the message as a user: it must say that the gadget was made for an older Torchsnap and cannot run, name the gadget, and say what to do (ask the author for a new version, or remove it). Change the code and its texts where a message names a missing key instead, or is missing. Pin each outcome with a test that uses the real 0.16 manifest as a fixture.

There is no migration guide for gadget authors. Jakob decided on 2026-12-03 that none is needed, as nobody uses own gadgets yet.

## Done when

- Both paths were run with a real 0.16 archive and the result is recorded in the commit or the test.
- A user sees a message that says the gadget is too old, in the install review and on the Gadgets page, not only a manifest key name.
- Tests cover a manifest without `api` and the startup scan with a refused gadget left in the directory.

## Decisions

- 2026-12-08, Jakob (asqr round 232): after the 0.17.0 release, not before it, as nobody uses own gadgets yet. That release came out on 2026-12-09.

## Relations

- Relates to: [Show the cause of a refused manifest on the Gadgets page, not only its first line](01M83VEYMEB5Y1FQD4KW0V9XY4-show-the-cause-of-a-refused-manifest-on-the-gadgets-page-not-only-its.md)
