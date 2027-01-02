// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's query answer on its way to the host.
//!
//! Every action on a row carries a message of the gadget's own type. The
//! WIT carries it as an opaque string: this module encodes it to JSON on
//! the way out, and `gadget-events.update` decodes it when the user runs
//! the action.
//!
//! Each field of `Actions` is a slot, and the slot alone decides
//! how the user runs the action: `primary` is Enter and a click,
//! `secondary` is Cmd+Enter, `copy` is Cmd+C, `reveal` is
//! Cmd+Shift+R, `delete` is Cmd+Backspace, `open_settings` is Cmd+,.

use serde::Serialize;
use torchsnap_gadget_ui::QueryResponse;

use crate::data;
use crate::exports::torchsnap::gadget::query as wit;

/// The fewest bytes of a keyword prefix that address a gadget by name. A
/// shorter prefix matches too many unrelated queries in the launcher's
/// global search. A gadget compares the byte length of the first word of the
/// query against it.
pub const MIN_KEYWORD_BYTES: usize = 3;

pub(crate) fn log_dropped_entries(errors: &[String]) {
    for error in errors {
        crate::warn!(error = error; "Dropped an entry whose command could not be encoded: {error}");
    }
}

// =========================================================
// Encoding
//
// Kept free of host calls so it can be tested on the host
// target. An entry whose command cannot be encoded is dropped as
// a whole: keeping it without that action could leave it without
// its primary action. The errors go back to the caller for
// logging.
// =========================================================

/// A query response that takes no part: no rows, no inline view, no wake.
pub(crate) fn nothing() -> wit::QueryResponse {
    wit::QueryResponse {
        results: None,
        inline: None,
        wake_gadget: false,
    }
}

/// How many pictures `inline` names by key. A query answer carries no
/// image bytes, so the host shows each of them as its placeholder; only
/// the gadget's package files and stored blobs show.
pub(crate) fn unsent_pictures<C>(inline: &torchsnap_gadget_ui::ui::InlineTree<C>) -> usize {
    use torchsnap_gadget_ui::ui::{Primitive, primitives::ImageSource};
    let mut unsent = 0;
    inline.content.walk(&mut |node| {
        if let Primitive::Image(image) = node
            && matches!(image.source, ImageSource::Key(_))
        {
            unsent += 1;
        }
    });
    unsent
}

/// The two trees of an answer. A row or an inline view whose commands do
/// not encode is dropped whole and named in the errors: kept without that
/// action it could lose its primary action. Rows past the host's row limit
/// are left out, since the host refuses an answer with more.
pub(crate) fn encode_response<C: Serialize>(
    response: QueryResponse<C>,
) -> (wit::QueryResponse, Vec<String>) {
    let mut errors = Vec::new();

    let results = response.results.map(|rows| {
        let encoded =
            torchsnap_gadget_ui::model::encode_results(&rows, |command| data::encode(command));
        errors.extend(encoded.dropped.iter().map(|row| row.error.to_string()));
        if encoded.cut > 0 {
            crate::warn!(
                cut = u64::try_from(encoded.cut).unwrap_or(u64::MAX);
                "The answer holds {} rows past the host's limit of {}; they are left out",
                encoded.cut,
                torchsnap_gadget_ui::limits::MAX_QUERY_ROWS
            );
        }
        crate::tree::to_wit(encoded.tree)
    });

    let inline = response.inline.and_then(|inline| {
        let unsent = unsent_pictures(&inline);
        if unsent > 0 {
            crate::warn!(
                pictures = unsent;
                "Showed a placeholder: a search's inline view can't show a picture given by `ImageSource::Key`; use `ImageSource::Asset` or `ImageSource::Blob`"
            );
        }
        match torchsnap_gadget_ui::encode_inline(&inline, |command| data::encode(command)) {
            Ok(tree) => Some(crate::tree::to_wit(tree)),
            Err(error) => {
                errors.push(error.to_string());
                None
            }
        }
    });

    (
        wit::QueryResponse {
            results,
            inline,
            wake_gadget: false,
        },
        errors,
    )
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
