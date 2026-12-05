---
title: "Build the Settings window shell, General page and shortcut section"
kind: feature
component: frontend
status: blocked
origin: discussion
tags: [gpui-rewrite, ux, macos]
---
# Build the Settings window shell, General page and shortcut section

The Settings window of the GPUI app: window, sidebar, page routing, the General page and the shared shortcut section. Design is free (Jakob, 2026-11-15): close to the native macOS look, light and dark, roughly the existing colour scheme, native title bars, Inter, theme follows the OS. The pages that hold data (Appearance, Frecency, Website Metadata) and gadget pages are rendered by the settings page renderer in the next step. The research for the pages is `LOG/plans/rewrite-research-settings.md`. LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG, ARCH (section 6 and 8), REL, DOCS are the plan files named in the plan todo.

## Scope

- S1 settings shell: `windows/settings/` `WindowSpec` (720x520, minimum 600x400, traffic lights inside the sidebar), sidebar groups (General, Gadgets; Customization: Appearance, Frecency, Website Metadata; one item per gadget with a page or icon and description), page routing with the start section as `Params` and `reopen`, an unknown section falls back to Gadgets, the switch to Gadgets when the install queue goes from empty to non-empty (fed by the install step), the failed-start state with Retry, snapshot, Cmd+, from every window.
- SH1 shortcut section and `ShortcutsModel`: `shared/shortcut_section.rs` with the recorder row and the problem note (`missing`, `invalid`, `takenBy`, `rejected`), writing through `SettingsModel`; `ShortcutsPort`, adapter, fake, model subscribed before the first read (the defect of todo `01M5DKHEGBZ074A0GGWV37BPWT` must not return; a change between first read and subscription is a test).
- S3 General page: Startup (launch at login with rollback on failure), the shortcut section, Updates (automatic checks switch with the privacy sentence, Show Welcome, Check for Updates), Advanced (Control API switch, the dev console switch), the emblem linking to torchsnap.app, build info with the git hash. Launch at login is tried against the real LaunchAgent once (person or app run); Show Welcome and Check for Updates use fakes until the welcome window and update window exist.
- Doc notes: `settings-pages-shell`, `settings-pages-general`, `shortcut-capture` (user part). The public `start/settings.mdx` and screenshots change later through doc todos.

## Done when

ARCH 9.1 for the shell and the General page (tab order, leak after close, snapshot); every shortcut problem kind renders its sentence; rollback of launch at login tested on `Platform::fake()`. Person-deferred: the shortcut recorder on two keyboard layouts, launch at login on the real profile.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Implement the platform services behind traits](01M7G98TQ4RFZ7DG91Z9MFJXE0-implement-the-platform-services-behind-traits.md)
- Depends on: [Build the bridge, models, window shell and control API of the GPUI app](01M7G98TSH0NECTN18XVY7M1X3-build-the-bridge-models-window-shell-and-control-api-of-the-gpui-app.md)
- Depends on: [Build the GPUI component library](01M7G99SFTNMSNGGE26ZNF7AA4-build-the-gpui-component-library.md)
- Relates to: [Shortcut problem note can miss a change between its first pull and its subscription](01M5DKHEGBZ074A0GGWV37BPWT-shortcut-problem-note-can-miss-a-change-between-its-first-pull-and-its.md), its fix becomes a test here
