---
title: "Work out what each native gadget needs to become a WASM gadget"
kind: investigation
component: gadgets
status: needs-discussion
horizon: next
origin: discussion
tags: [gpui-rewrite, api-design, capabilities]
---
# Work out what each native gadget needs to become a WASM gadget

Jakob's goal (asqr round 95, 2026-11-30) is to replace every native gadget with a WASM gadget wherever that is sensibly possible, and fairly soon. Some may turn out not to work as WASM gadgets. This investigation is the session that assesses each native gadget: what it needs, which of that a WASM gadget has today, what is missing in the WIT, the host or the SDK, and whether the gadget should move, move later or stay native with a stated reason. Its answer is one todo per missing capability and one per gadget that can move, or a reason for each that stays.

## The native gadgets today

The gadgets compiled into the app are in `crates/torchsnap-builtin-gadgets/src/`. What each uses that a WASM gadget cannot have yet, read from the code on 2026-11-30 and corrected on 2026-12-26 (to be verified in the session):

- Clipboard history (`clipboard/`, the only one with its own view): a pasteboard read and change event (writing every format with the own-write and concealed marks exists since gadget API 0.17, `clipboard.write`), image files and previews on the host's image pool, the native view host. Its own work package is in the todo linked below.
- Application launcher (`app_launcher.rs`, id `app-torchsnap-launcher`): discovers installed applications through the `InstalledApps` port, which the app implements over the platform's `AppDiscovery` (Spotlight and `Info.plist` on macOS), takes application icons from NSWorkspace into the host's `IconCache` as WebP, and refreshes on a host thread every 5 minutes. Settled: it moves over the `launchables` interface below, after the system settings.
- System preferences (`system_preferences.rs`, id `app-torchsnap-system-preferences`): lists the settings panes through `SettingsDiscovery`, with their icons, and opens a pane through the same trait. Settled: it moves first, over the same interface.

All of them also take host services through traits (`crates/torchsnap-builtin-gadgets/src/ports/`); a WASM gadget gets the same through capabilities, so each trait is a candidate for a capability or a reason to stay.

## The interface for applications and settings panes

An application and a settings pane are the same to a gadget: an id, a name, further search words and an icon, and the user opens it. On Linux both are `.desktop` entries. One WIT interface therefore serves both gadgets, under the working title `launchables`:

- `start-list` and `take-list` list everything of one kind, `application` or `settings-pane`, as a request like `start-fetch` and `take-fetch` of `website-metadata`.
- `open` opens one of them by kind and id. It follows a user action within 30 seconds, as the `opener` does, and takes only an id that the host's last successful scan of that kind found.
- The manifest grants each kind by name, and the install review shows one line per kind.
- One new icon variant draws the icon of either kind. The gadget never holds the picture.

The host makes the ids, and they stay as they are today, so the launcher keeps its use history: the bundle path of an application and the bundle identifier of a pane on macOS, the desktop file ID of both on Linux. To a gadget an id is a text it hands back unchanged. A path to reveal is a field of its own.

Each gadget holds its own list and decides when to ask for a new one. The host scans only when asked. It keeps the table from id to path of the last successful scan and the icon files, and both serve every gadget.

Alternatives that were left out:

- An interface for settings panes alone would leave the application launcher in need of a second one of the same shape.
- A directory listing in `filesystem` would move the platform code into the gadgets: `Info.plist` files and name tables on macOS, the rules for `.desktop` files on Linux. The icons and the start of an entry would still need the host, and the permission to read system folders is wider.
- `opener.open-path` does not start a `.desktop` file. It would let every gadget with that permission run any such file, and a pane on macOS has no path that opens it.

## Context for the session

- The WASM gadgets in the repository: calculator, bangs, emoji-picker, open-url, awake, dictionary, calendar, commands and system commands (bundled), plus hello-world, zerotier and the template `com-example-template` under `gadgets/`.
- The WIT interfaces a gadget can import are in `gadgets/gadget-sdk/wit/deps/host/host.wit`: logging, clipboard (write only), app-commands, system-actions, dark-mode, sql-storage, frecency, settings, opener, requests, http, filesystem, assets, command, platform, path-resolver, website-metadata, and the `ui-host` import.
- Open work that bears on it: the native view host and `ui-host.notify` (clipboard todo below), the twin platform traits (`01M8MJN4F1P8QYT5VGHECMVA8G-move-the-service-traits-the-built-in-gadgets-and-the-platform-crate.md`), the notification host API for WASM gadgets (`01M414X1HQ141VAAEC7AJ0Y7X6-add-a-notification-host-api-for-wasm-gadgets.md`).
- If many native gadgets move, the traits of `crates/torchsnap-builtin-gadgets/src/ports/` and the adapters over them in `torchsnap-app` shrink or go, which changes the weighing of the platform-traits todo.
- What the shared trait costs (counted outside tests on 2026-12-26, cleanup review): of the methods of `Gadget` in `crates/torchsnap-gadget-services/src/host_api/gadget_contract.rs`, nine are overridden by the WASM bridge alone (`abort_start`, `abort_calls`, `begin_shutdown` apart from the native view wrapper, `disable_by`, `set_crash_hook`, `set_host_notes`, `set_effect_sink`, `may_offer_inline`, `answers_root_query`); `has_disable` is overridden by three native gadgets only to say "skip me at quit"; `ui()` by the clipboard gadget alone. If every native gadget moves, the trait can shrink to what the bridge needs, or the host can hold the bridge type directly.
- The application launcher and the system preferences gadget repeat each other (read on 2026-12-26): the settings page with one "Rescan now" button, the reply of `rescan`, the text that counts what was found, and the loop that draws and caches icons (`extract_icons` and `cache_pane_icons`). A shared helper was considered and left out, as both gadgets may move. If they stay native, reconsider it.

## Changes a decision

Noted in the cleanup review of 2026-12-26. The goal of 2026-11-30 stands in this todo only. ADR 0008 ("One `Gadget` trait"), ADR 0015 ("A native gadget returns its page from `Gadget::settings_page()`") and ADR 0046 ("Native gadgets keep `entries()`") describe native gadgets as a second kind that stays. Whoever adds a gadget feature after reading them builds it twice.

The investigation ends in an ADR that amends these three. If its result confirms the goal, the text could be:

"A gadget is a WASM gadget. A native gadget stays only while it needs a capability that WASM gadgets do not have, and its module documentation names that capability. A new gadget feature is built for WASM gadgets, and for native ones only when a native gadget that stays needs it. The native view host goes with the last native gadget that has a view."

If most of them have to stay, the ADR says that instead. Lost would be the freedom to write a quick gadget in the app itself.

## Open questions

- Which new capabilities does the clipboard history need?
- What does each move cost in start time and memory, as a WASM instance per gadget replaces a Rust struct?
- Should some capabilities be open only to gadgets we have signed? See the idea below.

## Idea for discussion: capabilities only for signed gadgets

Raised by Jakob on 2026-12-14 as one possible way, not decided. Some things a gadget may want to do are too sensitive to offer every WASM gadget; watching the clipboard is one, and there is no good answer for it yet. Such a capability could be open only to gadgets that carry a particular signature of ours, meaning gadgets we have approved for it. Those could be our own gadgets that need it, or later third-party gadgets that went through a review with us, which we then sign because what they do with it is fine. That would let a native gadget move to WASM even where it needs one of these capabilities. The session should weigh it against the other ways to offer such a capability, or none.

## Decisions

- Jakob, asqr round 95, 2026-11-30: the goal is to replace every native gadget with a WASM gadget where that is sensibly possible, fairly soon, starting with a session that assesses each one.
- Jakob, 2026-12-29: the system settings move first, then the application launcher, both over one shared interface instead of one per gadget. The clipboard history comes last.
- Jakob, 2026-12-29: the application list is refreshed as today, by a search that finds it older than 5 minutes, not by a timer that runs while nobody uses Torchsnap.

## Relations

- Relates to: [Work out what the clipboard history needs to become a WASM gadget](01M8MKPGG152CAW8KQ2Z5KRE7V-work-out-what-the-clipboard-history-needs-to-become-a-wasm-gadget.md), the clipboard history is the first and largest case
