---
title: "Rework the repository README"
kind: docs
component: project
status: needs-discussion
origin: request
---
# Rework the repository README

Jakob, 2026-12-11: the README in the repository root needs a thorough rework. It has grown to 624 lines and no longer fits the state of the project.

## Problem

Seen in `README.md` at `09c585a09`:

- It mixes several readers in one file: a user section ("Installing gadgets", with Finder), the setup of a fresh checkout, the build internals ("Building and testing efficiently", "Debug info in test builds"), macOS signing and the full release runbook ("Releasing", about 220 lines).
- The intro still says "The primary supported platform today is macOS", while 0.18.0-beta.2 ships an AppImage and a tarball for Linux.
- The opening paragraph describes the crate layout in one long sentence before a reader learns what Torchsnap does or where to get it.
- The user documentation lives in torchsnap-docs (installing on macOS and Linux, building from source), so parts of the README repeat or drift from it.

## Open questions

- What the README is for: a short landing page for GitHub visitors pointing to torchsnap.app and the docs, or also the contributor guide.
- Where the contributor and release material goes instead: `docs/development.md`, a `CONTRIBUTING.md`, a `docs/releasing.md`, or the docs site's "Working on Torchsnap" part.
- CLAUDE.md and other files cite README sections by name ("Releasing", "Making a release", "Signing macOS builds", "The update archive and the feed"); a move has to update those citations.

## Done when

The README is rewritten to the agreed scope, the moved sections have their new home, and every citation of a README section points to where the text now lives.
