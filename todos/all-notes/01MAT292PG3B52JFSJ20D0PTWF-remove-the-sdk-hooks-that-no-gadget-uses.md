---
title: "Remove the SDK hooks that no gadget uses"
kind: refactor
component: gadget-sdk
status: needs-discussion
origin: review
tags: [cleanup, simplification, api-design]
---
# Remove the SDK hooks that no gadget uses

One reviewer of the cleanup review of 2026-12-26 found three parts of the Rust SDK without a user. I searched every gadget, the template, the test fixtures and the docs repository. Read in the code, not tried. Changes only the Rust SDK, in a way an author could see. No WIT change. A public item becomes a promise with version 1.0, so this is the time to remove one.

## What has no user

- **`ThenReply::then`** (`gadgets/gadget-sdk/src/views.rs`), as in `Self::to_gadget(Delete(key)).then(Reload)`. It brings a queue of replies and the limit `MAX_REPLIES` with it. Only the SDK's own `testing/session_tests.rs` calls it. The docs describe it in `development/gadget-ui/views.mdx`. `to_gadget` itself has users (the template, the dictionary's settings view) and stays.
- **`Gadget::catalog_published`** and `CatalogOutcome`. No gadget, template or fixture overrides it. Its default writes a warning, and that warning is useful: the SDK can write it itself. The docs mention the hook in `development/search.mdx` and `development/interfaces/exports.mdx`.
- **`StatsReply::into_rows`** has no caller. `Serialize` for `StatsReply` and the conversion into a JSON value are used by the SDK's tests and by one helper in the Bangs tests, `rows_of`. `StatsReply` implements `PartialEq`, so that helper can compare with `StatsReply::new().row(..)`.

## To decide

- **Remove all three.** Price: the two docs pages above, their signatures in `exports.mdx`, the Bangs test helper, a `CHANGELOG.md` entry under `Removed`.
- **Keep `then`.** A view that deletes a row and then reloads its list has a real use for it. Without it, the gadget sends the view a message with `notify`, which arrives in the next call instead of the same one.

Recommendation: remove all three. Our views have done without `then`, and adding a method later breaks nobody.

## Watch out

- The one warn record about a refused catalog must stay. A test in `catalog_tests.rs` should hold its text.
- In `gadgets/gadget-sdk/src/catalog.rs` the doc comment "Publish the catalog if the call that ends now ..." sits above `empty_catalog` but describes `sync`. Move it on the way.

Effort: small.

## Relations

- Relates to: [Remove the SDK's rate-limit cache, which no gadget uses since queries stopped fetching](01M8MK56ZDNK0BHTAHCQM45V9C-remove-the-sdks-rate-limit-cache-which-no-gadget-uses-since-queries.md), the same kind of removal, best in the same release
