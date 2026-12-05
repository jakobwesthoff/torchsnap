---
title: "Decide whether dev-mode gadgets switch the dev console on"
kind: investigation
component: ui
status: needs-discussion
---
# Decide whether dev-mode gadgets switch the dev console on

The dev console is opt-in. The setting `devConsole.enabled` (General page of the settings window, ADR 0084) gates the tray entry, the launcher's Developer Tools entry and the collection of log records: nothing is collected while it is off. What is left of the original question is whether a gadget loaded from the dev root (`GadgetSourceKind::Dev`, the source of a gadget that is being developed) should switch the console on by itself, so that an author sees the log of the gadget they are working on without finding the setting first.

## Open questions

- Should a dev-mode gadget enable the console automatically, or only hint at it, for example with a line in the log file or a notice?
- If it enables it, does the setting change for good or only for the running session?
