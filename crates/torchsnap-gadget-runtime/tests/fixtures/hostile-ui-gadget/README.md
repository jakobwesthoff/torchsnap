# hostile-ui-gadget

Test fixture written against the WIT directly, without the SDK, for the
trees and calls the SDK would never produce: the host's rules for a tree
(structure, caps, text) and for a call (time, storm, requests) must hold
across the wasm boundary. The tests are `hostile_tests` in
`crates/torchsnap-gadget-runtime/src/`.

Its view `hx` shows the tree its argument names when it opens:

| Argument | Tree |
|---|---|
| `deep` | 200 nested `div`s, past the parser's depth limit |
| `bidi` | text with bidirectional controls, a zero-width space and a tag character |
| `dup-keys` | a list of two rows with one key |
| `nodes:<n>` | `n` nodes: a `div` of `div`s of text |
| `items:<n>` | a list of `n` rows with a `total` of `n` |
| `image:<bytes>` | one image of `bytes` bytes under the key `big` |

The query export answers `hx:deep` and `hx:bidi` with an inline view that
holds that tree, and `hx:rows:<n>` with `n` ordinary rows. Any other query
answers nothing.

`ui.update` takes the messages `storm` (it notifies its own view 200 times),
`n` (it counts the notify), `count` (it shows the count), `loop` (it never
returns), `http:<url>:<n>`
(it starts `n` requests to `url` and does not wait), `images:<n>:<bytes>`
(it shows `n` images of `bytes` bytes each, under the keys `live-0` to
`live-<n-1>`) and `publish:<n>` (it publishes a catalog of `n` items and
shows what the host told it).

`gadget-events.update` takes the action `http:<url>:<n>` the same way and
answers with an error that says how many requests started and how many the
host refused.
