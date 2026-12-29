---
title: "Detect an Amphetamine install outside /Applications"
kind: improvement
component: gadgets
status: needs-discussion
tags: [macos]
---

# Detect an Amphetamine install outside /Applications

The awake gadget's Amphetamine availability probe checks the fixed
path `/Applications/Amphetamine.app/Contents/Info.plist`, granted via
the gadget's filesystem permission (`gadgets/app-torchsnap-awake/manifest.toml`) and
read in `select_backend` (`gadgets/app-torchsnap-awake/src/backend/mod.rs`, which
already carries a `TODO` noting this). An Amphetamine install outside
`/Applications` (`~/Applications` or a custom location) is not
detected, so the backend never activates for it and the gadget stays
silent.

The AppleScript control channel the backend drives
(`gadgets/app-torchsnap-awake/src/backend/amphetamine.rs`) addresses Amphetamine by
name (`tell application "Amphetamine" ...`) and is location-independent;
only the availability probe is path-bound.

## Why deferred

Host-side, a bundle-identifier-to-path resolution exists
(`MacApplicationLookup::path_for_identifier` in
`crates/torchsnap-platform/src/macos/application_lookup.rs`, via
LaunchServices), and it is not exposed to gadgets. The `Icon::App` entry-icon
variant (ADR 0014) returns no resolution outcome to the guest. With
`launchables = ["application"]` under `[permissions]` a gadget can list the
installed applications with their names and paths (ADR 0106). It gets no bundle
identifier from that.

Decided 2026-07-06: fixing the probe is out of scope for the app-icon
work. Any fix needs its own design for a host-side app-presence
surface usable from WASM gadgets, rather than reusing `Icon::App`'s
resolution path.

## References

- `gadgets/app-torchsnap-awake/manifest.toml`: filesystem permission scoped to the
  fixed probe path
- `gadgets/app-torchsnap-awake/src/backend/mod.rs`: `select_backend`, existing
  `TODO` on the probe
- `gadgets/app-torchsnap-awake/src/backend/amphetamine.rs`: AppleScript control
  channel, location-independent
- `crates/torchsnap-platform/src/macos/application_lookup.rs`: existing
  bundle-id to path resolution, not exposed to gadgets as a query
- `docs/adr/0014-embed-the-fonts-and-the-heroicons-resolve-shipped-files-by-name-and-let-gadgets-name-icons-the-host-resolves.md`: `Icon::App` entry
  icon variant; resolution outcome is not observable by the guest
