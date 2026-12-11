# 85. Ship a renamed bitmap emoji font as a resource file of the Linux install

Date: 2026-12-11

## Status

Accepted

Amends [58. Run the screenshot tests with the other tests in nextest groups and leave them out of CI by a profile](0058-run-the-screenshot-tests-with-the-other-tests-in-nextest-groups-and-leave-them-out-of-ci-by-a-profile.md)

Amends [78. Find the resources of a Linux install in share/torchsnap next to bin, and branch for macOS and Linux only](0078-find-the-resources-of-a-linux-install-in-share-torchsnap-next-to-bin-and-branch-for-macos-and-linux-only.md)

## Context

GPUI 0.3.0 draws colour glyphs from COLRv0 layers or from bitmaps (CBDT,
sbix) only. Fedora's emoji font is COLRv1 only, and GPUI draws its
emoji as blank space. When two faces named "Noto Color Emoji" are
present, the COLRv1 one wins.

The screenshot harness on Linux read an emoji font from
`/usr/local/share/torchsnap-test-fonts/NotoColorEmoji.ttf` and
panicked without it (ADR 58 names that path in its consequences).

## Decision

**The font.** Torchsnap ships the bitmap (CBDT) `NotoColorEmoji.ttf` of
`googlefonts/noto-emoji` (release `v2026-09-24-unicode18_0`, version
2.057, SIL Open Font License 1.1, which names no Reserved Font Name)
with its family renamed to "Torchsnap Emoji". Because of the new family
name no COLRv1 "Noto Color Emoji" on the system wins over it. The file
is `assets/fonts/TorchsnapEmoji.ttf`. Nothing is installed on the
user's system. The licence text is `assets/fonts/NotoColorEmoji-OFL.txt`,
the file has an entry in `THIRD-PARTY-NOTICES`, and the commands that
made it are in the module comment of `crates/torchsnap-ui/src/assets.rs`.

**A resource file, not an embedded one.** The font is not embedded in the
binary. It is the resource `ResourceName::EmojiFont`: the file
`fonts/TorchsnapEmoji.ttf` in the resource directory of a Linux install
(`share/torchsnap/`, ADR 78) and `assets/fonts/TorchsnapEmoji.ttf` in a
checkout. The lookup of ADR 78 finds it like the mascots.
This keeps the font, about 10 MB, out of the executable: it lies next
to the mascots as one more file the install ships.

**Loaded at start on Linux only.** `AppStart::platform` calls
`load_emoji_font` on Linux, which registers the file with GPUI's text
system. When the install has no such file, or the text system refuses it,
the app logs one warning line and starts without emoji. `window_root`
names "Torchsnap Emoji" in `font_fallbacks` after Inter on Linux, and
names no fallback on macOS.

**macOS.** The macOS bundle does not ship the font. It is not in
`ResourceName::ALL`, the list of the names every install ships, which
the macOS bundle check uses. The Linux package recipe has to copy the
font, which does not exist yet (todo
`01M9FYQ1AQRSPYT5TRHR0ADQ75-build-bundle-and-verify-a-linux-release.md`).

**The screenshot harness.** On Linux the harness registers the font
from the checkout (`assets/fonts/TorchsnapEmoji.ttf`) and panics when
the checkout lacks it. `LINUX_EMOJI_FONT` and the setup under
`/usr/local/share/torchsnap-test-fonts/` are gone, so the consequence of
ADR 58 about that path no longer holds.

**What changes in ADR 78.** The resource directory of a Linux install
holds one file under a name that the macOS `Contents/Resources` does not
have, `fonts/TorchsnapEmoji.ttf`. `REQUIRED_RESOURCES` stays the list of
the macOS bundle.

## Consequences

- A Linux install without `share/torchsnap/fonts/TorchsnapEmoji.ttf`
  draws emoji as blank space and logs one warning.
- A Linux machine needs no font under `/usr/local/share` to run the
  screenshot tests.
