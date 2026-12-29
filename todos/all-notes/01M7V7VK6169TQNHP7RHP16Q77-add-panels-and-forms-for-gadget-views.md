---
title: "Add panels and forms for gadget views"
kind: feature
component: ui
horizon: someday
origin: discussion
tags: [gpui-rewrite, api-design, ux, security]
---
# Add panels and forms for gadget views

Parked option from the gadget UI design (2026-11-20), outside the plan's step sequence. Gadget UI appears only in the launcher. A panel would be a window of its own that stays when the launcher hides, opened only by a user action and drawn with host chrome. Forms (fields with host-held drafts and a submit) would come with it, since the launcher's one text field is the query. The design is in the gadget UI architecture document attached to the todo "Finish the declarative gadget API and gadget UI rebuild" (section 3.4, with 3.1, 4.6, 9.4 and 10.5); the parts it cites (runtime 4, components 3, trust 4) describe it in full.

## Scope

What section 3.4 says this step would decide and add:

- How a view states where it may appear, for example a list that shows in the launcher and also as a pinned panel. Section 10.5 says this is added without a break: `open-request` and `view-request` gain a `surface` property in their `props` and `ui.describe`'s `view-info` gains the places a view may appear in its `props`, or the panel arrives as an `extension` effect and a new optional function. Before the first compatibility promise it may also be a typed field; after it, only an addition.
- New events `input-changed` and `visibility-changed`, a `set-input` effect, the `form` node with its field records, timers held while a panel is hidden.
- `WindowId` carrying data (`crates/torchsnap-app/src/shell/spec.rs` and `shell/registry.rs`) and an install-review line for windows.

Constraints that stay: no masked or secret fields in gadget UI today, a secret is a `secret` setting drawn and stored by the host on the Settings page (9.4); the host alone draws the query field, frame and footer; Settings pages stay data drawn from the manifest and show no gadget views.

## Decisions

- 2026-11-20, maintainer: launcher only for now; no panels, no gadget views in Settings (Q22, Q28, Q30).
- 2026-11-20, maintainer: the questions that hung on panels (Q29, Q40 and the forms part of Q22) are moot until panels exist.

## Open questions

Everything above; nothing is designed beyond the list in section 3.4.

## Revisit when

No trigger known; reconsider at the next sweep.

## Relations

- Relates to: [Finish the declarative gadget API and gadget UI rebuild](01M7V7NPYBDJYBJDA0HGQHS6R5-finish-the-declarative-gadget-api-and-gadget-ui-rebuild.md)
