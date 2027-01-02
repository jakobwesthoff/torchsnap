# Emojibase data

The emoji picker compiles these files into its WASM binary with
`include_str!`. They are copies, unchanged, of the npm package
`emojibase-data` 18.0.0 (MIT, Miles Johnson, `LICENSE` here):

| File here | File in the package |
|---|---|
| `data.json` | `en/data.json` |
| `shortcodes/github.json` | `en/shortcodes/github.json` |
| `shortcodes/emojibase.json` | `en/shortcodes/emojibase.json` |

They live under `src/` because `just bundle-gadget` leaves `src/` out
of the `.torchsnap` archive; the gadget needs them only at compile time.

To update, run `tools/update-emojibase <version>`. It downloads that release of the package from the npm
registry, checks its sha512 integrity and that its licence is MIT, copies
the three files and `LICENSE` here and changes the version above and in
`THIRD-PARTY-NOTICES`. The licence text stands there as well, so correct it by
hand if it changed. Then build the gadget and read the diff, since a
new Emoji release can change the JSON shapes the gadget parses.
