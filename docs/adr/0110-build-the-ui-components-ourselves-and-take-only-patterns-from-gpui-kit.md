# 110. Build the UI components ourselves and take only patterns from GPUI Kit

Date: 2026-11-24

## Status

Accepted

## Context

Torchsnap's windows are built from its own GPUI component crate,
`torchsnap-ui` (ADR 73), about 14 200 lines of production code. GPUI Kit
(Longbridge, formerly `gpui-component`, Apache-2.0) is a maintained
component library for GPUI. Its 0.11.0 depends on the crates.io
snapshots of Zed's GPUI (`gpui-pre`) with an exact version requirement
(`=0.3.14`), which its weekly releases move forward. Torchsnap pins
GPUI to a Zed git revision.

Measured against Kit 0.11.0:

- No Kit component replaces one of ours as it is. Kit's components are
  more general and larger: its button module has 2 094 lines of
  production code, ours 197. Using Kit for our look means overriding its
  styling in every component.
- About 3 400 lines of `torchsnap-ui` (text field, select, slider,
  scrollbar, popover, tooltip, modal) could build on Kit's primitives,
  for an estimated saving of 2 000 to 2 500 lines, about 2 % of the
  application's code.
- Kit's dialogs and tooltips need Kit's root view as every window's
  root.
- A trial port to Kit 0.8.1 added 4.9 to 5.4 MB of resident memory to
  the app.

## Decision

Torchsnap does not depend on GPUI Kit. Its components stay in
`torchsnap-ui`. Where a Kit component solves a problem we also have,
its pattern may be copied in under the terms of Kit's Apache-2.0
licence and adapted to our components.

## Consequences

- GPUI's version follows Torchsnap's own pin, not the release cadence of
  a component library.
- Kit features we lack, such as selectable rendered text, are built
  ourselves when needed or not at all.
- The decision is worth revisiting when a component we need exists in
  Kit and building it ourselves would be large.
