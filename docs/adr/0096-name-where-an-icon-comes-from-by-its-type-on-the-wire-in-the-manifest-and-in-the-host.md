# 96. Name where an icon comes from by its type on the wire, in the manifest and in the host

Date: 2026-12-28

## Status

Accepted

Amends [14. Embed the fonts and the Heroicons, resolve shipped files by name and let gadgets name icons the host resolves](0014-embed-the-fonts-and-the-heroicons-resolve-shipped-files-by-name-and-let-gadgets-name-icons-the-host-resolves.md)

Amends [26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages](0026-version-the-gadget-api-in-lockstep-declare-it-in-the-manifest-and-evolve-the-interfaces-additively-in-two-packages.md)

Amends [39. Cross threads through a main-thread queue, reach core through one port per model and run blocking calls on core's pools](0039-cross-threads-through-a-main-thread-queue-reach-core-through-one-port-per-model-and-run-blocking-calls-on-core-s-pools.md)

Amended by [106. List and open applications and settings panes through one interface](0106-list-and-open-applications-and-settings-panes-through-one-interface.md): the wire `Icon` gets the variant `Launchable`, so a gadget's row can show the template icon of a settings pane.

## Context

One string variant, `Icon::AssetIcon`, held a path inside a gadget's
package, a `torchsnap-favicon://` URL of the host, the
`torchsnap-gadget://` URL the runtime rewrote a package path into, or the
path of a file in the host's icon cache. A fifth form,
`torchsnap-template-icon://`, named the SVG of a system settings pane.
The app told them apart again by prefix, and `LauncherPort::is_host_icon`
proved by the path that a file lay in the icon cache.

## Decision

- The wire `Icon` has one variant for each origin: `Hero`, `Emoji`,
  `Asset`, `Favicon`, `App` and `Data`. Their JSON tags are `hero`,
  `emoji`, `asset`, `favicon`, `app` and `data`.
- `Favicon` holds `<64 hex digits>.<extension>`, with no scheme. The type
  is a hint only: a gadget can write any text there, so the host checks the
  shape and the extension and builds its own reference from them.
- A gadget needs the `website-metadata` permission to draw a favicon.
- In the WIT, `cache-entry.favicon` is an `option<favicon>`, a record with
  one field. A type alias would be a plain `String` in the bindings and
  keep nothing apart.
- A manifest's icon is parsed once, into `GadgetIcon::{Hero, Emoji, Asset,
  Data}`. Its text form stays.
- Past the runtime's icon gate an icon is an `EntryIcon`: `Hero`, `Emoji`,
  `Data`, `GadgetFile`, `Favicon`, `Cached` or `Template`. Only the icon
  cache builds the value of `Cached`.
- `EntryIcon` has no `App` variant. The gate turns an app icon into a
  `Cached` one or drops it.
- The `torchsnap-gadget://`, `torchsnap-favicon://` and
  `torchsnap-template-icon://` forms are removed. A template icon is
  `EntryIcon::Template`.
- An icon the host's icon cache made is `EntryIcon::Cached`, which decodes
  on core's pool, every other icon on the image pool.
  `LauncherPort::is_host_icon` is removed.
- The gadget API is 0.18.

## Consequences

- A gadget built for 0.17 no longer loads.
- A gadget's source changes with the SDK: the variants are renamed, and a
  favicon is a `Favicon` instead of a `String`.
- The compiler names every place that has to handle a new origin, the two
  picture lists included (`Icon::is_picture`, `EntryIcon::is_picture`).
