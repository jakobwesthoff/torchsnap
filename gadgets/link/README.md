# torchsnap-link

The rule a link target must pass before the host shows it or opens it.

## How it works

`parse(url)` returns a `ValidLink`, which has the link (`url()`) and the
host the host shows for it (`host()`), or a `LinkError` that names the rule
the link broke. A link passes when all of these hold:

- it starts with `http://` or `https://`, compared without regard to case;
- it is at most `MAX_LINK_BYTES` (2048) bytes long and has no whitespace,
  control character or backslash;
- the authority has no `@`, so the host shown is the host the link goes to;
- the host is an ASCII name of labels of at most `MAX_LABEL_BYTES` (63)
  bytes, at most `MAX_HOST_BYTES` (253) bytes in all, a dotted quad of four
  decimal parts of 0 to 255 without leading zeros, or a bracketed IPv6
  address. A name that is not ASCII has to arrive as punycode. Punycode
  that stands for plain ASCII is refused. So is a name whose last label is
  a number, unless it is such a quad;
- the port, when there is one, is a number of at most 65535.

`torchsnap-markdown` turns a link into a target only when `parse` accepts
it (`is_safe_link`), and `torchsnap-gadget-ui` re-exports the crate as
`ui::link`, which the gadget runtime uses to number the links of a view's
Markdown text (`view_markdown.rs`) and the host API names in `ValidLink`.
`torchsnap-gadget-manifest` refuses a manifest whose settings page has a
link that `parse` refuses.

The crate depends on no other crate, so it builds for `wasm32-wasip2`
with every gadget, and no other `torchsnap-*` crate may be added to it,
which the architecture test checks.

## Tests

`src/tests.rs` holds the accepted and the refused links, the limits and a
corpus of more than 100000 combinations of scheme, user-info part, host,
port and tail. Run them with `cargo test -p torchsnap-link` in `gadgets/`
with the host's `--target`, as `just test-gadgets` does.
