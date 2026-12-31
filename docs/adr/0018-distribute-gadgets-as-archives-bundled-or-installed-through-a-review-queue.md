# 18. Distribute gadgets as archives, bundled or installed through a review queue

Date: 2026-04-17

## Status

Accepted

Amends [19. Bound a gadget by its component imports and manifest permissions, guard its paths and defer signing](0019-bound-a-gadget-by-its-component-imports-and-manifest-permissions-guard-its-paths-and-defer-signing.md)

Amended by [21. Run commands only as the manifest rules grant, bind them to what the install review shows and resolve the program at each call](0021-run-commands-only-as-the-manifest-rules-grant-bind-them-to-what-the-install-review-shows-and-resolve-the-program-at-each-call.md): the review shows each command rule with its folder, variables and limits, and a gadget can do no more than it shows.

Amended by [24. Assemble, sign, notarize and package the macOS release as one Apple silicon DMG and publish releases locally](0024-assemble-sign-notarize-and-package-the-macos-release-as-one-apple-silicon-dmg-and-publish-releases-locally.md): the file type is registered in the `Info.plist` template under `packaging/macos/`, as no Tauri bundler writes it.

Amended by [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md): the review names a database bound other than 256 MiB, and a raised bound counts as a changed permission.

Amended by [64. Put the log, the crash report, the settings and the compile cache in the platform's directories](0064-put-the-log-the-crash-report-the-settings-and-the-compile-cache-in-the-platform-s-directories.md): an uninstall removes the gadget's compiled code from the app's cache directory too.

Amended by [65. Find the resources of a Linux install in share/torchsnap next to bin, ship the emoji font there and branch for macOS and Linux only](0065-find-the-resources-of-a-linux-install-in-share-torchsnap-next-to-bin-ship-the-emoji-font-there-and-branch-for-macos-and-linux-only.md): on Linux the bundled gadgets lie in `share/torchsnap/gadgets/`.

## Context

Two distribution needs have to be met together. A curated set of gadgets
ships inside the application bundle, so the first start has what users expect
of a launcher. Users and third parties also install their own gadgets, as a
`.torchsnap` archive (a zip) they downloaded. Such an archive reaches
Torchsnap from several places: the file picker and the drop zone of the
Gadgets settings page, a file opened from Finder, and a path on the command
line. A gadget can ask to run commands, reach HTTP origins, read files and
open paths, so the user has to see what an archive asks for before it is
installed.

## Decision

**Three roots hold gadgets, in this order of precedence.**

1. System: the `gadgets/` resource directory, the bundle's
   `Contents/Resources/gadgets/` on macOS and `share/torchsnap/gadgets/` of
   a Linux install (ADR 65), filled from
   `target/bundled-gadgets/` by `just stage-bundled-gadgets`, which builds the
   ids listed in `gadgets/bundled.toml`. A gadget missing from the list is not
   bundled.
2. Dev: `gadgets/` of the checkout, in debug builds only. The branch does not
   exist in release builds.
3. User: `<app_data_dir>/gadgets/`, the install target for `.torchsnap`
   archives.

Inside a root an archive `foo.torchsnap` wins over a directory `foo/`. Across
roots the first root that registers an id wins and later duplicates are
skipped with a warning. Gadget code lives in these roots and gadget state
lives under `gadget-home/<id>/` (ADR 9), so the install and uninstall flow owns
the roots alone.

**One queue for every entry point.** Every archive, from the settings file
picker, the drop zone, a file macOS asks the app to open and a path on the
command line (including the paths a second launch hands to the running
instance), goes into one install queue (`torchsnap-install`). The control
socket submits no installs.

**Staged copies.** Each request copies its archive into
`<app_cache_dir>/install-staging/<ulid>.torchsnap` and parses that copy with
`ArchiveSource::open`, which validates the zip and the manifest. The review
and the install use the staged copy. Archives larger than 16 MiB are rejected
at staging, and leftover staged files are removed at startup.

**A review for every request.** Before anything is installed, the Gadgets
settings section shows each request in arrival order. The settings window opens
on that section when requests arrive from outside it. The review shows the
gadget's name, version, id, description and file path, and on macOS where the
file was downloaded from, read from the `com.apple.metadata:kMDItemWhereFroms`
and `com.apple.quarantine` extended attributes when present. Every permission
is its own item, one per HTTP origin, filesystem pattern, opener scheme,
command rule and flag, with a severity: command rules, the HTTP origin `*`, HTTP
destinations on this computer or the local network, and opening paths are
warnings. The items are grouped by what they touch, such as programs, network,
files or the gadget's own data. A group
with a warning item is labelled "Broad access". A replace shows which
permissions are new and which the new version no longer asks for. The gadget
cards of the Gadgets section show the same groups for every loaded WASM
gadget. Confirming a request decides again under the queue and pending-changes
locks. If the result differs from what the review showed, the request fails
and nothing is installed. The review is shown whatever the source of the file.
A gadget's permissions are bound to what the review shows (ADR 21).

**Replace and downgrade.** Installing an id that is already installed as a user
gadget replaces it and keeps its data and settings. The review names the
installed and the incoming version and says whether it is an upgrade, the same
version or a downgrade. Downgrades are allowed with a warning. A replace is
refused when the installed gadget is a directory under `gadgets/` instead of an
archive, or when the incoming version declares fewer SQL migrations than the
installed one, since opening a database whose version is ahead of the
migration list fails and stops the gadget from loading. A replace renames the
new copy over `<id>.torchsnap`, and an uninstall removes the archive. A
gadget that holds the old file open keeps reading it.

**The restart is deferred, and there is no undo.** The set of loaded gadgets is
fixed at start, so an install, replace or uninstall takes effect after a
restart. Torchsnap does not restart by itself after a confirmed install, since
that would cut a running keep-awake session or an open view. The Gadgets page
shows each pending change on the gadget's row, dimmed except for a replace
whose running version stays usable, with a note that names the change and the
version it brings. Installs of new ids get their own row. A row removed on
restart has no button in its trailing slot, and any other row with a pending
change shows Uninstall. While any change is pending, a bar shows how many there
are and offers "Restart now", which writes `<app_data_dir>/.reopen-gadget-settings`
and restarts the app. The next start removes the marker and opens Settings on
the Gadgets section. A user who regrets a replace or an uninstall installs the
old archive again.

**Uninstall cleanup.** An uninstall leaves the marker `gadgets/.<id>.uninstall`.
At the next start, before the settings are initialized and before any gadget
loads, the gadget's `gadget-home/<id>/` tree, its compile cache
`<app cache dir>/compile-cache/<id>/` (ADR 64), its usage history and its
`enabled.<id>` and `gadgets.<id>.*` settings are deleted and the marker is
removed. An uninstall
followed by an install of the same id keeps the marker, so the restart deletes
the old data and loads the new archive on empty data (`Reinstalled`), while a
replace (`Replaced`) keeps the data. The Gadgets page words the two
differently.

**The file type.** The bundle registers `.torchsnap` so that Finder hands the
archive to the queue (`packaging/macos/Info.plist.in`):

| Key | Value |
|---|---|
| Exported type identifier (UTI) | `app.torchsnap.gadget` |
| Conforms to | `public.data` only |
| MIME type | `application/vnd.torchsnap.gadget+zip` |
| Extension | `torchsnap` |
| Type name | `Torchsnap Gadget` |
| `CFBundleTypeRole` | `Viewer` |
| `LSHandlerRank` | `Owner` |
| Document icon | `gadget-document.icns`, a page carrying the app icon |

The type does not declare zip conformance, although the MIME type keeps the
`+zip` suffix. `tools/verify-bundle` checks every value in a built bundle. The
type exists only in bundled builds.

## Consequences

- Installs and uninstalls take effect after a restart.
- A gadget that is uninstalled keeps its data on disk until the next start.
- Release builds ship the gadgets of `gadgets/bundled.toml` and nothing else,
  and a release without that file ships none.
- A `.prev` file that an earlier build left in `gadgets/` is not touched.
