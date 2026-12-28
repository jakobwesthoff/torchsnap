# 89. Import the manifest crate by its own name in the host logic

Date: 2026-12-27

## Status

Accepted

Amends [9. Make the gadget id the one identifier of a gadget and share the manifest rules between the host and the SDK's test harness](0009-make-the-gadget-id-the-one-identifier-of-a-gadget-and-share-the-manifest-rules-between-the-host-and-the-sdk-s-test-harness.md)

## Context

ADR 9 has the host re-export `torchsnap-gadget-manifest` under its old
module paths. ADR 33, the later one, wants no facade crate. The re-export
stayed in the gadget runtime, so the app took a gadget's id from the WASM
runtime.

## Decision

The host logic imports `torchsnap-gadget-manifest` by its own name.
`torchsnap-base` re-exports the settings page model, the path variables
and the error chain, which every crate uses through it. Core keeps what
only the host does with a manifest.

## Consequences

A crate that uses a manifest type depends on `torchsnap-gadget-manifest`
directly, `torchsnap-app` included.
