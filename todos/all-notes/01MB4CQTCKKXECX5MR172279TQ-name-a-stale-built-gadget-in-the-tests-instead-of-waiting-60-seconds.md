---
title: "Name a stale built gadget in the tests instead of waiting 60 seconds for it"
kind: chore
component: gadget-host
origin: implementation
tags: [testing]
---
# Name a stale built gadget in the tests instead of waiting 60 seconds for it

Tests that load a built gadget wait 60 seconds and fail with a message that
does not name the cause when the gadget in `target/bundled-gadgets` is older
than the host's interface. It happened on 2026-12-30: four tests of
`torchsnap-app` failed with `no gadget claimed "=1+1"` and similar texts,
because the gadgets had not been staged again after a change of
`clipboard::write`.

## Problem

`Manifest::check_gadget_api` compares only the API version of the manifest.
While the API is in development, its interface changes and the version stays
the same, so a stale gadget passes the check. The host then refuses the
component when it links it ("instance export `write` has the wrong type") and
logs that, but the tests in
`crates/torchsnap-app/src/test_support/builtin_launcher.rs` and the
`docs_gallery` tests only wait for an answer.

## Suggested fix

The test support stops waiting as soon as the host reports that a gadget
failed to start, and panics with the host's reason and the recipe that builds
and stages the gadgets, `just build-gadgets stage-bundled-gadgets`. The app
itself keeps its behaviour.
