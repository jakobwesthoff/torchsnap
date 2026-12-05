// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How a failed statement of a gadget reads to the gadget.
//!
//! The host and the SDK's SQL fake classify a failure with the same
//! function, so a gadget's test meets the cases the host gives it. The
//! cases come from SQLite's result codes; a code that no case names lands
//! in [`SqlFailure::Other`] with the text of the failure.

use std::error::Error;

use rusqlite::ErrorCode;

/// The way a statement failed, as the gadget is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SqlFailure {
    /// The database has no room left: the disk is full or the gadget's
    /// size bound is reached.
    Full,
    /// A value, a row or a result is longer than SQLite or the host allows,
    /// or the statement compiles to more instructions than a statement may.
    TooLarge,
    /// Another connection holds the database and the statement waited as
    /// long as it may.
    Busy,
    /// A constraint failed. The text is SQLite's, which names it.
    Constraint(String),
    /// The statement does not parse, names what does not exist, is more
    /// than one statement, has the wrong number of parameters, goes past one
    /// of SQLite's limits on its shape (columns, function arguments,
    /// variables, the depth of an expression or of triggers, the terms of a
    /// compound select), is a SELECT sent to `execute`, or is one the host
    /// does not run for a gadget.
    InvalidStatement(String),
    /// A failure no case above names. The text is its whole chain.
    Other(String),
}

/// The longest text of an error a gadget reads: SQLite quotes the
/// statement in its message, and a statement may be a mebibyte long.
pub const MAX_TEXT_BYTES: usize = 4096;

/// `text` cut to `max` bytes: its start and its end stay, since SQLite
/// puts its reason last, and a marker names how much was left out. A cut
/// falls on character boundaries.
pub fn cap_text(text: String, max: usize) -> String {
    if text.len() <= max {
        return text;
    }
    let marker = |left_out: usize| format!(" ... [{left_out} bytes left out] ... ");
    // The digits of the marker are bounded by those of the whole length.
    let keep = max.saturating_sub(marker(text.len()).len());
    let mut head_end = keep - keep / 2;
    while !text.is_char_boundary(head_end) {
        head_end -= 1;
    }
    let mut tail_start = text.len() - keep / 2;
    while !text.is_char_boundary(tail_start) {
        tail_start += 1;
    }
    format!(
        "{}{}{}",
        &text[..head_end],
        marker(tail_start - head_end),
        &text[tail_start..]
    )
}

/// The text of `error` with the contexts around it.
fn chain_text(error: &(dyn Error + 'static)) -> String {
    let mut texts = Vec::new();
    let mut at = Some(error);
    while let Some(error) = at {
        texts.push(error.to_string());
        at = error.source();
    }
    texts.join(": ")
}

/// How the failure `error` reads to a gadget. `error` is what a statement
/// gave, with any contexts around it: the first SQLite error in its chain
/// decides, and a context that names the host's limit on a statement makes
/// it [`SqlFailure::TooLarge`].
pub fn classify(error: &(dyn Error + 'static)) -> SqlFailure {
    let mut sqlite: Option<&rusqlite::Error> = None;
    let mut at = Some(error);
    while let Some(item) = at {
        if sqlite.is_none() {
            sqlite = item.downcast_ref::<rusqlite::Error>();
        }
        at = item.source();
    }
    let Some(sqlite) = sqlite else {
        return SqlFailure::Other(chain_text(error));
    };
    // A statement that does not compile carries its code in `SqlInputError`.
    let coded = match sqlite {
        rusqlite::Error::SqliteFailure(failure, message) => Some((
            failure,
            message.clone().unwrap_or_else(|| failure.to_string()),
        )),
        rusqlite::Error::SqlInputError { error, msg, .. } => Some((error, msg.clone())),
        _ => None,
    };
    if let Some((failure, text)) = coded {
        return match failure.code {
            ErrorCode::DiskFull => SqlFailure::Full,
            ErrorCode::TooBig => SqlFailure::TooLarge,
            // SQLite reports a statement past its instruction limit as out
            // of memory. The gadget's own memory budget is no failure of a
            // statement: it ends the call before this is asked.
            ErrorCode::OutOfMemory => SqlFailure::TooLarge,
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => SqlFailure::Busy,
            ErrorCode::ConstraintViolation => SqlFailure::Constraint(text),
            // The code of a statement that does not parse, and of the
            // statements the host's allowlists refuse.
            ErrorCode::Unknown | ErrorCode::AuthorizationForStatementDenied => {
                SqlFailure::InvalidStatement(text)
            }
            _ => SqlFailure::Other(chain_text(error)),
        };
    }
    match sqlite {
        rusqlite::Error::MultipleStatement
        | rusqlite::Error::InvalidParameterCount(..)
        | rusqlite::Error::InvalidParameterName(_)
        | rusqlite::Error::InvalidQuery
        | rusqlite::Error::ExecuteReturnedResults
        | rusqlite::Error::NulError(_) => SqlFailure::InvalidStatement(sqlite.to_string()),
        _ => SqlFailure::Other(chain_text(error)),
    }
}

#[cfg(test)]
mod tests;
