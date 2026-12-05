# torchsnap-markdown

Torchsnap's Markdown subset. It turns a string into a small block model
and keeps only links that are safe to open. It knows nothing of GPUI or of
Torchsnap, so core and the ui crate can both use it.

## How it works

Release notes come from an update feed that is not signed, so the parser
keeps only what a view can draw safely: headings, paragraphs, nested
lists, code blocks and inline runs (emphasis, strong, code, links). Raw
HTML and images are dropped. A link keeps its target only when it is an
`http` or `https` URL, and everything else becomes plain text. Nesting
beyond a fixed depth is dropped, so a hostile feed cannot overflow the
stack.

The result is a `Document`, a list of `Block`s that hold `Inline` runs.
It is plain owned data, so an `Arc<Document>` can cross threads.

## Getting started

1. Parse a string. `parse` never fails: input the subset does not cover
   loses that part and keeps its text where there is any.

   ```rust
   let document = torchsnap_markdown::parse("# Notes\n\nSee [the site](https://torchsnap.app).");
   ```

2. Walk the blocks. A paragraph holds `Inline` runs, each with its text,
   `bold`, `italic`, `code` flags and an optional `link`.

   ```rust
   use torchsnap_markdown::Block;

   for block in &document.blocks {
       if let Block::Paragraph(inlines) = block {
           for run in inlines {
               println!("{} {:?}", run.text, run.link);
           }
       }
   }
   ```

3. Ask the link rule directly with `is_safe_link(url)`. It accepts only
   `http` and `https` URLs with a plain host, and rejects a URL with a
   user-info part such as `https://apple.com@evil.example/`.

## Where to look next

- `src/lib.rs`: the whole crate, parser and link rule.
- `src/tests.rs`: the cases the subset covers.
- `crates/torchsnap-ui/src/markdown/`: the view that draws a `Document`.
- ADR 0033: the split of the host into crates. `docs/development.md`
  lists which crates this one may depend on (none).
