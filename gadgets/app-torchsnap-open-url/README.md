# app-torchsnap-open-url

Detects a URL typed in the search bar and opens it in the default
browser.

## What it does

The gadget recognises an explicit `http(s)://` URL and a bare domain such
as `example.com`. A bare domain is checked against the Public Suffix List,
so dotted words do not produce false matches. It shows one entry, with the
page title and favicon from the host's website metadata once a lookup has
answered.

## What it uses

- Entry point: `src/lib.rs`, with `define_gadget!(OpenUrlPlugin)`.
- Permissions in `manifest.toml`: `clipboard`, `website-metadata` and
  `opener` for `https` and `http`.
- Tests: `src/tests.rs`.
