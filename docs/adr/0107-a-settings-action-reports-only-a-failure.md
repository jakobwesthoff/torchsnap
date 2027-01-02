# 107. A settings action reports only a failure

Date: 2026-12-29

## Status

Accepted

Amends [15. Settings pages are data, gadget settings are declared in the manifest and a gadget's view can stand on its page](0015-settings-pages-are-data-gadget-settings-are-declared-in-the-manifest-and-a-gadget-s-view-can-stand-on-its-page.md)

Amended by [143. End every call the user starts in one place and call its failure fail](0143-end-every-call-the-user-starts-in-one-place-and-call-its-failure-fail.md): the `fail` of a settings action is the `Err` of its call, and the host records it.

## Context

ADR 15 gives a native gadget's settings action a `notice` in its reply,
which the page shows under the action for a few seconds. The application
and the system settings gadgets used it for their rescan. Both are WASM
gadgets now, and the gadget API has no notice.

## Decision

`SettingsActionReply` has a `message` alone. A message is the action's
failure. An action that worked reports nothing on its row.

## Consequences

- A native and a WASM gadget answer a settings action the same way.
- A gadget that has something to report after an action shows it itself,
  for example in a view on its page.
- The `show-message` effect of a view on a settings page stays as ADR 15
  describes it.
