# 78. Custom gadget views are out of scope until their UI is designed

Date: 2026-11-16

## Status

Accepted

Amended by [114. Describe gadget UI as a declarative tree of generic host components](0114-describe-gadget-ui-as-a-declarative-tree-of-generic-host-components.md)

Amended by [120. Show one gadget-drawn inline view above the results](0120-show-one-gadget-drawn-inline-view-above-the-results.md)

Amended by [124. Run launcher views as gadget
sessions](0124-run-launcher-views-as-gadget-sessions.md)

Supersedes [13. Allow plugins to provide custom UI components for the result area](0013-allow-plugins-to-provide-custom-ui-components-for-the-result-area.md)

Supersedes [16. Allow plugins to stream live updates to their frontend component](0016-allow-plugins-to-stream-live-updates-to-their-frontend-component.md) (the frontend half)

Supersedes [22. Use named view resolution for plugin UI components](0022-use-named-view-resolution-for-plugin-ui-components.md)

Supersedes [28. Plugin component contract via context and grouped hooks](0028-plugin-component-contract-via-context-and-grouped-hooks.md)

Amends [21. Extend SearchResponse with inline UI and structured variants](0021-extend-search-response-with-inline-ui-and-structured-variants.md) (`CustomUI` and `InlineUI` show their result rows)

Amends [36. Plugin trust model and deferred signing](0036-plugin-trust-model-and-deferred-signing.md) (`frontend.*` manifest fields are ignored and no longer checked)

Amends [56. Version the WIT contract and both gadget SDKs in lockstep](0056-version-the-wit-contract-and-both-gadget-sdks-in-lockstep.md) (the TypeScript SDK is gone; the WIT and the Rust SDK keep one version)

## Context

Gadget views were React components in a gadget's `frontend/` folder,
built with Vite against the TypeScript SDK `@torchsnap/gadget-sdk`. The
launcher mounted them in place of the result list or above it (ADR 13,
21, 22), the settings window mounted a gadget's settings panel, and the
components reached the host through the SDK's context and hooks
(ADR 28) and through the message channel, which could also stream
updates to a mounted view (ADR 16).

The GPUI build (ADR 73) has no web view, so none of this runs there.
Gadget settings became pages the host draws from the manifest
(ADR 77). The launcher views have no replacement: until the gadget UI
is designed, which a real release needs anyway, the calculator and the
clipboard history may not work in the launcher.

## Decision

No host for gadget views is built. Gadgets have no `frontend/` folder,
and the repository has no TypeScript SDK.

- A search response `CustomUI` or `InlineUI` shows its result rows. Its
  view name and data are not used.
- The post action `ShowCustomUI` keeps the launcher open and shows
  "<entry title>: view not available yet" in the footer. A request to
  open the launcher with a gadget view is logged and shows nothing.
- The manifest parser accepts `[frontend]` and its subtables and ignores
  them, so a manifest written for views still loads. The host reads no
  file a `frontend.*` field names, so it does not check those paths
  either.
- The gadgets in the repository carry no `[frontend]` table. The
  settings of the bundled gadgets that had a React panel are declared
  as a settings page (ADR 77). ZeroTier, which is not bundled, gets
  none: its list of remembered networks with an action per row is
  outside that schema. The template shows a settings page instead of a
  view.
- The WIT package and the Rust SDK keep one version (ADR 56 without the
  TypeScript SDK).
- The message names only the React panels sent (`stats`,
  `clear_history` and `refresh`) are gone; the settings pages send
  `settings_stats`, `settings_clear_history` and `settings_refresh`.

Custom views return only with a design for gadget UI.

## Consequences

- Gadgets whose launcher experience was a view show rows only. The
  calculator lists its history rows behind its prefix and shows no
  result, and the inline result for math typed without the prefix is
  gone. The emoji picker's emoji are result rows instead of a grid. The
  clipboard history's entry shows the footer line.
- ZeroTier's token override cannot be set from the UI.
- A gadget is Rust code and a manifest; building one needs no bun.
- The message channel stays, without a view that streams through it.
