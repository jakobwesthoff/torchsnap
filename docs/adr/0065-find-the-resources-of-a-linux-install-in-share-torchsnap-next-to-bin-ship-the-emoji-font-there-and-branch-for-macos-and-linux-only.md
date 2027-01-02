# 65. Find the resources of a Linux install in share/torchsnap next to bin, ship the emoji font there and branch for macOS and Linux only

Date: 2026-12-10

## Status

Accepted

Amends [18. Distribute gadgets as archives, bundled or installed through a review queue](0018-distribute-gadgets-as-archives-bundled-or-installed-through-a-review-queue.md)

Amends [55. Run the screenshot tests with the other tests in nextest groups and leave them out of CI by a profile](0055-run-the-screenshot-tests-with-the-other-tests-in-nextest-groups-and-leave-them-out-of-ci-by-a-profile.md)

Amends [14. Embed the fonts and the Heroicons, resolve shipped files by name and let gadgets name icons the host resolves](0014-embed-the-fonts-and-the-heroicons-resolve-shipped-files-by-name-and-let-gadgets-name-icons-the-host-resolves.md)

Amended by [68. Choose each Linux service's implementation from what the desktop session offers, once at start](0068-choose-each-linux-service-s-implementation-from-what-the-desktop-session-offers-once-at-start.md): one place, `linux::build`, chooses the Linux services at start from what the desktop session offers.

Amended by [94. Keep the list of the macOS bundle's resources in the packaging file alone](0094-keep-the-list-of-the-macos-bundle-s-resources-in-the-packaging-file-alone.md): `REQUIRED_RESOURCES` is gone, and `required-resources.txt` alone lists the files of the macOS bundle.

## Context

Under ADR 14 the macOS implementation of `Resources` finds the shipped
files in the directory `TORCHSNAP_RESOURCE_DIR` names, in
`Contents/Resources` of the bundle the binary sits in, and in debug
builds in the checkout. On Linux `Resources` was the `Unsupported` one,
which has no resource directory and no checkout fallback. A release
build found neither the bundled gadgets, the mascot pack nor the
acknowledgements, and a debug build found neither the mascot set nor
`THIRD-PARTY-NOTICES` in the checkout.

The first Linux release ships an AppImage and a tarball of one layout,
and distribution packages may follow. The compile helper is found next
to the executable (`Program::bundled`), on every system.

The app picks the platform implementation by target in one place,
`crates/torchsnap-app/src/app/platform.rs`. The library crates are also
checked for Windows in CI and by `just check-portable`; the app crate is
not.

GPUI 0.3.0 draws colour glyphs from COLRv0 layers or from bitmaps (CBDT,
sbix) only. Fedora's emoji font is COLRv1 only, and GPUI draws its
emoji as blank space. When two faces named "Noto Color Emoji" are
present, the COLRv1 one wins.

## Decision

**The Linux layout.** A Linux install is a prefix with the executable and
the helper in `bin/` and the resource directory in `share/torchsnap/`,
for the AppImage, the tarball and later distribution packages. Both are
found relative to the executable, so the prefix can lie anywhere.
`share/torchsnap/` holds the files under the names they have in
`Contents/Resources` (`ResourceName::bundle_path`).

**One lookup for both systems.** `ResourceLookup` in
`crates/torchsnap-platform/src/resources.rs` is the `Resources` of macOS
and Linux. It looks in the order of ADR 14: the override, the resource
directory of the install, the debug checkout. An `InstallLayout` names
the directory the executable sits in and the resource directory below
its parent: `APP_BUNDLE` is `MacOS` with `Resources`, `UNIX_PREFIX` is
`bin` with `share/torchsnap`. Each system's `platform()` passes its
layout, which is the only part of the lookup that differs per system.
An executable in the layout's executable directory whose resource
directory is missing is a broken install: the lookup logs a warning that
names the expected path and has no other fallback.

**The emoji font.** Torchsnap ships the bitmap (CBDT) `NotoColorEmoji.ttf`
of `googlefonts/noto-emoji` (release `v2026-09-24-unicode18_0`, version
2.057, SIL Open Font License 1.1, which names no Reserved Font Name)
with its family renamed to "Torchsnap Emoji". Because of the new family
name no COLRv1 "Noto Color Emoji" on the system wins over it. The letter
"m" is mapped to the font's empty space glyph, as GPUI takes a font as a
fallback only when it has an "m". The file
is `assets/fonts/TorchsnapEmoji.ttf`. Nothing is installed on the
user's system. The licence text is `assets/fonts/NotoColorEmoji-OFL.txt`,
the file has an entry in `THIRD-PARTY-NOTICES`, and the commands that
made it are in the module comment of `crates/torchsnap-ui/src/assets.rs`.

The font is not embedded in the binary. It is the resource
`ResourceName::EmojiFont`: the file `fonts/TorchsnapEmoji.ttf` in the
resource directory of a Linux install and
`assets/fonts/TorchsnapEmoji.ttf` in a checkout, found by the lookup
above like the mascots. This keeps the font, about 10 MB, out of the
executable. The resource directory of a Linux install thus holds one file
under a name that the macOS `Contents/Resources` does not have.

`AppStart::platform` calls `load_emoji_font` on Linux only, which
registers the file with GPUI's text system. When the install has no such
file, or the text system refuses it, the app logs one warning line and
starts without emoji. `window_root` names "Torchsnap Emoji" in
`font_fallbacks` after Inter on Linux, and names no fallback on macOS.
The macOS bundle does not ship the font: it is not in
`ResourceName::ALL`, the list of the names every install ships, which
the macOS bundle check uses. The Linux bundle copies the font (ADR 70).

On Linux the screenshot harness registers the font from the checkout
(`assets/fonts/TorchsnapEmoji.ttf`) and panics when the checkout lacks
it.

**macOS and Linux only.** The app branches for exactly macOS
(`cfg(target_os = "macos")`) and Linux (`cfg(target_os = "linux")`) and
has no placeholder for other systems, since it is not compiled for them.
The library crates compile on every target CI checks, Windows included,
through `cfg(unix)` and `cfg(target_os = "linux")` gating and
`Platform::unsupported()`, without code written ahead for Windows.
Windows gets its own branch when it is supported.

## Consequences

- The macOS lookup keeps its order and its paths; its tests run on Linux
  as well, since `resources.rs` compiles on every target.
- A debug build on Linux finds the mascot set and `THIRD-PARTY-NOTICES`
  in the checkout, as on macOS.
- `TORCHSNAP_RESOURCE_DIR` names a directory laid out like
  `share/torchsnap` on Linux.
- The list of required files of a Linux package is part of the Linux
  packaging; `REQUIRED_RESOURCES` stays the list of the macOS bundle.
- Whether an AppImage in extract-and-run mode finds `share/torchsnap`
  has not been tried.
- A Linux install without `share/torchsnap/fonts/TorchsnapEmoji.ttf`
  draws emoji as blank space and logs one warning.
- A Linux machine needs no font under `/usr/local/share` to run the
  screenshot tests.
