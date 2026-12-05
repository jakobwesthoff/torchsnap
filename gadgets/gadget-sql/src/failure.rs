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

use crate::limits::TOO_LARGE;

/// The way a statement failed, as the gadget is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SqlFailure {
    /// The database has no room left: the disk is full or the gadget's
    /// size bound is reached.
    Full,
    /// The statement or a value of it is longer than SQLite or the host
    /// allows, or it compiles to more instructions than a statement may.
    TooLarge,
    /// Another connection holds the database and the statement waited as
    /// long as it may.
    Busy,
    /// A constraint failed. The text is SQLite's, which names it.
    Constraint(String),
    /// The statement does not parse, names what does not exist, is more
    /// than one statement, has the wrong number of parameters or is one
    /// the host does not run for a gadget.
    InvalidStatement(String),
    /// A failure no case above names. The text is its whole chain.
    Other(String),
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
        if item.to_string() == TOO_LARGE {
            return SqlFailure::TooLarge;
        }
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
        | rusqlite::Error::NulError(_) => SqlFailure::InvalidStatement(sqlite.to_string()),
        _ => SqlFailure::Other(chain_text(error)),
    }
}

#[cfg(test)]
mod tests;
