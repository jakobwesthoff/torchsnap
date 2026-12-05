# images-gadget

Test fixture written against the WIT directly, without the SDK. Its view
`pictures` shows two images by key and sends their bytes with its first
tree: `small` (3 bytes) and `large` (one byte over the 8 MiB one image
may have). The SDK would never send `large`, so the fixture stands for a
gadget that does not use it: the host must keep `small` and refuse
`large`.

Its view `notes` shows one markdown in a `div` keyed `md`, with three links:
`https://example.com/docs` opens, the target of
`https://apple.com@evil.example/` is refused by the host's link rule
and keeps its text, and `http://example.com/plain` passes the link rule
but not an opener that grants only `https`.

Its search answers every query with an inline view (the manifest grants
`inline-view`): the package file `pic.png` (a 4 by 3 PNG) above a
markdown note in a `div` keyed `note`, with one link. A search has no session to
open a link through, so the host keeps the link's text and drops its
target.
