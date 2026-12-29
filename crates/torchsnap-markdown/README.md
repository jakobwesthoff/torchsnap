# torchsnap-markdown

This crate is Torchsnap's Markdown subset. It turns a string into a small
block model and keeps a link only when its target is safe to open. Two
kinds of text go through it: the release notes in the update window and
the Markdown nodes of a gadget's view. You'll end up here when one of them
should show something the subset drops today.

## How it fits together

Both kinds of text come from outside the app. Release notes come from an
update feed that isn't signed, and a view's Markdown comes from a gadget.
So `parse` keeps only what a view can draw safely: headings, paragraphs,
nested lists, code blocks and inline runs with emphasis, strong, code and
links. HTML blocks and images are dropped together with their content.
Of inline HTML only the tags are dropped, and the text between them
stays.

A link keeps its target only when `is_safe_link` accepts it. Otherwise its
text stays and nothing can be clicked. The rule itself lives in
`torchsnap-link` (`gadgets/link/`), and `is_safe_link` only calls it.

`parse` never fails. Input the subset doesn't cover loses that part and
keeps its text where there is any. No comrak extension is switched on, so
tables, strikethrough and bare URLs stay ordinary text. Nesting beyond a
fixed depth is dropped as well, so hostile input can't overflow the stack.

The result is a `Document`, a list of `Block`s whose text is made of
`Inline` runs. Each run carries its text, its `bold`, `italic` and `code`
flags and an optional link. It's plain owned data, so an `Arc<Document>`
can cross threads. This crate draws nothing.
`crates/torchsnap-ui/src/markdown/` draws a `Document` with GPUI.

Apart from `torchsnap-link`, the crate depends on no Torchsnap crate and
not on GPUI. That's what lets the ui crate and the host logic both use
it, and the architecture test keeps it that way.

## Making a change

To keep something the subset drops now, handle its node in
`collect_blocks` or `inlines_of` in `src/lib.rs`. A new `Block` variant
also has to be drawn in `crates/torchsnap-ui/src/markdown/view.rs` and
walked in `crates/torchsnap-gadget-runtime/src/view_markdown.rs`, which
collects the links of a view's Markdown.

To change which links pass, change the rule in `gadgets/link/`. Every
gadget compiles that crate too, so read its
[README](../../gadgets/link/README.md) first.

## Tests

The tests in `src/tests.rs` are unit tests and show what the subset
covers, hostile input included: script links, hosts with a user-info
part, deep nesting. One of them parses every dated section of
`CHANGELOG.md`, since the release notes come from there.
`just test-unit torchsnap-markdown` runs them.

The ui crate, the gadget runtime and the app build on this crate, among
others. After a change to the model, `just test-affected torchsnap-markdown`
runs their tests too.

## Further reading

- "The architecture rules" in
  [docs/development.md](../../docs/development.md#the-architecture-rules)
  lists which crates this one may use.
