# Emojibase data

The emoji picker compiles these files into its WASM binary with
`include_str!`. They are copies, unchanged, of the npm package
`emojibase-data` 18.0.0 (MIT, Miles Johnson, `LICENSE` here):

| File here | File in the package |
|---|---|
| `data.json` | `en/data.json` |
| `shortcodes/github.json` | `en/shortcodes/github.json` |
| `shortcodes/emojibase.json` | `en/shortcodes/emojibase.json` |

They live under `src/` because `just package-gadget` leaves `src/` out
of the `.torchsnap` archive; the gadget needs them only at compile time.

To update, take the three files and `LICENSE` from the new release of
the package, for example from `https://registry.npmjs.org/emojibase-data/-/emojibase-data-<version>.tgz`,
check the licence of that version, and change the version above.
