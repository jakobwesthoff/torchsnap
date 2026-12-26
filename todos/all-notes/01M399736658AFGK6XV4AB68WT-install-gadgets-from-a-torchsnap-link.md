---
title: "Install gadgets from a torchsnap:// link"
kind: feature
component: gadget-host
horizon: someday
---
# Install gadgets from a torchsnap:// link

Torchsnap should be able to install a gadget from a `torchsnap://` link.
The feature is parked until there is a distribution story (docs install
buttons, a gadget directory), and it needs an ADR before implementation.
The design decisions below were made on 2026-09-24 and go into that ADR.

## Revisit when

There is a distribution story: docs install buttons or a gadget
directory.

## Goal

An "Install in Torchsnap" button on a web page (the docs site, a
gadget's README, a future gadget directory) opens Torchsnap. Torchsnap
downloads the archive, shows the review dialog, and installs on
confirmation. It saves the user the download, find-in-Finder and
double-click steps.

## Building blocks

- The install queue (`crates/torchsnap-install/src/`). The URL
  scheme adds an origin next to `InstallOrigin::OsOpenFile` and a remote
  source; the download replaces the copy in the staging step (same 16 MiB
  cap, `MAX_ARCHIVE_BYTES` in `crates/torchsnap-install/src/staging.rs`).
- The install review of the settings window
  (`crates/torchsnap-app/src/windows/settings/install/`), shown for every
  install anyway.
- The command-line intake (`archive_path` in
  `crates/torchsnap-install/src/intake.rs`), which takes
  `file://` URLs and paths today and rejects an `https://` argument, and
  the forwarding of a second launch's arguments through the
  `SingleInstance` trait of `crates/torchsnap-platform`.

## How the OS delivers it

- **macOS.** The scheme is registered by `CFBundleURLTypes` in
  `packaging/macos/Info.plist.in` (today the file only declares
  `CFBundleDocumentTypes`, ADR 0018). Registration cannot happen at
  runtime, so a link works only for the bundled app in `/Applications`. The
  URL reaches the app the way an opened archive does: `register` in
  `crates/torchsnap-app/src/bridge/open_intake.rs` hands the URLs of
  `Application::on_open_urls` to `paths_from_urls`, which takes `file://`
  and logs and drops every other scheme. A `torchsnap://` branch goes
  there.
- **Linux and Windows.** `x-scheme-handler/<scheme>` in the `.desktop`
  file, and runtime registration for dev builds and AppImage (moving an
  AppImage invalidates the registration). The URL arrives in argv, and on a
  running instance through the single-instance forwarding.

The bulk of this work (URL parsing, download, trust) is
platform-independent. That is why this is one todo with platform notes
rather than a macOS/Linux split.

The macOS route was read on 2026-12-26, every other path and symbol
above on 2026-11-20.

## Decisions (2026-09-24)

- **Direct URL:** `torchsnap://install?url=https%3A%2F%2F…/foo.torchsnap`.
  Works today with GitHub release assets and needs no registry. A
  registry-based `torchsnap://install/<gadget-id>` was considered and
  not chosen.
- **Ask, then download.** A first prompt names the URL and host
  ("Download gadget from github.com?"). Only after that does
  Torchsnap download, then the normal review follows. No web page can
  make Torchsnap fetch anything without a click.
- **Any HTTPS host**, with the final host after redirects shown
  prominently. No allowlist.
- **Optional integrity parameter:** `&sha256=<hex>`, checked after
  download. This only protects against a swapped file between link and
  download. The page that shows the link also picks the hash, so it
  proves nothing about who built the gadget.
- **Path namespace.** Keep `install` as one verb among possible future
  ones (e.g. `torchsnap://settings/<gadget-id>`), and reject unknown
  verbs.

## Trust and security points for the ADR

- **ADR 0019 asks for this.** It defers signing and names "a
  distribution channel beyond direct download" as a revisit trigger.
  Its other trigger, network and filesystem imports, has already
  fired: the HTTP (ADR 0020) and command (ADR 0021) APIs exist. The
  ADR for this feature has to revisit ADR 0019, not route around it.
- **Any web page can fire the link.** Browsers ask the first time,
  and many offer "always allow" for the site. After that, a page can
  trigger installs without a click. So the review dialog is
  mandatory for this origin. Collapse repeated requests while a
  dialog is open, and never queue unbounded requests from links.
- **Download rules.**
  - HTTPS only.
  - Redirects allowed, since GitHub release asset links redirect to
    another host. Show the final host in the dialog.
  - The 16 MiB staging cap, enforced while streaming.
  - Timeout and progress UI.
  - Never trust `Content-Type`.
  - `reqwest` with rustls is already a dependency
    (`crates/torchsnap-gadget-services/Cargo.toml`, also `crates/torchsnap-updates/Cargo.toml`).
- **Scheme hijacking.** Any other app can also claim `torchsnap://`,
  and the OS then picks one. Links carry only public download URLs,
  so the impact is low as long as nothing secret ever goes into a
  link. Write that down as a rule.

## Web and docs side

- `torchsnap-web` (landing page, `web/src/landing/hero/Hero.astro`
  links the DMG) and `torchsnap-docs` (gadget docs) contain no
  `.torchsnap` downloads today. Whoever adds install buttons needs a
  fallback: if Torchsnap is not installed, the link does nothing
  visible. Show a plain "download the `.torchsnap`" link next to the
  button.
- Document the URL format for gadget authors in
  `torchsnap-docs/src/content/docs/development/packaging.mdx`.

## Done when

- The ADR is accepted.
- A link on a test page installs a gadget from a GitHub release on
  macOS through the review dialog, with the app running and not
  running.
- The same works on Linux.
- A page firing the link repeatedly causes no dialog pile-up or
  unbounded downloads.

## Relations

- Relates to: [Register the .torchsnap file type at runtime for Linux AppImage builds](01M399736658AFGK6XV4AB68WS-register-the-torchsnap-file-type-at-runtime-for-linux-appimage-builds.md), the same AppImage registration limit that affects the deep link
