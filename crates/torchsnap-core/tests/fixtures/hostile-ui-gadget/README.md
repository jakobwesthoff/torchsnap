# hostile-ui-gadget

Test fixture written against the WIT directly, without the SDK, for the
trees and calls the SDK would never produce: the host's rules for a tree
(structure, caps, text) and for a call (time, storm, requests) must hold
across the wasm boundary. The tests are `hostile_tests` in
`crates/torchsnap-core/src/wasm/`.

Its view `hx` shows the tree its argument names when it opens:

| Argument | Tree |
|---|---|
| `cycle` | a stack that is its own descendant |
| `two-parents` | one node under two parents |
| `bidi` | text with bidirectional controls, a zero-width space and a tag character |
| `dup-keys` | two items with one key |
| `nodes:<n>` | `n` nodes: a stack of stacks of text |
| `items:<n>` | a collection of `n` items |
| `image:<bytes>` | one image of `bytes` bytes under the key `big` |

The search answers `hx:cycle` and `hx:bidi` with an inline view that holds
that tree; any other query answers nothing.

`ui.update` takes the messages `storm` (it notifies its own view 200 times), `n` (it counts the notify), `count` (it shows the count) and `loop` (it never returns), `http:<url>:<n>`
(it starts `n` requests to `url` and does not wait) and `publish:<n>`
(it publishes a catalog of `n` items and shows what the host told it).
