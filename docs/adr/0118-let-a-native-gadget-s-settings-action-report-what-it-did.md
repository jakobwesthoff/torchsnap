# 118. Let a native gadget's settings action report what it did

Date: 2026-11-29

## Status

Accepted

Amends [77. Settings pages are data; gadget settings are declared in the manifest](0077-settings-pages-are-data-gadget-settings-are-declared-in-the-manifest.md)

## Context

The product owner asked for a "Rescan now" button on the settings pages
of the application and the system settings gadgets (2026-11-29). The
rescan's result, the number of entries it found, is what the user wants
to read after pressing it. ADR 77 gives a settings action no way to say
that: an action that worked has no message, and the first message of an
action is its failure, shown in red.

## Decision

`SettingsActionReply`, the reply of a native gadget's settings action
(`torchsnap-host-api`, `gadget_contract.rs`), gets `notice:
Option<String>` beside `message`. The settings page shows a notice as
the plain note under the action, which fades after a few seconds; a
`message` beside it wins and is the failure, as ADR 77 says.

Only native gadgets set a notice. A WASM gadget's settings action stays
as ADR 77 describes: the gadget API has no notice, and the bridge answers
with `message` alone.

## Consequences

A native gadget can confirm what a settings action did. The application
and the system settings gadgets use it for their rescan ("Found 214
applications").

A WASM gadget still cannot; giving it a notice is a change of the gadget
API (an effect or a field of the reply), decided when a gadget needs it.
