# 76. Render windows to images only in a test build

Date: 2026-10-23

## Status

Accepted

## Context

A test or a benchmark that drives the running app (ADR 74) sometimes needs
a picture of a window, to check what is really drawn. It asks for one with
the control method `window.screenshot`.

GPUI, the UI framework, can draw a window into an image. It draws the
window itself and does not capture the screen. But it offers this only in a
build with its `test-support` feature, which also brings GPUI's test
platform. An app that we ship must not contain that code.

## Decision

Only a build made for this purpose can write pictures of windows. The
Cargo feature `window-screenshot` of `torchsnap-app` turns on GPUI's
`test-support`. Any other build answers `window.screenshot` with an error
that names the feature.

So that the feature cannot slip into a release, no crate turns it or
GPUI's `test-support` on by default or through a normal dependency. The
only recipe that builds with it is `just test-control`, which runs the
integration tests on test instances (ADR 75). The architecture test checks
both rules.

## Consequences

- `just test-control` does not test the release binary, as its build
  contains GPUI's test platform.
- A release cannot answer `window.screenshot`. Whoever needs pictures
  builds Torchsnap with the feature.
