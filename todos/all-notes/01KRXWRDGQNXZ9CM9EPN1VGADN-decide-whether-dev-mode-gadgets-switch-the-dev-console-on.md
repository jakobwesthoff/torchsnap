---
title: "Decide whether dev-mode gadgets switch the dev console on"
kind: investigation
component: ui
status: needs-discussion
---
# Decide whether dev-mode gadgets switch the dev console on

The dev console is opt-in. The setting `dev_console.enabled` (Developer page of the settings window, ADR 0037) gates the tray entry, the launcher's Developer Tools entry and the collection of log records: nothing is collected while it is off. What is left of the original question is whether a gadget loaded from the dev root (`GadgetSourceKind::Dev` in `crates/torchsnap-gadget-services/src/gadget_source/source.rs`: a gadget under the checkout's `gadgets/`, loaded in debug builds only) should switch the console on by itself, so that an author sees the log of the gadget they are working on without finding the setting first.

## Open questions

- Should a dev-mode gadget enable the console automatically, or only hint at it, for example with a line in the log file or a notice?
- If it enables it, does the setting change for good or only for the running session?
- Since the dev root is read only by debug builds, the question concerns people who build Torchsnap from source. An author working with a release build installs the gadget as a user gadget (`GadgetSourceKind::User`) and gets nothing either way, unless the rule is widened to user gadgets.
